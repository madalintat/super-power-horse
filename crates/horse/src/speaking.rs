//! Speak in the panel: the words typed in the box, said out loud.
use crate::app::Shared;
use horse_core::{config, engines, machine, speak};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What the page hears about the words being said.
#[derive(Serialize, Clone)]
#[serde(tag = "kind")]
pub enum Said {
    Waiting { text: String },
    Speaking,
    Done,
    Failed { text: String },
}

/// Says `text` out loud; one at a time.
#[tauri::command]
pub fn say(
    text: String,
    on: tauri::ipc::Channel<Said>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    use tauri::Manager;
    let shared = app.state::<Shared>();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut s = shared.speaking.lock().unwrap();
        if s.is_some() {
            return Err("Something is already being said. Wait for it, or stop it.".into());
        }
        *s = Some(stop.clone());
    }
    shared.busy.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let said = (|| {
            let cfg = config::load_or_create()?;
            let mut shown = u64::MAX;
            let mut progress = |done: u64, total: u64| {
                if done >> 20 != shown {
                    shown = done >> 20;
                    let _ = on.send(Said::Waiting {
                        text: format!("Getting the voice ready, {shown} of {} MB", total >> 20),
                    });
                }
            };
            let server = engines::ensure_llama(&machine::detect(), &mut progress)?;
            let voice = speak::ensure_voice(&cfg.models_dir, &mut progress)?;
            let _ = on.send(Said::Speaking);
            let tts = server.with_file_name("llama-tts");
            speak::speak(&tts, &voice, &text, std::path::Path::new("pw-play"), &stop)
        })();
        if said.is_ok() {
            let sheet = crate::sheets::finished(horse_core::sheets::Kind::Speak, &text, started);
            crate::sheets::keep(&sheet, &[]);
        }
        let s = app.state::<Shared>();
        *s.speaking.lock().unwrap() = None;
        s.busy.fetch_sub(1, Ordering::SeqCst);
        let _ = on.send(match said {
            Ok(()) => Said::Done,
            Err(text) => Said::Failed { text },
        });
    });
    Ok(())
}

#[tauri::command]
pub fn stop_speaking(app: tauri::AppHandle) {
    use tauri::Manager;
    if let Some(s) = app.state::<Shared>().speaking.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}
