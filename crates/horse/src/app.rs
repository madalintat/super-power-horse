//! The app: horse in the bar, the engine and address on a background thread,
//! the panel under the bar, and the commands the panel's page calls.
use crate::{panel, start};
use horse_core::ask::{self, Asking, Piece};
use horse_core::config;
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use tauri::image::Image;
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "text")]
pub enum Status {
    /// Getting the engine ready; the text says what is happening.
    Starting(String),
    Ready,
    Failed(String),
}

#[derive(Default)]
struct Link {
    port: u16,
    key: String,
}

pub(crate) struct Shared {
    status: Mutex<Status>,
    link: Mutex<Link>,
    asking: Mutex<Option<Asking>>,
    pub(crate) busy: AtomicUsize,
    /// Tells the engine thread to quit or restart; it answers on `done` when it has quit.
    pub(crate) engine: Mutex<Option<mpsc::Sender<Msg>>>,
    done: Mutex<Option<mpsc::Receiver<()>>>,
    pub(crate) shelf: crate::shelf::Shelf,
}

pub(crate) enum Msg {
    Quit,
    /// Start the engine again with the models now on disk (after a download).
    Restart,
}

const STILL: &[u8] = include_bytes!("../../../assets/horse/tray-still.png");
const GALLOP: [&[u8]; 9] = [
    include_bytes!("../../../assets/horse/tray-1.png"),
    include_bytes!("../../../assets/horse/tray-4.png"),
    include_bytes!("../../../assets/horse/tray-5.png"),
    include_bytes!("../../../assets/horse/tray-6.png"),
    include_bytes!("../../../assets/horse/tray-7.png"),
    include_bytes!("../../../assets/horse/tray-8.png"),
    include_bytes!("../../../assets/horse/tray-9.png"),
    include_bytes!("../../../assets/horse/tray-10.png"),
    include_bytes!("../../../assets/horse/tray-11.png"),
];

pub(crate) fn set_status(app: &AppHandle, s: Status) {
    *app.state::<Shared>().status.lock().unwrap() = s;
}

#[tauri::command]
fn hide_panel() {
    panel::set_open(false);
}

#[tauri::command]
fn status(state: State<Shared>) -> Status {
    state.status.lock().unwrap().clone()
}

/// Asks the everyday model; the answer comes back piece by piece on `on`.
/// Returns the id of the model that answers.
#[tauri::command]
fn ask(
    messages: Vec<(String, String)>,
    on: Channel<Piece>,
    state: State<Shared>,
    app: AppHandle,
) -> Result<String, String> {
    if !matches!(*state.status.lock().unwrap(), Status::Ready) {
        return Err("Not ready yet.".into());
    }
    let model = state.shelf.resolve("talk")?;
    let (port, key) = {
        let l = state.link.lock().unwrap();
        (l.port, l.key.clone())
    };
    if let Some(old) = state.asking.lock().unwrap().take() {
        old.stop();
    }
    state.busy.fetch_add(1, Ordering::SeqCst);
    let asking = ask::ask(port, &key, "talk", messages, move |p| {
        let end = matches!(p, Piece::Done | Piece::Failed(_));
        let _ = on.send(p);
        if end {
            app.state::<Shared>().busy.fetch_sub(1, Ordering::SeqCst);
        }
    });
    *state.asking.lock().unwrap() = Some(asking);
    Ok(model)
}

#[tauri::command]
fn stop(state: State<Shared>) {
    if let Some(a) = state.asking.lock().unwrap().take() {
        a.stop();
    }
}

fn selftest() -> Option<String> {
    std::env::var("HORSE_SELFTEST").ok()
}

/// The end-to-end check's hook: with HORSE_SELFTEST unset the page gets nothing and this does nothing.
#[tauri::command]
fn selftest_step(step: String, app: AppHandle) -> Option<String> {
    selftest()?;
    eprintln!("selftest: {step}");
    if step == "quit" {
        quit(&app);
    }
    selftest()
}

/// Runs the engine for as long as the app runs: restarts it when asked, stops it on Quit.
fn engine_thread(app: AppHandle, msgs: mpsc::Receiver<Msg>, done: mpsc::Sender<()>) {
    std::thread::spawn(move || {
        let cfg = match config::load_or_create() {
            Ok(c) => c,
            Err(e) => return set_status(&app, Status::Failed(e)),
        };
        let a2 = app.clone();
        let mut progress = move |got: u64, total: u64| {
            set_status(
                &a2,
                Status::Starting(format!(
                    "Downloading the engine, {} of {} MB",
                    got >> 20,
                    total >> 20
                )),
            );
        };
        let a3 = app.clone();
        let mut note = move |n: &str| {
            if n.starts_with("Starting") {
                set_status(&a3, Status::Starting("Starting the engine".into()));
            }
        };
        let running = match start::start(&cfg, &mut progress, &mut note) {
            Ok(r) => r,
            Err(e) => return set_status(&app, Status::Failed(e)),
        };
        let start::Running {
            mut engine,
            gateway,
            server,
            machine,
            models,
        } = running;
        let shared = app.state::<Shared>();
        *shared.link.lock().unwrap() = Link {
            port: gateway.port,
            key: gateway.key.clone(),
        };
        shared
            .shelf
            .set(gateway.routes.clone(), &machine, models, &cfg);
        std::thread::spawn(move || gateway.serve_on(server));
        set_status(&app, Status::Ready);
        // This thread owns the engine: the engine is told to die with the thread that started it.
        loop {
            match msgs.recv_timeout(Duration::from_secs(1)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Err(e) = engine.check() {
                        return set_status(&app, Status::Failed(e));
                    }
                }
                Ok(Msg::Restart) => {
                    set_status(&app, Status::Starting("Adding the new model".into()));
                    drop(engine);
                    let cfg = config::load_or_create().unwrap_or(cfg.clone());
                    let routes = shared.shelf.routes();
                    match start::bring_up(&cfg, &machine, &routes, &mut |_, _| {}, &mut |_| {}) {
                        Ok((e, models)) => {
                            engine = e;
                            shared.shelf.set(routes.clone(), &machine, models, &cfg);
                            set_status(&app, Status::Ready);
                        }
                        Err(e) => return set_status(&app, Status::Failed(e)),
                    }
                }
                _ => {
                    drop(engine);
                    let _ = done.send(());
                    return;
                }
            }
        }
    });
}

