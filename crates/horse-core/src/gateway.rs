//! The one local address other apps use. OpenAI-style chat, friendly model
//! names (`talk`, `quick`...), a key, loopback only. Answers stream through.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, StatusCode};

/// Biggest request we accept (pictures arrive base64 inside the JSON).
const MAX_BODY: u64 = 64 << 20;

/// Friendly names meant for instant answers: sent without a thinking phase
/// unless the client says otherwise.
const NO_THINKING: &[&str] = &["quick"];

#[derive(Debug, Clone)]
pub struct Gateway {
    pub port: u16,
    pub key: String,
    /// Shared with the app, so a chosen model or a restarted engine counts at once.
    pub routes: Arc<RwLock<Routes>>,
}

/// Where requests go: friendly names, model ids, and the engine behind them.
#[derive(Debug, Clone, Default)]
pub struct Routes {
    pub aliases: BTreeMap<String, String>,
    pub ids: Vec<String>,
    pub upstream: u16,
    pub upstream_key: String,
}

pub fn new_key() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system random source failed");
    format!(
        "horse-{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    )
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k, v).expect("valid header")
}

fn json_reply(status: u16, v: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(v.to_string())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
}

fn error(status: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json_reply(
        status,
        &json!({"error": {"message": message, "type": "invalid_request_error"}}),
    )
}

/// Writes the reply to the socket ourselves, flushing every piece as it
/// arrives: tiny_http's own chunked writer holds pieces back in a buffer.
pub fn stream_reply(
    req: Request,
    status: u16,
    ctype: &str,
    mut body: impl Read,
) -> std::io::Result<()> {
    let mut w = req.into_writer();
    let reason = StatusCode(status).default_reason_phrase();
    write!(w, "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n")?;
    let mut buf = vec![0u8; 16 << 10];
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        write!(w, "{n:x}\r\n")?;
        w.write_all(&buf[..n])?;
        w.write_all(b"\r\n")?;
        w.flush()?;
    }
    w.write_all(b"0\r\n\r\n")?;
    w.flush()
}

/// A multipart form without its `name` field and without its closing line,
/// and that field's value if it had one.
fn without_field(body: &[u8], boundary: &str, name: &str) -> (Option<String>, Vec<u8>) {
    let delim = format!("--{boundary}").into_bytes();
    // `; name=`, so a file part with `filename="model"` is not taken for it
    let wanted = format!("; name=\"{name}\"");
    let mut parts = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.windows(delim.len()).position(|w| w == delim) {
        parts.push(&rest[..at]);
        rest = &rest[at + delim.len()..];
    }
    let mut value = None;
    let mut out = Vec::new();
    // parts[0] is what came before the first boundary; the closing `--` part is dropped
    for part in parts.iter().skip(1) {
        let (head, content) = match part.windows(4).position(|w| w == b"\r\n\r\n") {
            Some(i) => (&part[..i], &part[i + 4..]),
            None => (&part[..], &b""[..]),
        };
        if String::from_utf8_lossy(head).contains(&wanted) {
            let v = content.strip_suffix(b"\r\n").unwrap_or(content);
            value = Some(String::from_utf8_lossy(v).trim().to_string()).filter(|v| !v.is_empty());
        } else {
            out.extend_from_slice(&delim);
            out.extend_from_slice(part);
        }
    }
    (value, out)
}

impl Routes {
    /// Which model a request means: nothing means `talk`, an alias means its
    /// model, a model id means itself.
    pub fn resolve(&self, model: Option<&str>) -> Result<String, String> {
        let m = model.map(str::trim).unwrap_or("");
        let m = if m.is_empty() { "talk" } else { m };
        if let Some(id) = self.aliases.get(m) {
            return Ok(id.clone());
        }
        if self.ids.iter().any(|i| i == m) {
            return Ok(m.to_string());
        }
        let names: Vec<&str> = self
            .aliases
            .keys()
            .chain(self.ids.iter())
            .map(String::as_str)
            .collect();
        Err(format!(
            "There is no model called \"{m}\" here. Use one of: {}.",
            names.join(", ")
        ))
    }
}

impl Gateway {
    pub fn resolve(&self, model: Option<&str>) -> Result<String, String> {
        self.routes.read().unwrap().resolve(model)
    }

