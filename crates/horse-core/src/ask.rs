//! Ask a question through the local address and get the answer piece by piece,
//! with a way to stop. Used by the dropdown; any client could do the same.
use serde::Serialize;
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "text")]
pub enum Piece {
    Thinking,
    Words(String),
    Done,
    Failed(String),
}

/// One line of an OpenAI-style event stream.
pub const FULL: &str = "The conversation is too long for this model. Start a new one.";

/// An engine error object (`{"message", "type"}`) in plain words.
fn engine_error(e: &serde_json::Value) -> Option<String> {
    let msg = e["message"].as_str()?;
    Some(
        if e["type"] == "exceed_context_size_error" || msg.contains("exceeds the available context")
        {
            FULL.into()
        } else {
            format!("The model stopped: {msg}")
        },
    )
}

pub fn parse_sse_line(line: &str) -> Option<Piece> {
    if let Some(e) = line.strip_prefix("error:") {
        let v = serde_json::from_str(e.trim()).unwrap_or_default();
        return Some(Piece::Failed(
            engine_error(&v).unwrap_or("The model stopped with an error.".into()),
        ));
    }
    let data = line.strip_prefix("data:")?.trim();
    if data == "[DONE]" {
        return Some(Piece::Done);
    }
    let v: serde_json::Value = serde_json::from_str(data).ok()?;
    if let Some(e) = engine_error(&v["error"]) {
        return Some(Piece::Failed(e));
    }
    let delta = &v["choices"][0]["delta"];
    match delta["content"].as_str() {
        Some(t) if !t.is_empty() => Some(Piece::Words(t.to_string())),
        _ if delta["reasoning_content"]
            .as_str()
            .is_some_and(|t| !t.is_empty()) =>
        {
            Some(Piece::Thinking)
        }
        _ => None,
    }
}

pub struct Asking {
    stop: Arc<AtomicBool>,
    end: Box<dyn Fn() + Send + Sync>,
}

impl Asking {
    /// An answer made elsewhere, stopped by `stop`; it gives its own `Done`.
    pub fn new(stop: Arc<AtomicBool>) -> Asking {
        Asking {
            stop,
            end: Box::new(|| {}),
        }
    }

    /// The answer ends with `Done` now; the connection is dropped at the next
    /// piece, which makes the engine stop writing.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        (self.end)();
    }
}

/// Gives `p` to the receiver; after `Done` or `Failed` the receiver is gone,
/// so whichever comes first, Stop or the stream, ends the answer exactly once.
fn emit<F: FnMut(Piece)>(on: &Mutex<Option<F>>, p: Piece) {
    let mut on = on.lock().unwrap();
    let end = matches!(p, Piece::Done | Piece::Failed(_));
    if let Some(f) = on.as_mut() {
        f(p);
    }
    if end {
        *on = None;
    }
}

