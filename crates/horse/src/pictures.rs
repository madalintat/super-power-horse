//! Draw: one long-lived thread owns the drawing engine (it dies with the thread
//! that starts it), starts it on the first picture and stops it after a while
//! with nothing to draw.
use crate::app::Shared;
use base64::Engine as _;
use horse_core::{config, draw, engines, machine, status};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// A picture this size in this many steps: 768 x 768 in 8 steps is about 40 s on a 4 GB card.
const SIZE: (u32, u32, u32) = (768, 768, 8);
/// Tried once when the card is too full for SIZE.
const SMALLER: (u32, u32, u32) = (512, 512, 8);
const IDLE: Duration = Duration::from_secs(5 * 60);

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind")]
pub enum Piece {
    /// Not drawing yet; the text says what is happening.
    Waiting {
        text: String,
    },
    /// Drawing: steps done of total, with the latest preview (base64 PNG).
    Step {
        done: u32,
        total: u32,
        preview: Option<String>,
    },
    /// Saved at `path`; `image` is the picture itself (base64 PNG) for the panel to show.
    Done {
        path: String,
        image: String,
    },
    Failed {
        text: String,
    },
}

pub struct Request {
    pub prompt: String,
    pub on: Box<dyn FnMut(Piece) + Send>,
    pub stop: Arc<AtomicBool>,
}

pub enum Msg {
    Draw(Request),
    Quit,
}

/// Where pictures go: `~/Pictures/Super Power Horse`.
pub fn pictures_dir() -> PathBuf {
    dirs::picture_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Pictures")))
        .unwrap_or_default()
        .join("Super Power Horse")
}

/// Starts the drawing thread. `free_card` runs before each picture to make room on the card.
pub fn thread(free_card: impl Fn() + Send + 'static) -> mpsc::Sender<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut server: Option<draw::Server> = None;
        loop {
            match rx.recv_timeout(IDLE) {
                Ok(Msg::Draw(mut r)) => {
                    let piece =
                        match draw_one(&mut server, &r.prompt, &mut r.on, &r.stop, &free_card) {
                            Ok((path, png)) => Piece::Done {
                                path: path.display().to_string(),
                                image: base64::engine::general_purpose::STANDARD.encode(png),
                            },
                            Err(text) => Piece::Failed { text },
                        };
                    drawer(server.as_ref().map(|_| status::Drawer::Idle));
                    (r.on)(piece);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    server = None;
                    drawer(None);
                }
                _ => return,
            }
        }
    });
    tx
}

/// The drawing engine's state, on the board.
fn drawer(d: Option<status::Drawer>) {
    status::board().report(|f| f.drawer = d);
}

fn draw_one(
    server: &mut Option<draw::Server>,
    prompt: &str,
    on: &mut Box<dyn FnMut(Piece) + Send>,
    stop: &AtomicBool,
    free_card: &dyn Fn(),
) -> Result<(PathBuf, Vec<u8>), String> {
    let waiting = |t: &str| Piece::Waiting { text: t.into() };
    if server.as_mut().is_some_and(|s| s.check().is_err()) {
        *server = None;
    }
    if server.is_none() {
        let cfg = config::load_or_create()?;
        let set = draw::DrawSet::find(&cfg.models_dir).ok_or(format!(
            "There is no drawing model in {}. It needs a FLUX model, its text model and its VAE there.",
            cfg.models_dir.join("image").display()
        ))?;
        let m = machine::detect();
        drawer(Some(status::Drawer::Starting));
        if !engines::sd_ready(&m) {
            // it may wait here for a download already under way ("Get the drawing engine")
            on(waiting("Getting the drawing engine"));
        }
        let mut fetching: Option<status::Downloading> = None;
        let bin = engines::ensure_sd(
            &m,
            &mut |got, total| {
                fetching
                    .get_or_insert_with(|| {
                        status::Downloading::start(
                            "draw-engine",
                            "Downloading the drawing engine",
                            Some("stop_draw"),
                        )
                    })
                    .progress(got, total);
                on(waiting(&format!(
                    "Downloading the drawing engine, {} of {} MB",
                    got >> 20,
                    total >> 20
                )))
            },
            stop,
        )
        .inspect_err(|e| {
            if let Some(f) = fetching.take() {
                f.fail(e);
            }
        })?;
        drop(fetching);
        on(waiting("Starting the drawing engine"));
        let dir = engines::data_root().join("run");
        let mut s = draw::Server::start(&bin, &set, &dir)?;
        s.wait_ready(Duration::from_secs(120), stop)?;
        *server = Some(s);
    }
    if stop.load(Ordering::SeqCst) {
        return Err("Stopped.".into());
    }
    free_card();
    let client = server.as_ref().unwrap().client.clone();
    let mut follow = |j: draw::Job| match j {
        draw::Job::Waiting(stage) => {
            if let Some(w) = draw::stage_words(&stage) {
                on(waiting(w))
            }
        }
        draw::Job::Step {
            done,
            total,
            preview,
        } => {
            drawer(Some(status::Drawer::Drawing { done, total }));
            on(Piece::Step {
                done,
                total,
                preview,
            })
        }
        _ => {}
    };
    let every = Duration::from_millis(400);
    let png = match draw::picture(&client, prompt, SIZE, &mut follow, stop, every) {
        Err(e) if draw::card_too_full(&e) => {
            follow(draw::Job::Waiting("smaller".into()));
            draw::picture(&client, prompt, SMALLER, &mut follow, stop, every).map_err(|e| {
                if draw::card_too_full(&e) {
                    "The graphics card is too full to draw right now. Close a program that uses it and try again.".to_string()
                } else {
                    e
                }
            })?
        }
        r => r?,
    };
    let dir = pictures_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    let path = draw::save_picture(&dir, prompt, &draw::now_stamp(), &png)
        .map_err(|e| format!("Could not save the picture: {e}"))?;
    Ok((path, png))
}

