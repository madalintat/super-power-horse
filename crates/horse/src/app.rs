//! The app: horse in the bar, the engine and address on a background thread,
//! the panel under the bar, and the commands the panel's page calls.
use crate::{panel, start};
use horse_core::ask::{self, Asking, Piece};
use horse_core::{config, engines};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State};

pub use horse_core::status::Engine as Status;

#[derive(Default)]
struct Link {
    port: u16,
    key: String,
}

impl Shared {
    /// The local address's port and key, for calls the app makes to it.
    pub(crate) fn link(&self) -> (u16, String) {
        let l = self.link.lock().unwrap();
        (l.port, l.key.clone())
    }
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
    /// The drawing thread, and the stop flag of the picture being drawn.
    pub(crate) drawer: Mutex<Option<mpsc::Sender<crate::pictures::Msg>>>,
    /// The stop flag of the recording being written down.
    pub(crate) listening: Mutex<Option<Arc<AtomicBool>>>,
    /// Ends the microphone recording: true writes it down, false throws it away.
    pub(crate) recorder: Mutex<Option<mpsc::Sender<bool>>>,
    /// The stop flag of the words being said out loud.
    pub(crate) speaking: Mutex<Option<Arc<AtomicBool>>>,
    /// The echo canceller, loaded while a spoken conversation lasts.
    pub(crate) echo: Mutex<horse_core::echo::Conversation>,
    /// The last spoken question as sound, for the model that hears and answers aloud.
    pub(crate) heard: Mutex<Option<Vec<i16>>>,
    /// That model's side of the spoken conversation.
    pub(crate) realtime: Mutex<Option<horse_core::realtime::Realtime>>,
    pub(crate) drawing: Mutex<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>,
    /// The sheet of the conversation going on in the panel.
    pub(crate) conversation: Mutex<Option<horse_core::sheets::Sheet>>,
    /// The model writing an answer now, and when that answer started (which answer it is).
    pub(crate) answering: Mutex<Option<(Instant, String)>>,
}

pub(crate) enum Msg {
    Quit,
    /// Start the engine again with the models now on disk, saying why (after a download: [`ADDING`]).
    Restart(String),
}

pub(crate) const ADDING: &str = "Adding the new model";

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
    // a stopped engine took its models with it
    if matches!(s, Status::Failed(_)) {
        horse_core::status::board().engine_gone();
    }
    *app.state::<Shared>().status.lock().unwrap() = s;
    horse_core::status::board().poke();
}

pub(crate) fn engine_status(app: &AppHandle) -> Status {
    app.state::<Shared>().status.lock().unwrap().clone()
}

#[tauri::command]
fn hide_panel() {
    panel::set_open(false);
}

#[tauri::command]
fn status(state: State<Shared>) -> Status {
    state.status.lock().unwrap().clone()
}

/// A spoken conversation uses Talk's own model when one is chosen and still here.
fn talk_role(r: &horse_core::gateway::Routes, speak: Option<bool>) -> &'static str {
    let own = r
        .aliases
        .get("talk-spoken")
        .is_some_and(|id| r.ids.contains(id));
    if speak == Some(true) && own {
        "talk-spoken"
    } else {
        "talk"
    }
}

/// Which model answers, and the picture it sees: the one that reads pictures, with the
/// conversation's newest picture, when the question is about it. With no such model, or no
/// picture any more, Ask's model answers from the words alone.
fn answer_role(
    r: &horse_core::gateway::Routes,
    speak: Option<bool>,
    picture: bool,
    png: impl FnOnce() -> Result<Vec<u8>, String>,
) -> (&'static str, Option<Vec<u8>>) {
    let sees = picture && r.aliases.get("see").is_some_and(|id| r.ids.contains(id));
    match sees.then(png).and_then(Result::ok) {
        Some(png) => ("see", Some(png)),
        None => (talk_role(r, speak), None),
    }
}