/// Sends the conversation (role, text pairs) to the gateway and streams the
/// answer to `on`, which always gets exactly one `Done` or `Failed` last.
pub fn ask(
    port: u16,
    key: &str,
    model: &str,
    messages: Vec<(String, String)>,
    on: impl FnMut(Piece) + Send + 'static,
) -> Asking {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let sink = Arc::new(Mutex::new(Some(on)));
    let end = {
        let sink = sink.clone();
        Box::new(move || emit(&sink, Piece::Done))
    };
    let on = move |p| emit(&sink, p);
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let auth = format!("Bearer {key}");
    let msgs: Vec<serde_json::Value> = messages
        .into_iter()
        .map(|(role, content)| serde_json::json!({"role": role, "content": content}))
        .collect();
    let body = serde_json::json!({"model": model, "stream": true, "messages": msgs});
    std::thread::spawn(move || {
        let res = ureq::post(&url).set("Authorization", &auth).send_json(body);
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                let v: serde_json::Value = r.into_json().unwrap_or_default();
                let msg = engine_error(&v["error"])
                    .unwrap_or(format!("The engine answered with an error ({code})."));
                return on(Piece::Failed(msg));
            }
            Err(_) => return on(Piece::Failed("The engine is not running.".into())),
        };
        for line in std::io::BufReader::new(resp.into_reader()).lines() {
            if flag.load(Ordering::SeqCst) {
                return on(Piece::Done);
            }
            let Ok(line) = line else {
                return on(Piece::Failed("The answer was cut off.".into()));
            };
            match parse_sse_line(&line) {
                Some(p @ (Piece::Done | Piece::Failed(_))) => return on(p),
                Some(p) => on(p),
                None => {}
            }
        }
        on(Piece::Done)
    });
    Asking { stop, end }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn parses_words() {
        let l = r#"data: {"choices":[{"delta":{"content":"Hi"}}]}"#;
        assert_eq!(parse_sse_line(l), Some(Piece::Words("Hi".into())));
    }
    #[test]
    fn parses_thinking() {
        let l = r#"data: {"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#;
        assert_eq!(parse_sse_line(l), Some(Piece::Thinking));
    }
    #[test]
    fn parses_done() {
        assert_eq!(parse_sse_line("data: [DONE]"), Some(Piece::Done));
    }
    #[test]
    fn ignores_role_only_chunk() {
        let l = r#"data: {"choices":[{"delta":{"role":"assistant","content":null}}]}"#;
        assert_eq!(parse_sse_line(l), None);
        assert_eq!(parse_sse_line(""), None);
    }

    #[test]
    fn an_error_in_the_middle_of_an_answer_is_a_failure() {
        let l = r#"error: {"code":500,"message":"Model crashed","type":"server_error"}"#;
        assert_eq!(
            parse_sse_line(l),
            Some(Piece::Failed("The model stopped: Model crashed".into()))
        );
        let l = r#"data: {"error":{"code":500,"message":"Model crashed"}}"#;
        assert_eq!(
            parse_sse_line(l),
            Some(Piece::Failed("The model stopped: Model crashed".into()))
        );
        let l = r#"error: {"code":400,"message":"the request exceeds the available context size, try increasing it","type":"exceed_context_size_error"}"#;
        assert_eq!(parse_sse_line(l), Some(Piece::Failed(FULL.into())));
    }

    /// A fake gateway: streams `n` word chunks 100 ms apart, then [DONE].
    /// Sends `true` on `broke` if a write failed (the client hung up).
    fn fake(n: usize) -> (u16, mpsc::Receiver<bool>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let mut ok = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").is_ok();
            for i in 0..n {
                let line =
                    format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"w{i} \"}}}}]}}\n\n");
                ok &= s.write_all(line.as_bytes()).and_then(|_| s.flush()).is_ok();
                if !ok {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if ok {
                let _ = s.write_all(b"data: [DONE]\n\n");
            }
            let _ = tx.send(!ok);
        });
        (port, rx)
    }

    fn collect(port: u16, stop_after: Option<usize>) -> Vec<Piece> {
        let (tx, rx) = mpsc::channel();
        let a = ask(
            port,
            "k",
            "talk",
            vec![("user".into(), "hi".into())],
            move |p| {
                let _ = tx.send(p);
            },
        );
        let mut got = vec![];
        while let Ok(p) = rx.recv_timeout(Duration::from_secs(10)) {
            let end = matches!(p, Piece::Done | Piece::Failed(_));
            got.push(p);
            if Some(got.len()) == stop_after {
                a.stop();
            }
            if end {
                break;
            }
        }
        got
    }

    #[test]
    fn ask_streams_words_in_order() {
        let (port, _) = fake(3);
        assert_eq!(
            collect(port, None),
            vec![
                Piece::Words("w0 ".into()),
                Piece::Words("w1 ".into()),
                Piece::Words("w2 ".into()),
                Piece::Done
            ]
        );
    }

    #[test]
    fn stop_ends_with_done_and_closes_the_connection() {
        let (port, broke) = fake(40);
        let got = collect(port, Some(2));
        assert_eq!(got.last(), Some(&Piece::Done));
        assert!(got.len() <= 4, "{got:?}");
        assert!(
            broke.recv_timeout(Duration::from_secs(5)).unwrap(),
            "the gateway never noticed the stop"
        );
    }

    #[test]
    fn stop_before_the_first_word_is_done_at_once_and_only_once() {
        // a gateway still reading the question: it accepts and says nothing for a while
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_millis(800));
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"late\"}}]}\n\n");
        });
        let (tx, rx) = mpsc::channel();
        let a = ask(
            port,
            "k",
            "talk",
            vec![("user".into(), "hi".into())],
            move |p| {
                let _ = tx.send(p);
            },
        );
        std::thread::sleep(Duration::from_millis(100));
        a.stop();
        assert_eq!(rx.recv_timeout(Duration::from_millis(50)), Ok(Piece::Done));
        std::thread::sleep(Duration::from_millis(1200));
        assert!(rx.try_recv().is_err(), "nothing may follow Done");
    }

    #[test]
    fn gateway_down_is_failed_in_plain_words() {
        let port = crate::router::free_port();
        assert_eq!(
            collect(port, None),
            vec![Piece::Failed("The engine is not running.".into())]
        );
    }
}