/// Draws a picture of `prompt`; its progress comes on `on`. One at a time.
/// The picture joins the conversation's sheet, after `asked` (what the person
/// said or typed, the prompt when not given); `fresh` starts a new conversation.
#[tauri::command]
pub fn draw(
    prompt: String,
    asked: Option<String>,
    fresh: Option<bool>,
    on: tauri::ipc::Channel<Piece>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    use tauri::Manager;
    let shared = app.state::<Shared>();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut d = shared.drawing.lock().unwrap();
        if d.is_some() {
            return Err("A picture is already being drawn. Wait for it, or stop it.".into());
        }
        *d = Some(stop.clone());
    }
    if fresh == Some(true) {
        *shared.conversation.lock().unwrap() = None;
        drop(shared.realtime.lock().unwrap().take());
    }
    // the conversation it is asked in: New while it draws must not take the picture
    let drew_in = crate::sheets::conversation_id(&shared.conversation);
    shared.busy.fetch_add(1, Ordering::SeqCst);
    let a2 = app.clone();
    let (described, started) = (asked.unwrap_or(prompt.clone()), std::time::Instant::now());
    let on = Box::new(move |p: Piece| {
        // the sheet keeps its own copy; the one in Pictures is the user's to move or delete
        if let Piece::Done { path, .. } = &p {
            match std::fs::read(path) {
                Ok(png) => crate::sheets::keep_picture(
                    &horse_core::sheets::root(),
                    &a2.state::<Shared>().conversation,
                    drew_in.clone(),
                    &described,
                    &png,
                    started,
                ),
                Err(e) => eprintln!("Could not keep the sheet: {e}"),
            }
        }
        let end = matches!(p, Piece::Done { .. } | Piece::Failed { .. });
        let _ = on.send(p);
        if end {
            let s = a2.state::<Shared>();
            *s.drawing.lock().unwrap() = None;
            s.busy.fetch_sub(1, Ordering::SeqCst);
        }
    });
    let sent = shared
        .drawer
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|tx| tx.send(Msg::Draw(Request { prompt, on, stop })).is_ok());
    if !sent {
        *shared.drawing.lock().unwrap() = None;
        shared.busy.fetch_sub(1, Ordering::SeqCst);
        return Err("Drawing is not available right now.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn stop_draw(state: tauri::State<'_, Shared>) {
    if let Some(s) = state.drawing.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}

/// Opens a picture we drew, in the picture viewer. Only files in our pictures folder.
#[tauri::command]
pub fn open_picture(path: String) -> Result<(), String> {
    let p = std::fs::canonicalize(&path).map_err(|_| "That picture is gone.".to_string())?;
    let dir = std::fs::canonicalize(pictures_dir()).map_err(|e| e.to_string())?;
    if !p.starts_with(&dir) || p.extension().is_none_or(|e| e != "png") {
        return Err("That is not one of our pictures.".into());
    }
    std::process::Command::new("xdg-open")
        .arg(&p)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut c| drop(std::thread::spawn(move || c.wait()))) // reaped when it closes
        .map_err(|e| format!("Could not open the picture: {e}"))
}

/// `horse draw ...`: one picture, progress on stderr, its path on stdout.
pub fn draw_from_command_line(prompt: &str) -> i32 {
    let tx = thread(|| {});
    let (done_tx, done_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let _ = ctrlc::set_handler(move || s2.store(true, Ordering::SeqCst));
    let on = Box::new(move |p: Piece| match p {
        Piece::Waiting { text } => eprintln!("{text}..."),
        Piece::Step { done, total, .. } => eprintln!("Drawing, step {done} of {total}"),
        end => {
            let _ = done_tx.send(end);
        }
    });
    let _ = tx.send(Msg::Draw(Request {
        prompt: prompt.into(),
        on,
        stop,
    }));
    match done_rx.recv() {
        Ok(Piece::Done { path, .. }) => {
            println!("{path}");
            0
        }
        Ok(Piece::Failed { text }) => {
            eprintln!("{text}");
            1
        }
        _ => 1,
    }
}