/// The model chosen to hear and answer aloud, while it is here.
pub(crate) fn voice_to_voice(r: &horse_core::gateway::Routes) -> Option<String> {
    r.aliases
        .get("voice-to-voice")
        .filter(|id| r.ids.contains(id))
        .cloned()
}

/// Asks the everyday model; the answer comes back piece by piece on `on`,
/// and is also said out loud as it comes when `speak` is set, with what the voice does on `voice`.
/// With `picture` the question is about the conversation's newest picture: it goes
/// with the picture to the model that reads pictures.
/// Returns the id of the model that answers.
#[tauri::command]
fn ask(
    messages: Vec<(String, String)>,
    on: Channel<Piece>,
    speak: Option<bool>,
    picture: Option<bool>,
    voice: Channel<crate::speaking::Said>,
    state: State<Shared>,
    app: AppHandle,
) -> Result<String, String> {
    if !matches!(*state.status.lock().unwrap(), Status::Ready) {
        return Err("Not ready yet.".into());
    }
    let picture = picture == Some(true);
    let (role, png) = answer_role(
        &state.shelf.routes().read().unwrap(),
        speak,
        picture,
        || crate::sheets::last_picture(&horse_core::sheets::root(), &state.conversation),
    );
    let picture = png.is_some();
    // a spoken question goes as sound to the model that hears and answers aloud, when one
    // is chosen (one about the picture goes to the model that reads pictures)
    let heard = (speak == Some(true))
        .then(|| state.heard.lock().unwrap().take())
        .flatten()
        .filter(|_| !picture);
    let v2v = heard.and_then(|h| Some((h, voice_to_voice(&state.shelf.routes().read().unwrap())?)));
    let model = match &v2v {
        Some((_, id)) => id.clone(),
        None => state.shelf.resolve(role)?,
    };
    let (port, key) = {
        let l = state.link.lock().unwrap();
        (l.port, l.key.clone())
    };
    if let Some(old) = state.asking.lock().unwrap().take() {
        old.stop(); // its answer ends, and is kept, before a new conversation starts
    }
    // the page sends one question alone only to start a conversation (New, or the first)
    if messages.len() == 1 {
        *state.conversation.lock().unwrap() = None;
        drop(state.realtime.lock().unwrap().take());
    }
    state.busy.fetch_add(1, Ordering::SeqCst);
    let (asked, answered_by, started) = (messages.clone(), model.clone(), Instant::now());
    *state.answering.lock().unwrap() = Some((started, model.clone()));
    horse_core::status::board().poke();
    let mut words = String::new();
    let (mut speaker, own_voice) = match (&v2v, speak == Some(true)) {
        (None, true) => (
            Some(crate::speaking::Speaker::start(app.clone(), voice)),
            None,
        ),
        (Some(_), _) => (None, Some(voice)),
        _ => (None, None),
    };
    let app2 = app.clone();
    let answered = move |p| {
        if let Piece::Words(w) = &p {
            words.push_str(w);
            if let Some(s) = speaker.as_mut() {
                s.words(w);
            }
        }
        let end = matches!(p, Piece::Done | Piece::Failed(_));
        if end {
            if let Some(s) = speaker.as_mut() {
                s.end();
            }
        }
        let _ = on.send(p);
        if end {
            let s = app.state::<Shared>();
            {
                let mut a = s.answering.lock().unwrap();
                if a.as_ref().is_some_and(|(t, _)| *t == started) {
                    *a = None;
                }
            }
            s.busy.fetch_sub(1, Ordering::SeqCst);
            if !words.is_empty() {
                crate::sheets::keep_answer(
                    &horse_core::sheets::root(),
                    &s.conversation,
                    &asked,
                    &words,
                    &answered_by,
                    started,
                );
            }
        }
    };
    let asking = match (v2v, own_voice) {
        (Some((sound, id)), Some(voice)) => {
            crate::speaking::realtime(app2, voice, sound, id, answered)
        }
        _ => {
            let system = (speak == Some(true)).then_some(ask::SPOKEN);
            let body = ask::body(role, messages, system, png.as_deref());
            ask::send(port, &key, body, answered)
        }
    };
    *state.asking.lock().unwrap() = Some(asking);
    Ok(model)
}

