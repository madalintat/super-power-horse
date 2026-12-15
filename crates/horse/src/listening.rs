//! Listen in the panel: a recording or video dropped on it, or its path
//! pasted in the box, written down by the speech model.
use crate::app::Shared;
use horse_core::listen;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What the page hears about a recording being written down.
#[derive(Serialize, Clone)]
#[serde(tag = "kind")]
pub enum Heard {
    /// The microphone is on.
    Recording,
    /// How loud it is right now, 0 to 1 (while talking).
    Level {
        level: f32,
    },
    Piece {
        done: usize,
        total: usize,
    },
    Done {
        text: String,
    },
    Failed {
        text: String,
    },
}

/// A path as people paste it: quoted, from a file manager as `file://` with
/// `%20` for spaces, or starting with `~`.
fn resolve(said: &str, home: &std::path::Path) -> PathBuf {
    let s = said.trim().trim_matches(|c| c == '\'' || c == '"');
    if let Some(rest) = s.strip_prefix("file://") {
        let b = rest.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            let hex = (b[i] == b'%' && i + 3 <= b.len())
                .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok())
                .flatten()
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            match hex {
                Some(h) => {
                    out.push(h);
                    i += 3;
                }
                None => {
                    out.push(b[i]);
                    i += 1;
                }
            }
        }
        return PathBuf::from(String::from_utf8_lossy(&out).to_string());
    }
    match s.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(s),
    }
}

/// Writes down the words in `path`; progress and the words come on `on`. One at a time.
#[tauri::command]
pub fn listen_file(
    path: String,
    on: tauri::ipc::Channel<Heard>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    use tauri::Manager;
    let shared = app.state::<Shared>();
    let file = resolve(&path, &dirs::home_dir().unwrap_or_default());
    if !file.is_file() {
        return Err(format!("There is no file at {}.", file.display()));
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut l = shared.listening.lock().unwrap();
        if l.is_some() {
            return Err(
                "A recording is already being written down. Wait for it, or stop it.".into(),
            );
        }
        *l = Some(stop.clone());
    }
    shared.busy.fetch_add(1, Ordering::SeqCst);
    let (port, key) = shared.link();
    let name = file
        .file_name()
        .map_or(path.clone(), |n| n.to_string_lossy().to_string());
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let words = listen::listen(
            &file,
            port,
            &key,
            "listen",
            &mut |done, total| {
                let _ = on.send(Heard::Piece { done, total });
            },
            &stop,
        );
        keep_words(&app, &name, &words, started);
        let s = app.state::<Shared>();
        *s.listening.lock().unwrap() = None;
        s.busy.fetch_sub(1, Ordering::SeqCst);
        let _ = on.send(match words {
            Ok(text) => Heard::Done { text },
            Err(text) => Heard::Failed { text },
        });
    });
    Ok(())
}

/// Words written down become a sheet; the recording itself never does.
fn keep_words(
    app: &tauri::AppHandle,
    title: &str,
    words: &Result<String, String>,
    started: std::time::Instant,
) {
    use tauri::Manager;
    let Ok(text) = words else { return };
    if text.trim().is_empty() {
        return;
    }
    let mut sheet = crate::sheets::finished(horse_core::sheets::Kind::Listen, title, started);
    sheet.text = text.clone();
    sheet.model = app.state::<Shared>().shelf.resolve("listen").ok();
    crate::sheets::keep(&sheet, &[]);
}

