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
    Piece { done: usize, total: usize },
    Done { text: String },
    Failed { text: String },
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
    std::thread::spawn(move || {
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