/// Stops the answer, and its voice with it.
#[tauri::command]
fn stop(state: State<Shared>) {
    stop_answer(&state);
}

pub(crate) fn stop_answer(state: &Shared) {
    if let Some(s) = state.speaking.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
    if let Some(a) = state.asking.lock().unwrap().take() {
        a.stop();
    }
}

pub(crate) fn selftest() -> Option<String> {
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

/// Keeps an engine up until Quit: starts it, watches it, starts it again on
/// Restart. A failure is shown and waits for the next Restart or Quit, so the
/// app never stops listening. `up(first)` starts one; `check` says if it still runs.
fn run_engine<E>(
    msgs: &mpsc::Receiver<Msg>,
    mut up: impl FnMut(bool) -> Result<E, String>,
    mut check: impl FnMut(&mut E) -> Result<(), String>,
    mut status: impl FnMut(Status),
) {
    let mut start = |first: bool, status: &mut dyn FnMut(Status)| match up(first) {
        Ok(e) => {
            status(Status::Ready);
            Some(e)
        }
        Err(e) => {
            status(Status::Failed(e));
            None
        }
    };
    let mut engine = start(true, &mut status);
    loop {
        match msgs.recv_timeout(Duration::from_secs(1)) {
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(Err(e)) = engine.as_mut().map(&mut check) {
                    engine = None;
                    status(Status::Failed(e));
                }
            }
            Ok(Msg::Restart(why)) => {
                status(Status::Starting(why));
                drop(engine.take()); // the old engine stops before the new one starts
                engine = start(false, &mut status);
            }
            Ok(Msg::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Runs the engine for as long as the app runs, and stops it on Quit.
fn engine_thread(app: AppHandle, msgs: mpsc::Receiver<Msg>, done: mpsc::Sender<()>) {
    std::thread::spawn(move || {
        let cfg = match config::load_or_create() {
            Ok(c) => c,
            Err(e) => return set_status(&app, Status::Failed(e)),
        };
        let machine = horse_core::machine::detect();
        let (gateway, server) = match start::open(&cfg) {
            Ok(g) => g,
            Err(e) => return set_status(&app, Status::Failed(e)),
        };
        let shared = app.state::<Shared>();
        *shared.link.lock().unwrap() = Link {
            port: gateway.port,
            key: gateway.key.clone(),
        };
        let routes = gateway.routes.clone();
        shared.shelf.set(routes.clone(), &machine, vec![], &cfg);
        std::thread::spawn(move || gateway.serve_on(server));
        let a2 = app.clone();
        let mut fetching: Option<horse_core::status::Downloading> = None;
        let mut progress = move |got: u64, total: u64| {
            fetching
                .get_or_insert_with(|| {
                    horse_core::status::Downloading::start("engine", "Downloading the engine", None)
                })
                .progress(got, total);
            if got >= total {
                fetching = None;
            }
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
        // This thread owns the engine: the engine is told to die with the thread that started it.
        run_engine(
            &msgs,
            |first| {
                // a choice made since the last start counts
                let cfg = if first {
                    cfg.clone()
                } else {
                    config::load_or_create().unwrap_or(cfg.clone())
                };
                let (engine, models) = start::bring_up(
                    &cfg,
                    &machine,
                    &routes,
                    &engines::data_root().join("run"),
                    &mut progress,
                    &mut note,
                )?;
                shared.shelf.set(routes.clone(), &machine, models, &cfg);
                let pid = engine.pid();
                horse_core::status::board().report(|f| {
                    f.engine_pid = Some(pid);
                    f.models.clear(); // a new engine: nothing is loaded in it yet
                });
                Ok(engine)
            },
            |e| e.check(),
            |s| set_status(&app, s),
        );
        let _ = done.send(());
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
        let mut doing = (0, false, false);
        loop {
            std::thread::sleep(Duration::from_millis(85));
            let st = app.state::<Shared>();
            // the microphone and the voice change in the talk flow: the board looks again
            let now = (
                st.busy.load(Ordering::SeqCst),
                st.recorder.lock().unwrap().is_some(),
                st.speaking.lock().unwrap().is_some(),
            );
            if now != doing {
                doing = now;
                horse_core::status::board().poke();
            }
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
    // a recording or its writing down ends first, so no recording is left on disk
    drop(shared.recorder.lock().unwrap().take());
    if let Some(s) = shared.listening.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
    // anything being said stops too, so no player is left talking after Quit
    if let Some(s) = shared.speaking.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while shared.listening.lock().unwrap().is_some() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    shared.echo.lock().unwrap().settle(false, false);
    if let (Some(tx), Some(rx)) = (
        shared.engine.lock().unwrap().take(),
        shared.done.lock().unwrap().take(),
    ) {
        let _ = tx.send(Msg::Quit);
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
    if let Some(tx) = shared.drawer.lock().unwrap().take() {
        let _ = tx.send(crate::pictures::Msg::Quit);
    }
    say_state("off");
    if let Some(p) = runtime_file("super-power-horse.pid") {
        let _ = std::fs::remove_file(p);
    }
    app.exit(0);
}

pub fn run(open: bool) {
    run_with(open, false)
}

/// `horse open`: the app with its full window open.
pub fn open() {
    run_with(false, true)
}

fn run_with(open: bool, sheets: bool) {
    let (quit_tx, quit_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second `horse` or `horse toggle` opens or closes this one's panel.
            match crate::cmd::parse(&args) {
                Ok(crate::cmd::Cmd::App | crate::cmd::Cmd::Toggle) => {
                    let _ = app.run_on_main_thread(panel::toggle);
                }
                Ok(crate::cmd::Cmd::Open) => {
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || crate::sheets::show(&a));
                }
                _ => {}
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
            drawer: Mutex::new(None),
            drawing: Mutex::new(None),
            listening: Mutex::new(None),
            recorder: Mutex::new(None),
            speaking: Mutex::new(None),
            echo: Mutex::new(Default::default()),
            heard: Mutex::new(None),
            realtime: Mutex::new(None),
            conversation: Mutex::new(None),
            answering: Mutex::new(None),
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
            crate::shelf::roles,
            crate::shelf::use_voice,
            crate::shelf::list_model,
            crate::shelf::hidden_models,
            crate::shelf::copy_voice,
            crate::speaking::hear_voice,
            crate::shelf::search,
            crate::shelf::plan,
            crate::shelf::download,
            crate::shelf::stop_download,
            crate::shelf::get_model,
            crate::shelf::get_draw_engine,
            crate::now::watch_now,
            crate::shelf::first_run,
            crate::shelf::use_folder,
            crate::shelf::get_pack,
            crate::pictures::draw,
            crate::pictures::stop_draw,
            crate::pictures::open_picture,
            crate::panel::panel_place,
            crate::listening::listen_file,
            crate::listening::stop_listen,
            crate::listening::record,
            crate::listening::finish_record,
            crate::speaking::say,
            crate::speaking::stop_speaking,
            crate::sheets::list_sheets,
            crate::sheets::sheet_file,
            crate::sheets::delete_sheet,
            crate::sheets::this_computer,
            crate::sheets::open_sheets,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            panel::install(&app.get_webview_window("panel").expect("panel window"))?;
            // one picture at a time, with the card cleared of talk models first
            let h = handle.clone();
            *app.state::<Shared>().drawer.lock().unwrap() =
                Some(crate::pictures::thread(move || {
                    let (port, key) = h.state::<Shared>().shelf.engine();
                    for m in horse_core::live::list(port, &key).unwrap_or_default() {
                        if m.state != horse_core::live::State::Unloaded {
                            let _ = horse_core::live::unload(port, &key, &m.id);
                        }
                    }
                }));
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
            let handle2 = handle.clone();
            engine_thread(handle.clone(), quit_rx, done_tx);
            crate::now::start(handle.clone());
            tray_thread(handle);
            if open {
                panel::set_open(true);
            }
            if sheets {
                crate::sheets::show(&handle2);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake engine: `up` fails while `fail_up` says so; `check` fails once when told.
    fn drive(script: Vec<Msg>, ups: Vec<Result<(), String>>) -> Vec<String> {
        let (tx, rx) = mpsc::channel();
        for m in script {
            tx.send(m).unwrap();
        }
        let mut ups = ups.into_iter();
        let mut seen = vec![];
        run_engine(
            &rx,
            |_| ups.next().unwrap_or(Ok(())),
            |_: &mut ()| Ok(()),
            |s| {
                seen.push(match s {
                    Status::Starting(t) => format!("starting {t}"),
                    Status::Ready => "ready".into(),
                    Status::Failed(t) => format!("failed {t}"),
                })
            },
        );
        seen
    }

    #[test]
    fn spoken_talk_uses_its_own_model_only_while_that_model_is_here() {
        let mut r = horse_core::gateway::Routes::default();
        r.aliases.insert("talk".into(), "small".into());
        r.ids = vec!["small".into()];
        assert_eq!(talk_role(&r, Some(true)), "talk");
        r.aliases.insert("talk-spoken".into(), "gone".into());
        assert_eq!(talk_role(&r, Some(true)), "talk", "its model was deleted");
        r.ids.push("gone".into());
        assert_eq!(talk_role(&r, Some(true)), "talk-spoken");
        assert_eq!(
            talk_role(&r, None),
            "talk",
            "typed questions use Ask's model"
        );
    }

    #[test]
    fn a_question_about_the_picture_goes_to_the_model_that_reads_pictures() {
        let mut r = horse_core::gateway::Routes::default();
        r.aliases.insert("talk".into(), "lfm3-1.7b".into());
        r.ids = vec!["lfm3-1.7b".into()];
        let png = || Ok(vec![1, 2, 3]);
        assert_eq!(answer_role(&r, Some(true), false, png), ("talk", None));
        assert_eq!(
            answer_role(&r, Some(true), true, png),
            ("talk", None),
            "with no model that reads pictures, it still answers, from the words"
        );
        r.aliases.insert("see".into(), "gemma-gone".into());
        assert_eq!(
            answer_role(&r, None, true, png),
            ("talk", None),
            "its model was deleted"
        );
        r.ids.push("gemma-gone".into());
        assert_eq!(
            answer_role(&r, Some(true), true, png),
            ("see", Some(vec![1, 2, 3]))
        );
        assert_eq!(answer_role(&r, None, false, png), ("talk", None));
        assert_eq!(
            answer_role(&r, None, true, || Err("That picture is gone".into())),
            ("talk", None),
            "a picture that is gone still gets the question answered"
        );
    }

    #[test]
    fn a_restart_says_why_it_starts_again() {
        let seen = drive(
            vec![Msg::Restart("Taking huge off the list".into()), Msg::Quit],
            vec![Ok(()), Ok(())],
        );
        assert_eq!(
            seen,
            ["ready", "starting Taking huge off the list", "ready"]
        );
    }

    #[test]
    fn a_failed_restart_can_be_tried_again() {
        let seen = drive(
            vec![
                Msg::Restart(ADDING.into()),
                Msg::Restart(ADDING.into()),
                Msg::Quit,
            ],
            vec![Ok(()), Err("no".into()), Ok(())],
        );
        assert_eq!(
            seen,
            [
                "ready",
                "starting Adding the new model",
                "failed no",
                "starting Adding the new model",
                "ready"
            ]
        );
    }

    #[test]
    fn a_failed_first_start_still_listens_for_a_restart_and_quit() {
        let seen = drive(
            vec![Msg::Restart(ADDING.into()), Msg::Quit],
            vec![Err("No models found".into()), Ok(())],
        );
        assert_eq!(
            seen,
            [
                "failed No models found",
                "starting Adding the new model",
                "ready"
            ]
        );
    }
}
