//! Talk: a spoken turn. The microphone ends by itself once you have spoken
//! and gone quiet, and an answer is said sentence by sentence while it is
//! still being written, with the marks of its formatting left unsaid.
use std::path::Path;

/// What the microphone has heard so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Heard {
    Listening,
    /// Speech, then a long enough quiet: the turn is over.
    Over,
    /// Nothing said for the first eight seconds.
    Nothing,
}

/// 20 ms of sound at 16 kHz.
const FRAME: usize = 320;
/// Frames of quiet after speech that end the turn: 1.2 s.
const QUIET_END: usize = 60;
/// Frames of sound that count as having said something: 0.2 s, so a click is not speech.
const SPOKE: usize = 10;
/// Frames with nothing said before giving up: 8 s, which also ends a hands-free conversation.
const NOTHING: usize = 400;

/// The end-of-turn detector, fed 16 kHz mono samples as they are recorded.
/// shortcut: loudness against the room's quietest moment; a voice-activity model
/// (Silero, Smart Turn) would also tell speech from a radio, swap it in here if that matters.
pub struct Turn {
    part: Vec<i16>,
    floor: f32,
    loud: usize,
    quiet: usize,
    frames: usize,
    level: f32,
}

impl Turn {
    pub fn new() -> Turn {
        Turn {
            part: Vec::with_capacity(FRAME),
            floor: f32::INFINITY,
            loud: 0,
            quiet: 0,
            frames: 0,
            level: 0.0,
        }
    }

