//! Speak in the panel: an answer read aloud, or an answer to a spoken
//! question said out loud while it is written.
use crate::app::Shared;
use horse_core::{config, engines, machine, speak, talk, voices};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// What the page hears about the words being said.
#[derive(Serialize, Clone)]
#[serde(tag = "kind")]
pub enum Said {
    Waiting {
        text: String,
    },
    Speaking,
    /// How loud the voice playing is right now, 0 to 1.
    Level {
        level: f32,
    },
    Done,
    Failed {
        text: String,
    },
}

/// Says `text` out loud, stopping anything still being said. An `answer` is read without its
/// formatting marks, and is already a sheet, so it makes no Speak sheet.
#[tauri::command]
pub fn say(
    text: String,
    answer: Option<bool>,
    on: tauri::ipc::Channel<Said>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let answer = answer == Some(true);
    let pieces = to_say(&text, answer);
    say_with(pieces, None, on, app, (!answer).then_some(text))
}

/// A short sample of a voice and speaker, through the speakers: only ever when
/// the person presses Hear it.
#[tauri::command]
pub fn hear_voice(
    id: String,
    speaker: Option<String>,
    on: tauri::ipc::Channel<Said>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let cfg = config::load_or_create()?;
    let voice = voices::chosen(&cfg.models_dir, &id, speaker.as_deref())
        .ok_or_else(|| format!("There is no voice called \"{id}\" here."))?;
    let sample = speak::sentences("Hello. This is how I sound when I answer you.");
    say_with(sample, Some(voice), on, app, None)
}

/// Says `pieces` with `with` (the chosen voice when none), keeping `kept` as a Speak sheet.
fn say_with(
    pieces: Vec<String>,
    with: Option<speak::Voice>,
    on: tauri::ipc::Channel<Said>,
    app: tauri::AppHandle,
    kept: Option<String>,
) -> Result<(), String> {
    use tauri::Manager;
    let stop = Arc::new(AtomicBool::new(false));
    // the newest wins: whatever is still being said stops, as with a spoken answer
    if let Some(old) = app
        .state::<Shared>()
        .speaking
        .lock()
        .unwrap()
        .replace(stop.clone())
    {
        old.store(true, Ordering::SeqCst);
    }
    let (tx, rx) = mpsc::channel();
    for piece in pieces {
        let _ = tx.send(piece);
    }
    drop(tx);
    voice(app, on, stop, rx, with, kept);
    Ok(())
}

fn to_say(text: &str, answer: bool) -> Vec<String> {
    if !answer {
        return speak::sentences(text);
    }
    let mut spoken = talk::Spoken::default();
    let mut pieces = spoken.push(text);
    pieces.extend(spoken.finish());
    pieces
}

/// An answer said out loud while it is written: whole sentences go to the
/// voice as soon as they are complete.
pub struct Speaker {
    spoken: talk::Spoken,
    tx: Option<mpsc::Sender<String>>,
}

impl Speaker {
    /// Starts the voice; anything still being said stops first (the newest answer wins).
    pub fn start(app: tauri::AppHandle, on: tauri::ipc::Channel<Said>) -> Speaker {
        use tauri::Manager;
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = app
            .state::<Shared>()
            .speaking
            .lock()
            .unwrap()
            .replace(stop.clone())
        {
            old.store(true, Ordering::SeqCst);
        }
        let (tx, rx) = mpsc::channel();
        voice(app, on, stop, rx, None, None);
        Speaker {
            spoken: talk::Spoken::default(),
            tx: Some(tx),
        }
    }

    pub fn words(&mut self, words: &str) {
        let pieces = self.spoken.push(words);
        self.send(pieces);
    }

    /// The answer is over: the rest is said, then the voice ends.
    pub fn end(&mut self) {
        let pieces = self.spoken.finish();
        self.send(pieces);
        self.tx = None;
    }

    fn send(&self, pieces: Vec<String>) {
        if let Some(tx) = &self.tx {
            for p in pieces {
                let _ = tx.send(p);
            }
        }
    }
}

/// Says the sentences from `pieces` on a thread of its own, with the chosen voice
/// unless `with` names one; `kept` makes a Speak sheet when all was said.
fn voice(
    app: tauri::AppHandle,
    on: tauri::ipc::Channel<Said>,
    stop: Arc<AtomicBool>,
    pieces: mpsc::Receiver<String>,
    with: Option<speak::Voice>,
    kept: Option<String>,
) {
    use tauri::Manager;
    app.state::<Shared>().busy.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let said = (|| {
            let cfg = config::load_or_create()?;
            let mut shown = u64::MAX;
            let mut fetching: Option<horse_core::status::Downloading> = None;
            let mut progress = |done: u64, total: u64| {
                fetching
                    .get_or_insert_with(|| {
                        horse_core::status::Downloading::start(
                            "voice",
                            "Getting the voice ready",
                            None,
                        )
                    })
                    .progress(done, total);
                if done >= total {
                    fetching = None;
                }
                if done >> 20 != shown {
                    shown = done >> 20;
                    let _ = on.send(Said::Waiting {
                        text: format!("Getting the voice ready, {shown} of {} MB", total >> 20),
                    });
                }
            };
            let server = engines::ensure_llama(&machine::detect(), &mut progress)?;
            let voice = match with {
                Some(v) => v,
                None => voices::to_use(
                    &cfg.models_dir,
                    cfg.voice.as_deref(),
                    cfg.speaker.as_deref(),
                    &mut progress,
                )?,
            };
            // the voice kept running; llama-tts makes each sentence if it cannot start
            let resident = voices::resident(&server, &voice).ok();
            let _ = on.send(Said::Speaking);
            let tts = server.with_file_name("llama-tts");
            let at = resident.as_ref().map(|r| (r.port, r.key.clone()));
            speak::speak_from(
                &tts,
                &voice,
                at,
                pieces,
                &speak::player(),
                &stop,
                &mut |level| {
                    let _ = on.send(Said::Level { level });
                },
            )
        })();
        if let (Ok(()), Some(text)) = (&said, kept) {
            let sheet = crate::sheets::finished(horse_core::sheets::Kind::Speak, &text, started);
            crate::sheets::keep(&sheet, &[]);
        }
        let s = app.state::<Shared>();
        {
            // a newer voice may have taken the place already; it keeps it
            let mut slot = s.speaking.lock().unwrap();
            if slot.as_ref().is_some_and(|f| Arc::ptr_eq(f, &stop)) {
                *slot = None;
            }
        }
        s.busy.fetch_sub(1, Ordering::SeqCst);
        let _ = on.send(match said {
            Ok(()) => Said::Done,
            Err(text) => Said::Failed { text },
        });
    });
}

#[tauri::command]
pub fn stop_speaking(app: tauri::AppHandle) {
    use tauri::Manager;
    if let Some(s) = app.state::<Shared>().speaking.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_answer_is_read_without_its_marks() {
        let said = super::to_say(
            "**Paris** is the capital of `France`, by far.\n\n- It is big.",
            true,
        )
        .join(" ");
        assert!(!said.contains('*') && !said.contains('`'), "{said}");
        assert!(said.contains("Paris is the capital of France"), "{said}");
        // typed words are said as they are
        assert_eq!(
            super::to_say("Good morning, the kettle is on.", false),
            ["Good morning, the kettle is on."]
        );
    }
}