    fn authorized(&self, req: &Request) -> bool {
        req.headers().iter().any(|h| {
            let v = h.value.as_str();
            (h.field.equiv("Authorization")
                && v.strip_prefix("Bearer ")
                    .is_some_and(|k| same(k.trim(), &self.key)))
                || (h.field.equiv("x-api-key") && same(v.trim(), &self.key))
        })
    }

    fn models(&self) -> Value {
        let r = self.routes.read().unwrap();
        let data: Vec<Value> = r
            .aliases
            .keys()
            .chain(r.ids.iter())
            .map(|id| json!({"id": id, "object": "model", "owned_by": "super-power-horse"}))
            .collect();
        json!({"object": "list", "data": data})
    }

    fn chat(&self, mut req: Request) {
        let mut body = String::new();
        if req
            .as_reader()
            .take(MAX_BODY)
            .read_to_string(&mut body)
            .is_err()
        {
            let _ = req.respond(error(400, "The request could not be read."));
            return;
        }
        let mut v: Value = match serde_json::from_str(&body) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                let _ = req.respond(error(400, "The request is not valid JSON."));
                return;
            }
        };
        let asked = v
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if NO_THINKING.contains(&asked.as_str()) && v.get("chat_template_kwargs").is_none() {
            v["chat_template_kwargs"] = json!({"enable_thinking": false});
        }
        match self.resolve(v.get("model").and_then(Value::as_str)) {
            Ok(id) => v["model"] = json!(id),
            Err(msg) => {
                let _ = req.respond(error(404, &msg));
                return;
            }
        }
        self.forward(
            req,
            "/v1/chat/completions",
            "application/json",
            v.to_string().into_bytes(),
        );
    }

    /// Sends the request on to the engine with the engine's own key, and the
    /// answer back as it comes.
    fn forward(&self, req: Request, path: &str, ctype: &str, body: Vec<u8>) {
        let (upstream, upstream_key) = {
            let r = self.routes.read().unwrap();
            (r.upstream, r.upstream_key.clone())
        };
        let url = format!("http://127.0.0.1:{upstream}{path}");
        // No read timeout: a careful model can think for minutes before writing.
        let res = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .build()
            .post(&url)
            .set("Authorization", &format!("Bearer {upstream_key}"))
            .set("Content-Type", ctype)
            .send_bytes(&body);
        let upstream = match res {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(e) => {
                let _ = req.respond(error(502, &format!("The engine did not answer: {e}")));
                return;
            }
        };
        let status = upstream.status();
        let ctype = upstream
            .header("Content-Type")
            .unwrap_or("application/json")
            .to_string();
        let _ = stream_reply(req, status, &ctype, upstream.into_reader());
    }

    /// A sound file to turn into words: the form's model (`listen` when none)
    /// is swapped for the model id, everything else goes on untouched.
    fn transcribe(&self, mut req: Request) {
        let ctype = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Content-Type"))
            .map(|h| h.value.to_string())
            .unwrap_or_default();
        let Some(boundary) = ctype
            .split(';')
            .find_map(|p| p.trim().strip_prefix("boundary="))
            .map(|b| b.trim_matches('"').to_string())
        else {
            let _ = req.respond(error(400, "Send the sound as a multipart form."));
            return;
        };
        let mut body = Vec::new();
        if req
            .as_reader()
            .take(MAX_BODY + 1)
            .read_to_end(&mut body)
            .is_err()
        {
            let _ = req.respond(error(400, "The request could not be read."));
            return;
        }
        // cut short, the form would lose its file part and the engine would not say why
        if body.len() as u64 > MAX_BODY {
            let _ = req.respond(error(413, "The recording is too big to send in one piece. Use horse listen for long recordings."));
            return;
        }
        let (asked, mut out) = without_field(&body, &boundary, "model");
        let id = match self.resolve(Some(asked.as_deref().unwrap_or("listen"))) {
            Ok(id) => id,
            Err(msg) => {
                let _ = req.respond(error(404, &msg));
                return;
            }
        };
        out.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{id}\r\n--{boundary}--\r\n")
                .as_bytes(),
        );
        self.forward(req, "/v1/audio/transcriptions", &ctype, out);
    }

    fn handle(&self, req: Request) {
        let path = req.url().split('?').next().unwrap_or("").to_string();
        if (req.method(), path.as_str()) == (&Method::Get, "/health") {
            let _ = req.respond(Response::from_string("ok"));
            return;
        }
        if !self.authorized(&req) {
            let _ = req.respond(error(
                401,
                "This address needs the key shown by `horse key`.",
            ));
            return;
        }
        match (req.method(), path.as_str()) {
            (Method::Get, "/v1/models") => {
                let _ = req.respond(json_reply(200, &self.models()));
            }
            (Method::Post, "/v1/chat/completions") => self.chat(req),
            (Method::Post, "/v1/audio/transcriptions") => self.transcribe(req),
            _ => {
                let _ = req.respond(error(404, "Nothing lives at this path."));
            }
        }
    }

    /// Claims the address on 127.0.0.1, so a busy port fails before anything else starts.
    pub fn listen(&self) -> std::io::Result<tiny_http::Server> {
        tiny_http::Server::http(("127.0.0.1", self.port)).map_err(std::io::Error::other)
    }

    /// Serves until the process ends; one thread per request.
    pub fn serve(self) -> std::io::Result<()> {
        let server = self.listen()?;
        self.serve_on(server);
        Ok(())
    }

    pub fn serve_on(self, server: tiny_http::Server) {
        let me = Arc::new(self);
        for req in server.incoming_requests() {
            let me = me.clone();
            std::thread::spawn(move || me.handle(req));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_called_model_is_not_the_model_name() {
        let body = b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"model\"\r\n\r\nRIFF\r\n--b\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nlisten\r\n--b--\r\n";
        let (asked, out) = without_field(body, "b", "model");
        assert_eq!(asked.as_deref(), Some("listen"));
        assert!(
            String::from_utf8_lossy(&out).contains("RIFF"),
            "the file stays"
        );
    }
    use std::io::Read;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    const CHAT: &str = r#"{"model":"talk","messages":[]}"#;

    #[derive(Clone, Default)]
    struct Upstream(Arc<Mutex<Vec<serde_json::Value>>>);
    impl Upstream {
        fn last_body(&self) -> serde_json::Value {
            self.0.lock().unwrap().last().cloned().unwrap()
        }
        fn calls(&self) -> usize {
            self.0.lock().unwrap().len()
        }
    }

    /// Sends three chunks 300 ms apart.
    struct Slow(u8);
    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 3 {
                return Ok(0);
            }
            if self.0 > 0 {
                std::thread::sleep(Duration::from_millis(300));
            }
            self.0 += 1;
            let chunk = format!("data: {{\"n\":{}}}\n\n", self.0);
            buf[..chunk.len()].copy_from_slice(chunk.as_bytes());
            Ok(chunk.len())
        }
    }

    fn fake_upstream() -> (u16, Upstream) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let up = Upstream::default();
        let rec = up.clone();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let mut v: serde_json::Value = serde_json::from_str(&body)
                    .unwrap_or_else(|_| serde_json::json!({ "_raw": body }));
                v["_path"] = serde_json::json!(req.url());
                v["_type"] = serde_json::json!(req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Content-Type"))
                    .map(|h| h.value.to_string()));
                let auth = req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .map(|h| h.value.to_string());
                v["_auth"] = serde_json::json!(auth);
                let stream = v["stream"] == true;
                rec.0.lock().unwrap().push(v);
                if stream {
                    let _ = stream_reply(req, 200, "text/event-stream", Slow(0));
                } else {
                    let _ = req.respond(tiny_http::Response::from_string(r#"{"choices":[]}"#));
                }
            }
        });
        (port, up)
    }

    fn start_pair() -> (Gateway, Upstream) {
        let (upstream, up) = fake_upstream();
        // claim a port and keep it: a port picked first and bound later can be
        // taken by a test running beside this one
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let g = Gateway {
            port: server.server_addr().to_ip().unwrap().port(),
            key: new_key(),
            routes: Arc::new(RwLock::new(Routes {
                aliases: BTreeMap::from([
                    ("talk".into(), "minicpm5-15b-a2.5b".into()),
                    ("quick".into(), "lfm3-1.7b".into()),
                    ("listen".into(), "cohere-transcribe-nano".into()),
                ]),
                ids: vec![
                    "minicpm5-15b-a2.5b".into(),
                    "lfm3-1.7b".into(),
                    "cohere-transcribe-nano".into(),
                ],
                upstream,
                upstream_key: "engine-secret".into(),
            })),
        };
        let run = g.clone();
        std::thread::spawn(move || run.serve_on(server));
        let t = Instant::now();
        while ureq::get(&format!("http://127.0.0.1:{}/health", g.port))
            .call()
            .is_err()
        {
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "gateway never came up"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        (g, up)
    }

    struct Reply {
        status: u16,
        body: String,
    }
    fn send(r: ureq::Request, key: Option<&str>, body: Option<&str>) -> Reply {
        let r = match key {
            Some(k) => r.set("Authorization", &format!("Bearer {k}")),
            None => r,
        };
        let res = match body {
            Some(b) => r.set("Content-Type", "application/json").send_string(b),
            None => r.call(),
        };
        match res {
            Ok(x) | Err(ureq::Error::Status(_, x)) => Reply {
                status: x.status(),
                body: x.into_string().unwrap(),
            },
            Err(e) => panic!("{e}"),
        }
    }
    fn post(g: &Gateway, key: Option<&str>, body: &str) -> Reply {
        send(
            ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", g.port)),
            key,
            Some(body),
        )
    }

    #[test]
    fn the_engine_gets_its_own_key_not_the_clients() {
        let (g, up) = start_pair();
        post(&g, Some(&g.key), CHAT);
        assert_eq!(up.last_body()["_auth"], "Bearer engine-secret");
    }

    #[test]
    fn listen_on_a_busy_port_fails_at_once() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let g = Gateway {
            port,
            key: new_key(),
            routes: Default::default(),
        };
        assert!(g.listen().is_err());
    }

    #[test]
    fn quick_is_sent_without_thinking() {
        let (g, up) = start_pair();
        post(&g, Some(&g.key), r#"{"model":"quick","messages":[]}"#);
        assert_eq!(
            up.last_body()["chat_template_kwargs"]["enable_thinking"],
            false
        );
    }

    #[test]
    fn choosing_another_model_works_at_once_on_a_running_gateway() {
        let (g, up) = start_pair();
        g.routes
            .write()
            .unwrap()
            .aliases
            .insert("talk".into(), "lfm3-1.7b".into());
        post(&g, Some(&g.key), CHAT);
        assert_eq!(up.last_body()["model"], "lfm3-1.7b");
    }

    #[test]
    fn talk_keeps_thinking() {
        let (g, up) = start_pair();
        post(&g, Some(&g.key), CHAT);
        assert!(up.last_body().get("chat_template_kwargs").is_none());
    }

    #[test]
    fn client_choice_wins() {
        let (g, up) = start_pair();
        post(
            &g,
            Some(&g.key),
            r#"{"model":"quick","chat_template_kwargs":{"enable_thinking":true},"messages":[]}"#,
        );
        assert_eq!(
            up.last_body()["chat_template_kwargs"]["enable_thinking"],
            true
        );
    }

    #[test]
    fn missing_key_is_refused() {
        let (g, up) = start_pair();
        let r = post(&g, None, CHAT);
        assert_eq!(r.status, 401);
        assert!(r.body.contains("horse key"));
        assert_eq!(up.calls(), 0);
    }
    #[test]
    fn wrong_key_is_refused() {
        let (g, _) = start_pair();
        assert_eq!(post(&g, Some("nope"), CHAT).status, 401);
    }
    #[test]
    fn x_api_key_header_works() {
        let (g, _) = start_pair();
        let r = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", g.port))
            .set("x-api-key", &g.key);
        assert_eq!(send(r, None, Some(CHAT)).status, 200);
    }
    #[test]
    fn alias_is_rewritten_to_the_model_id() {
        let (g, up) = start_pair();
        assert_eq!(
            post(&g, Some(&g.key), r#"{"model":"talk","messages":[]}"#).status,
            200
        );
        assert_eq!(up.last_body()["model"], "minicpm5-15b-a2.5b");
    }
    #[test]
    fn no_model_means_talk() {
        let (g, up) = start_pair();
        post(&g, Some(&g.key), r#"{"messages":[]}"#);
        assert_eq!(up.last_body()["model"], "minicpm5-15b-a2.5b");
    }
    #[test]
    fn unknown_model_is_404_and_lists_names() {
        let (g, up) = start_pair();
        let r = post(&g, Some(&g.key), r#"{"model":"gpt-9","messages":[]}"#);
        assert_eq!(r.status, 404);
        assert!(r.body.contains("talk") && r.body.contains("lfm3-1.7b"));
        assert_eq!(up.calls(), 0);
    }
    #[test]
    fn bad_json_is_400() {
        let (g, up) = start_pair();
        assert_eq!(post(&g, Some(&g.key), "{not json").status, 400);
        assert_eq!(up.calls(), 0);
    }
    #[test]
    fn models_list_has_aliases_and_ids() {
        let (g, _) = start_pair();
        let r = send(
            ureq::get(&format!("http://127.0.0.1:{}/v1/models", g.port)),
            Some(&g.key),
            None,
        );
        assert_eq!(r.status, 200);
        let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
        let ids: Vec<&str> = v["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&"talk") && ids.contains(&"lfm3-1.7b"));
        assert_eq!(v["data"][0]["owned_by"], "super-power-horse");
    }
    #[test]
    fn stream_arrives_before_the_answer_ends() {
        let (g, _) = start_pair();
        let t = Instant::now();
        let res = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", g.port))
            .set("Authorization", &format!("Bearer {}", g.key))
            .send_string(r#"{"model":"talk","stream":true,"messages":[]}"#)
            .unwrap();
        let mut r = res.into_reader();
        let mut buf = [0u8; 64];
        let n = r.read(&mut buf).unwrap();
        assert!(
            n > 0 && t.elapsed() < Duration::from_millis(500),
            "first chunk after {:?}",
            t.elapsed()
        );
        let mut rest = String::new();
        r.read_to_string(&mut rest).unwrap();
        assert!(rest.contains("\"n\":3"));
    }
    /// A form with these fields (name, value) and a sound file.
    fn form(fields: &[(&str, &str)]) -> String {
        let mut b = String::new();
        for (k, v) in fields {
            b += &format!("--XyZ\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n");
        }
        b + "--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF-sound\r\n--XyZ--\r\n"
    }
    fn transcribe(g: &Gateway, body: &str) -> Reply {
        let r = ureq::post(&format!(
            "http://127.0.0.1:{}/v1/audio/transcriptions",
            g.port
        ))
        .set("Authorization", &format!("Bearer {}", g.key))
        .set("Content-Type", "multipart/form-data; boundary=XyZ");
        match r.send_string(body) {
            Ok(x) | Err(ureq::Error::Status(_, x)) => Reply {
                status: x.status(),
                body: x.into_string().unwrap(),
            },
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn listen_reaches_the_speech_model_with_the_sound_intact() {
        let (g, up) = start_pair();
        let r = transcribe(&g, &form(&[("model", "listen"), ("language", "en")]));
        assert_eq!(r.status, 200);
        let got = up.last_body();
        assert_eq!(got["_path"], "/v1/audio/transcriptions");
        assert_eq!(got["_auth"], "Bearer engine-secret");
        assert_eq!(got["_type"], "multipart/form-data; boundary=XyZ");
        let raw = got["_raw"].as_str().unwrap();
        assert!(
            raw.contains("name=\"model\"\r\n\r\ncohere-transcribe-nano\r\n"),
            "{raw}"
        );
        assert!(!raw.contains("\r\nlisten\r\n"), "{raw}");
        assert!(raw.contains("name=\"language\"\r\n\r\nen\r\n"));
        assert!(raw.contains("RIFF-sound\r\n--XyZ"));
        assert!(raw.ends_with("--XyZ--\r\n"), "{raw}");
    }

    #[test]
    fn no_model_in_the_form_means_listen() {
        let (g, up) = start_pair();
        assert_eq!(transcribe(&g, &form(&[])).status, 200);
        let raw = up.last_body()["_raw"].as_str().unwrap().to_string();
        assert!(raw.contains("cohere-transcribe-nano"), "{raw}");
    }

    #[test]
    fn unknown_speech_model_is_404() {
        let (g, up) = start_pair();
        let r = transcribe(&g, &form(&[("model", "whisper-9")]));
        assert_eq!(r.status, 404);
        assert_eq!(up.calls(), 0);
        let r = ureq::post(&format!(
            "http://127.0.0.1:{}/v1/audio/transcriptions",
            g.port
        ))
        .set("Authorization", &format!("Bearer {}", g.key))
        .send_string("not a form");
        assert!(matches!(r, Err(ureq::Error::Status(400, _))));
    }

    #[test]
    fn health_needs_no_key() {
        let (g, _) = start_pair();
        assert_eq!(
            send(
                ureq::get(&format!("http://127.0.0.1:{}/health", g.port)),
                None,
                None
            )
            .status,
            200
        );
    }
    #[test]
    fn keys_are_random_and_marked() {
        let (a, b) = (new_key(), new_key());
        assert!(a.starts_with("horse-") && a.len() == 38 && a != b);
    }
}