    pub fn hear(&mut self, samples: &[i16]) -> Heard {
        for &s in samples {
            self.part.push(s);
            if self.part.len() < FRAME {
                continue;
            }
            let sum: f32 = self
                .part
                .iter()
                .map(|&x| (x as f32 / 32768.0).powi(2))
                .sum();
            let rms = (sum / FRAME as f32).sqrt();
            self.part.clear();
            self.frames += 1;
            self.floor = self.floor.min(rms);
            // above the room's own noise; a voice at a laptop is well over -30 dBFS
            let loud = rms > (self.floor * 4.0).clamp(0.01, 0.03);
            self.level = ((20.0 * rms.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
            if loud {
                self.loud += 1;
                self.quiet = 0;
            } else {
                self.quiet += 1;
            }
            if self.loud >= SPOKE && self.quiet >= QUIET_END {
                return Heard::Over;
            }
            if self.loud < SPOKE && self.frames >= NOTHING {
                return Heard::Nothing;
            }
        }
        Heard::Listening
    }

    /// How loud the latest sound was, 0 to 1, for the meter.
    pub fn level(&self) -> f32 {
        self.level
    }
}

impl Default for Turn {
    fn default() -> Self {
        Turn::new()
    }
}

/// The samples added to a growing 16-bit WAV file since the last read.
#[derive(Default)]
pub struct Tail {
    at: Option<u64>,
}

impl Tail {
    pub fn read(&mut self, wav: &Path) -> Vec<i16> {
        use std::io::{Read, Seek};
        let Ok(mut f) = std::fs::File::open(wav) else {
            return vec![];
        };
        if self.at.is_none() {
            let mut head = Vec::new();
            let _ = f.by_ref().take(4096).read_to_end(&mut head);
            let mut pos = 12;
            while pos + 8 <= head.len() {
                let size = u32::from_le_bytes(head[pos + 4..pos + 8].try_into().unwrap()) as usize;
                if &head[pos..pos + 4] == b"data" {
                    self.at = Some(pos as u64 + 8);
                    break;
                }
                pos += 8 + size + size % 2;
            }
        }
        let Some(at) = self.at else { return vec![] };
        let mut bytes = Vec::new();
        if f.seek(std::io::SeekFrom::Start(at)).is_err() || f.read_to_end(&mut bytes).is_err() {
            return vec![];
        }
        bytes.truncate(bytes.len() & !1);
        self.at = Some(at + bytes.len() as u64);
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect()
    }
}

/// The longest one spoken turn may last: a room that never goes quiet (a
/// television, music) would otherwise keep the microphone on for good.
pub const TURN_LONGEST: std::time::Duration = std::time::Duration::from_secs(120);

/// Listens on `mic` until the turn is over: true when it was spoken and then
/// quiet, or what `ended` says (it waits a moment for the person to end it:
/// true keeps the recording, false throws it away).
pub fn wait_turn(
    mic: &crate::listen::Mic,
    ended: &mut dyn FnMut() -> Option<bool>,
    level: &mut dyn FnMut(f32),
    longest: std::time::Duration,
) -> Result<bool, String> {
    let (mut turn, mut tail) = (Turn::new(), Tail::default());
    let began = std::time::Instant::now();
    loop {
        if let Some(keep) = ended() {
            return Ok(keep);
        }
        if began.elapsed() > longest {
            return Ok(true);
        }
        let heard = turn.hear(&tail.read(mic.file()));
        level(turn.level());
        match heard {
            Heard::Listening => {}
            Heard::Over => return Ok(true),
            Heard::Nothing => return Err("Nothing was heard.".into()),
        }
    }
}

/// An answer as it streams in, cut into sentences fit to be said.
#[derive(Default)]
pub struct Spoken {
    raw: String,
    /// How much of the speakable text has been handed out.
    said: usize,
}

impl Spoken {
    /// The sentences that `words` completed.
    pub fn push(&mut self, words: &str) -> Vec<String> {
        self.raw.push_str(words);
        self.take(false)
    }

    /// Whatever is left, once the answer is over.
    pub fn finish(&mut self) -> Vec<String> {
        self.take(true)
    }

    fn take(&mut self, done: bool) -> Vec<String> {
        let clean = speakable(&self.raw, done);
        let rest = clean.get(self.said..).unwrap_or("");
        let (pieces, used) = crate::speak::cut(rest, done);
        self.said += used;
        pieces
            .iter()
            .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    }
}

/// Markdown as it would be read aloud: marks, code and links left out, each
/// line a sentence of its own. `done` says the last line is complete; until
/// then the text only grows at its end, so sentences already said stay said.
fn speakable(md: &str, done: bool) -> String {
    let mut out = String::new();
    let mut code = false;
    for line in md.split_inclusive('\n') {
        let complete = done || line.ends_with('\n');
        let t = line.trim();
        if t.starts_with("```") {
            if !code {
                out.push_str("The code is on the sheet.\n");
            }
            code = !code;
            continue;
        }
        if code || (t.contains('-') && t.chars().all(|c| "|-: ".contains(c))) {
            continue;
        }
        let t = t.trim_start_matches(['#', '>', ' ']);
        let t = ["- ", "* ", "+ "]
            .iter()
            .find_map(|m| t.strip_prefix(m))
            .or_else(|| {
                let n = t.find(|c: char| !c.is_ascii_digit()).filter(|&n| n > 0)?;
                t[n..].strip_prefix(". ").or(t[n..].strip_prefix(") "))
            })
            .unwrap_or(t);
        let mut text = String::new();
        let mut chars = t.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' | '`' | '[' => {}
                '|' => text.push(' '),
                // a link's address, up to its ")" (or the end, while it is still coming)
                ']' if chars.peek() == Some(&'(') => {
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                _ => text.push(c),
            }
        }
        let words: Vec<&str> = text
            .split_whitespace()
            .filter(|w| {
                !(w.starts_with("http://") || w.starts_with("https://") || w.starts_with("www."))
            })
            .collect();
        let text = words.join(" ");
        if text.is_empty() {
            continue;
        }
        out.push_str(&text);
        if complete {
            if !text.ends_with(['.', '!', '?', ':', ';', ',', '…']) {
                out.push('.');
            }
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 16000;

    fn tone(secs: f32, amp: f32) -> Vec<i16> {
        (0..(secs * RATE as f32) as usize)
            .map(|i| ((i as f32 * 0.07).sin() * amp * 32767.0) as i16)
            .collect()
    }

    /// Feeds `s` in 100 ms pieces, as the recording grows; the seconds at which it said Over or Nothing.
    fn run(s: &[i16]) -> Option<(Heard, f32)> {
        let mut t = Turn::new();
        for (i, c) in s.chunks(RATE / 10).enumerate() {
            match t.hear(c) {
                Heard::Listening => {}
                h => return Some((h, (i + 1) as f32 / 10.0)),
            }
        }
        None
    }

    fn wav(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut w = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&[1, 0, 1, 0]);
        w.extend_from_slice(&16000u32.to_le_bytes());
        w.extend_from_slice(&32000u32.to_le_bytes());
        w.extend_from_slice(&[2, 0, 16, 0]);
        w.extend_from_slice(b"data\0\0\0\0"); // sizes unknown while it records
        w.extend_from_slice(&data);
        w
    }

    #[test]
    fn speech_then_a_long_quiet_ends_the_turn_about_1_2_s_after_the_speech() {
        let s = [tone(0.5, 0.0005), tone(1.5, 0.2), tone(3.0, 0.0005)].concat();
        let (h, at) = run(&s).unwrap();
        assert_eq!(h, Heard::Over);
        assert!((3.1..=3.4).contains(&at), "ended at {at} s");
    }

    #[test]
    fn short_pauses_between_words_do_not_end_it() {
        let s = [
            tone(1.0, 0.2),
            tone(0.8, 0.0),
            tone(1.0, 0.2),
            tone(0.9, 0.001),
            tone(0.5, 0.2),
        ]
        .concat();
        assert_eq!(run(&s), None);
    }

    #[test]
    fn quiet_before_anything_is_said_never_ends_it_early() {
        assert_eq!(run(&tone(4.0, 0.0005)), None);
        // a click is not speech
        let s = [tone(1.0, 0.0), tone(0.05, 0.5), tone(3.0, 0.0)].concat();
        assert_eq!(run(&s), None);
    }

    #[test]
    fn nothing_said_for_eight_seconds_gives_up() {
        let (h, at) = run(&tone(12.0, 0.0005)).unwrap();
        assert_eq!(h, Heard::Nothing);
        assert!((7.9..=8.2).contains(&at), "gave up at {at} s");
    }

    #[test]
    fn a_noisy_room_is_not_speech_but_a_voice_over_it_is() {
        let noise = |secs| tone(secs, 0.03);
        let s = [noise(1.0), tone(1.0, 0.3), noise(3.0)].concat();
        let (h, at) = run(&s).unwrap();
        assert_eq!(h, Heard::Over);
        assert!((3.1..=3.4).contains(&at), "ended at {at} s");
    }

    #[test]
    fn the_level_follows_the_sound() {
        let mut t = Turn::new();
        t.hear(&tone(0.1, 0.0005));
        let quiet = t.level();
        t.hear(&tone(0.1, 0.3));
        assert!(t.level() > 0.6 && quiet < 0.2, "{quiet} {}", t.level());
    }

    #[test]
    fn the_tail_of_a_growing_wav_is_read_piece_by_piece() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.wav");
        let all = wav(&[1, 2, 3, -4, 5]);
        let mut tail = Tail::default();
        assert!(tail.read(&p).is_empty(), "no file yet");
        std::fs::write(&p, &all[..30]).unwrap();
        assert!(tail.read(&p).is_empty(), "header not complete");
        std::fs::write(&p, &all[..44 + 3]).unwrap();
        assert_eq!(tail.read(&p), [1], "half a sample waits");
        std::fs::write(&p, &all).unwrap();
        assert_eq!(tail.read(&p), [2, 3, -4, 5]);
        assert!(tail.read(&p).is_empty());
    }

    fn said(pieces: &[&str]) -> Vec<String> {
        let mut s = Spoken::default();
        let mut out = vec![];
        for p in pieces {
            out.extend(s.push(p));
        }
        out.extend(s.finish());
        out
    }

    #[test]
    fn a_sentence_is_ready_as_soon_as_it_ends_in_the_stream() {
        let mut s = Spoken::default();
        assert!(s.push("The capital of France is").is_empty());
        assert!(
            s.push(" Paris, a city on the Seine.").is_empty(),
            "the end may be 1.5"
        );
        assert_eq!(
            s.push(" It"),
            ["The capital of France is Paris, a city on the Seine."]
        );
        assert!(s.push(" has about two million people").is_empty());
        assert_eq!(s.finish(), ["It has about two million people."]);
        assert!(s.finish().is_empty());
    }

    #[test]
    fn pieces_split_anywhere_come_out_the_same() {
        let text = "Version 1.5 is out today, with many fixes. Dr. Smith wrote most of it! Thanks.";
        let whole = said(&[text]);
        let bytes: Vec<String> = text.chars().map(String::from).collect();
        let refs: Vec<&str> = bytes.iter().map(String::as_str).collect();
        assert_eq!(said(&refs), whole);
        assert_eq!(
            whole,
            [
                "Version 1.5 is out today, with many fixes.",
                "Dr. Smith wrote most of it! Thanks."
            ]
        );
    }

    #[test]
    fn markdown_marks_are_not_said() {
        let md = "## Paris\n\nParis is **the capital** of *France*, and `the` largest city.\n\n- The Louvre museum\n- The Eiffel tower\n1. First, take the metro\n2) Then walk\n> A quote here\n\n| a | b |\n|---|---|\n| one | two |\n";
        let all = said(&[md]).join(" ");
        assert!(!all.contains(['*', '#', '`', '|', '>']), "{all}");
        assert!(
            !all.contains("1.") && !all.contains("2)") && !all.contains("---"),
            "{all}"
        );
        assert!(
            all.contains("Paris is the capital of France, and the largest city."),
            "{all}"
        );
        assert!(
            all.contains("The Louvre museum. The Eiffel tower."),
            "{all}"
        );
        assert!(all.contains("First, take the metro. Then walk."), "{all}");
    }

    #[test]
    fn code_and_links_are_not_read_out() {
        let md = "Run this to list files:\n```sh\nls -la /tmp. echo done.\n```\nSee [the manual](https://example.com/a.b) or https://x.org/y for more. That is all for now, enjoy it.";
        let all = said(&[md]).join(" ");
        assert!(!all.contains("ls -la") && !all.contains("echo"), "{all}");
        assert!(
            !all.contains("http") && !all.contains("example.com") && !all.contains("x.org"),
            "{all}"
        );
        assert!(all.contains("The code is on the sheet."), "{all}");
        assert!(all.contains("See the manual or for more."), "{all}");
        // streamed a few letters at a time, it is the same
        let bytes: Vec<String> = md
            .chars()
            .collect::<Vec<_>>()
            .chunks(3)
            .map(|c| c.iter().collect())
            .collect();
        let refs: Vec<&str> = bytes.iter().map(String::as_str).collect();
        assert_eq!(said(&refs).join(" "), all);
    }

    #[test]
    fn an_answer_of_only_code_says_where_it_is() {
        assert_eq!(
            said(&["```\nfn main() {}\n```"]),
            ["The code is on the sheet."]
        );
        assert!(said(&["  \n\n"]).is_empty());
    }

    /// A gateway that streams `pieces` 150 ms apart as a chat answer, and keeps the question.
    fn fake_model(pieces: &'static [&'static str]) -> (u16, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            // the question: its head, then as many bytes as it says
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let len = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if n == 0 || body.len() >= len {
                    let _ = tx.send(text);
                    break;
                }
            }
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            );
            for p in pieces {
                let v = serde_json::json!({"choices": [{"delta": {"content": p}}]});
                let _ = s.write_all(format!("data: {v}\n\n").as_bytes());
                let _ = s.flush();
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            let _ = s.write_all(b"data: [DONE]\n\n");
        });
        (port, rx)
    }

    /// A speech model that hears `words` in anything.
    fn fake_ears(words: &'static str) -> u16 {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let mut body = vec![];
                let _ = req.as_reader().read_to_end(&mut body);
                let text = serde_json::json!({ "text": words }).to_string();
                let _ = req.respond(tiny_http::Response::from_string(text));
            }
        });
        port
    }

    fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn nanos() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }

    #[test]
    fn a_room_that_never_goes_quiet_ends_the_turn_at_the_longest() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        // a television: loud from start to end
        std::fs::write(dir.join("tv.wav"), wav(&tone(20.0, 0.3))).unwrap();
        let recorder = script(
            dir,
            "pw-record",
            &format!(
                "for a; do out=$a; done; cat '{}' > \"$out\"; exec sleep 30",
                dir.join("tv.wav").display()
            ),
        );
        let mic = crate::listen::Mic::start(&recorder, None).unwrap();
        let t = std::time::Instant::now();
        let keep = wait_turn(
            &mic,
            &mut || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                None
            },
            &mut |_| {},
            std::time::Duration::from_secs(1),
        );
        assert_eq!(keep, Ok(true));
        assert!(
            t.elapsed() < std::time::Duration::from_secs(4),
            "{:?}",
            t.elapsed()
        );
    }

    #[test]
    fn a_spoken_turn_is_heard_answered_and_said_while_the_answer_is_still_written() {
        use std::sync::atomic::AtomicBool;
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            return eprintln!("skipped: no ffmpeg");
        }
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        // the recorder: a moment of quiet, a question, then quiet until it is told to stop
        let said = [tone(0.3, 0.0005), tone(0.8, 0.3), tone(2.0, 0.0005)].concat();
        std::fs::write(dir.join("said.wav"), wav(&said)).unwrap();
        let recorder = script(
            dir,
            "pw-record",
            &format!(
                "for a; do out=$a; done; cat '{}' > \"$out\"; exec sleep 30",
                dir.join("said.wav").display()
            ),
        );
        let mic = crate::listen::Mic::start(&recorder, None).unwrap();
        let t = std::time::Instant::now();
        let keep = wait_turn(
            &mic,
            &mut || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                None
            },
            &mut |_| {},
            TURN_LONGEST,
        );
        assert_eq!(keep, Ok(true), "the quiet after the question ends the turn");
        assert!(
            t.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            t.elapsed()
        );
        let (_scratch, file) = mic.finish().unwrap();

        let ears = fake_ears("What is the capital of France?");
        let stop = AtomicBool::new(false);
        let question =
            crate::listen::listen(&file, ears, "k", "listen", &mut |_, _| {}, &stop).unwrap();
        assert_eq!(question, "What is the capital of France?");

        let (model, asked) = fake_model(&[
            "**Paris** is the capital",
            " of France, on the Seine.",
            " It has a famous `tower`",
            " and many [museums](https://x.org).",
        ]);
        let (tx, rx) = std::sync::mpsc::channel();
        let (ended_tx, ended_rx) = std::sync::mpsc::channel();
        let mut spoken = Spoken::default();
        let mut tx = Some(tx);
        let _asking = crate::ask::ask(
            model,
            "k",
            "talk",
            vec![("user".into(), question)],
            move |p| {
                let rest = match p {
                    crate::ask::Piece::Words(w) => spoken.push(&w),
                    _ => {
                        let _ = ended_tx.send(nanos());
                        let rest = spoken.finish();
                        for s in rest {
                            let _ = tx.as_ref().unwrap().send(s);
                        }
                        tx = None; // the answer is over: nothing more to say
                        return;
                    }
                };
                for s in rest {
                    let _ = tx.as_ref().unwrap().send(s);
                }
            },
        );
        let tts = script(
            dir,
            "llama-tts",
            r#"while [ $# -gt 0 ]; do case "$1" in -p) t="$2"; shift;; -o) o="$2"; shift;; esac; shift; done
printf '%s|' "$t" > "$o""#,
        );
        let log = dir.join("played");
        let player = script(
            dir,
            "pw-play",
            &format!(
                "printf '%s %s\\n' \"$(date +%s%N)\" \"$(cat \"$1\")\" >> '{}'",
                log.display()
            ),
        );
        let voice = crate::speak::Voice {
            model: dir.join("k.gguf"),
            mmproj: dir.join("mm.gguf"),
            speaker: None,
        };
        crate::speak::speak_from(&tts, &voice, None, rx, &player, &stop, &mut |_| {}).unwrap();

        assert!(asked
            .recv()
            .unwrap()
            .contains("What is the capital of France?"));
        let played = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<(u128, &str)> = played
            .lines()
            .map(|l| {
                let (t, w) = l.split_once(' ').unwrap();
                (t.parse().unwrap(), w)
            })
            .collect();
        assert_eq!(
            lines.iter().map(|l| l.1).collect::<Vec<_>>(),
            [
                "Paris is the capital of France, on the Seine.|",
                "It has a famous tower and many museums.|"
            ]
        );
        let ended = ended_rx.recv().unwrap();
        assert!(
            lines[0].0 < ended,
            "the first sentence is said before the answer is over"
        );
    }
}