/// Longest a recording runs before it is ended by itself.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Records the microphone until `finish_record`; then, if kept, writes it down like a file.
/// With `talk` it also ends by itself once something was said and then it went
/// quiet, and the words are a question for Ask rather than a sheet of their own.
#[tauri::command]
pub fn record(
    on: tauri::ipc::Channel<Heard>,
    talk: Option<bool>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let talk = talk == Some(true);
    use tauri::Manager;
    let shared = app.state::<Shared>();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut l = shared.listening.lock().unwrap();
        if l.is_some() {
            return Err("Something is already being written down. Wait for it, or stop it.".into());
        }
        *l = Some(stop.clone());
    }
    shared.busy.fetch_add(1, Ordering::SeqCst);
    let (keep_tx, keep_rx) = std::sync::mpsc::channel::<bool>();
    *shared.recorder.lock().unwrap() = Some(keep_tx);
    let (port, key) = shared.link();
    // its own thread for the whole recording: the recorder is tied to the thread that starts it
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let target = std::env::var("HORSE_MIC").ok();
        let words = listen::Mic::start(std::path::Path::new("pw-record"), target.as_deref())
            .and_then(|mic| {
                let _ = on.send(Heard::Recording);
                // ended by finish_record, or by itself (after LONGEST, or in talk when you
                // have gone quiet); a closed channel is a cancel
                let keep = if talk {
                    let tick = std::time::Duration::from_millis(100);
                    horse_core::talk::wait_turn(
                        &mic,
                        &mut || match keep_rx.recv_timeout(tick) {
                            Ok(k) => Some(k),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                            Err(_) => Some(false),
                        },
                        &mut |level| {
                            let _ = on.send(Heard::Level { level });
                        },
                        horse_core::talk::TURN_LONGEST,
                    )?
                } else {
                    keep_rx
                        .recv_timeout(LONGEST)
                        .unwrap_or_else(|e| matches!(e, std::sync::mpsc::RecvTimeoutError::Timeout))
                };
                // decided: a Cancel from now on stops the writing down instead (finish_record)
                app.state::<Shared>().recorder.lock().unwrap().take();
                if !keep {
                    return Err("Cancelled. The recording was thrown away.".to_string());
                }
                let (_scratch, file) = mic.finish()?;
                listen::listen(
                    &file,
                    port,
                    &key,
                    "listen",
                    &mut |done, total| {
                        let _ = on.send(Heard::Piece { done, total });
                    },
                    &stop,
                )
            });
        if !talk {
            keep_words(&app, "From the microphone", &words, started);
        }
        let s = app.state::<Shared>();
        *s.recorder.lock().unwrap() = None;
        *s.listening.lock().unwrap() = None;
        s.busy.fetch_sub(1, Ordering::SeqCst);
        let _ = on.send(match words {
            Ok(text) => Heard::Done { text },
            Err(text) => Heard::Failed { text },
        });
    });
    Ok(())
}

/// Ends the recording: `keep` writes it down, otherwise it is thrown away.
#[tauri::command]
pub fn finish_record(keep: bool, app: tauri::AppHandle) {
    use tauri::Manager;
    let shared = app.state::<Shared>();
    let recorder = shared.recorder.lock().unwrap().take();
    match recorder {
        Some(tx) => {
            let _ = tx.send(keep);
        }
        // the recording already ended by itself: a Cancel stops its writing down
        None if !keep => {
            if let Some(s) = shared.listening.lock().unwrap().as_ref() {
                s.store(true, Ordering::SeqCst);
            }
        }
        None => {}
    }
}

#[tauri::command]
pub fn stop_listen(app: tauri::AppHandle) {
    use tauri::Manager;
    if let Some(s) = app.state::<Shared>().listening.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_read_the_way_people_paste_it() {
        let home = std::path::Path::new("/home/u");
        assert_eq!(resolve("/a/b.mp3", home), PathBuf::from("/a/b.mp3"));
        assert_eq!(
            resolve("  '/a/my talk.mp4' ", home),
            PathBuf::from("/a/my talk.mp4")
        );
        assert_eq!(resolve("\"/a/b.wav\"", home), PathBuf::from("/a/b.wav"));
        assert_eq!(
            resolve("~/Music/x.ogg", home),
            PathBuf::from("/home/u/Music/x.ogg")
        );
        assert_eq!(
            resolve("file:///a/my%20talk.mp4", home),
            PathBuf::from("/a/my talk.mp4")
        );
        assert_eq!(
            resolve("file:///a/caf%C3%A9.mp3", home),
            PathBuf::from("/a/café.mp3")
        );
    }
}