fn runtime_file(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join(name))
}

/// `horse quit`: asks the running app to stop, the same way logging out does.
pub fn quit_running() {
    let pid = runtime_file("super-power-horse.pid")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| s.trim().parse::<i32>().ok())
        .filter(|pid| {
            std::fs::read_link(format!("/proc/{pid}/exe"))
                .is_ok_and(|exe| exe.file_name().is_some_and(|n| n == "horse"))
        });
    match pid {
        Some(pid) => {
            unsafe { libc::kill(pid, libc::SIGTERM) };
            println!("Stopping Super Power Horse.");
        }
        None => println!("Super Power Horse is not running."),
    }
}

/// The horse's state for the desktop's own bar (the Omarchy widget watches it):
/// `work`, `rest`, or `off` after Quit.
/// shortcut: a killed app leaves `rest` behind; a pid check would catch that.
fn say_state(state: &str) {
    if let Some(p) = runtime_file("super-power-horse.state") {
        let _ = std::fs::write(p, state);
    }
}

/// Gallops the tray horse while the engine starts or an answer is written.
fn tray_thread(app: AppHandle) {
    std::thread::spawn(move || {
        let (mut frame, mut was_working, mut said) = (0usize, false, None);
        loop {
            std::thread::sleep(Duration::from_millis(85));
            let st = app.state::<Shared>();
            let working = st.busy.load(Ordering::SeqCst) > 0
                || matches!(*st.status.lock().unwrap(), Status::Starting(_));
            if said != Some(working) {
                say_state(if working { "work" } else { "rest" });
                said = Some(working);
            }
            if !working && !was_working {
                continue;
            }
            let bytes = if working {
                GALLOP[frame % GALLOP.len()]
            } else {
                STILL
            };
            if selftest().is_some() {
                eprintln!(
                    "selftest: tray {}",
                    if working { "gallop" } else { "still" }
                );
            }
            frame += 1;
            was_working = working;
            let a = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let (Some(t), Ok(img)) = (a.tray_by_id("horse"), Image::from_bytes(bytes)) {
                    let _ = t.set_icon(Some(img));
                }
            });
        }
    });
}

pub(crate) fn quit(app: &AppHandle) {
    let shared = app.state::<Shared>();
    if let (Some(tx), Some(rx)) = (
        shared.engine.lock().unwrap().take(),
        shared.done.lock().unwrap().take(),
    ) {
        let _ = tx.send(Msg::Quit);
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
    say_state("off");
    if let Some(p) = runtime_file("super-power-horse.pid") {
        let _ = std::fs::remove_file(p);
    }
    app.exit(0);
}

pub fn run(open: bool) {
    let (quit_tx, quit_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second `horse` or `horse toggle` opens or closes this one's panel.
            if matches!(
                crate::cmd::parse(&args),
                Ok(crate::cmd::Cmd::App | crate::cmd::Cmd::Toggle)
            ) {
                let _ = app.run_on_main_thread(panel::toggle);
            }
        }))
        .manage(Shared {
            status: Mutex::new(Status::Starting("Getting ready".into())),
            link: Mutex::new(Link::default()),
            asking: Mutex::new(None),
            busy: AtomicUsize::new(0),
            engine: Mutex::new(Some(quit_tx)),
            done: Mutex::new(Some(done_rx)),
            shelf: Default::default(),
        })
        .invoke_handler(tauri::generate_handler![
            hide_panel,
            status,
            ask,
            stop,
            selftest_step,
            crate::shelf::models,
            crate::shelf::watch_models,
            crate::shelf::load,
            crate::shelf::unload,
            crate::shelf::use_for,
            crate::shelf::search,
            crate::shelf::plan,
            crate::shelf::download,
            crate::shelf::stop_download,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            panel::install(&app.get_webview_window("panel").expect("panel window"))?;
            if let Some(p) = runtime_file("super-power-horse.pid") {
                let _ = std::fs::write(p, std::process::id().to_string());
            }
            // logout or `horse quit` (SIGTERM, SIGHUP) quits like the menu does
            let h = handle.clone();
            let _ = ctrlc::set_handler(move || {
                let h2 = h.clone();
                let _ = h.run_on_main_thread(move || quit(&h2));
            });
            // on Omarchy the bar widget is the horse; a tray icon would be a second one
            let widget = dirs_config().join("omarchy/plugins/superpowerhorse.horse");
            if !widget.exists() {
                let open_item = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
                let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
                TrayIconBuilder::with_id("horse")
                    .icon(Image::from_bytes(STILL)?)
                    .tooltip("Super Power Horse")
                    .menu(&Menu::with_items(app, &[&open_item, &quit_item])?)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app, e| match e.id.as_ref() {
                        "open" => panel::set_open(true),
                        "quit" => quit(app),
                        _ => {}
                    })
                    .on_tray_icon_event(|_, e| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = e
                        {
                            panel::toggle();
                        }
                    })
                    .build(app)?;
            }
            engine_thread(handle.clone(), quit_rx, done_tx);
            tray_thread(handle);
            if open {
                panel::set_open(true);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Super Power Horse could not start");
}

fn dirs_config() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(Into::into)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}
