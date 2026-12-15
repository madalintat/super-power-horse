//! What the machine is doing, live, for the panel, the full app and the bar:
//! one thread turns the board's facts into one picture and pushes it out when
//! it changes. It follows the engine's own stream of model states, so nothing
//! is polled at rest; while a window is open, or something is changing, it
//! looks again once a second (the engine's list, the memory, the clock of a
//! download).
use crate::app::Shared;
use horse_core::status::{self, Now};
use horse_core::{engines, live, machine};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

/// The pages listening, by window, and the last picture sent.
static WATCHERS: Mutex<Vec<(String, Channel<Now>)>> = Mutex::new(Vec::new());
static LAST: Mutex<Option<Now>> = Mutex::new(None);

/// Sends the picture now and on every change. A window asking again replaces its old channel.
#[tauri::command]
pub fn watch_now(on: Channel<Now>, window: tauri::Window) {
    if let Some(now) = LAST.lock().unwrap().clone() {
        let _ = on.send(now);
    }
    let mut w = WATCHERS.lock().unwrap();
    w.retain(|(label, _)| label != window.label());
    w.push((window.label().to_string(), on));
    drop(w);
    // a window opening: look at what is missing again, and at the memory
    status::board().poke();
}

fn runtime_file(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join(name))
}

/// What is missing for each job, for this computer.
fn missing(app: &AppHandle, m: &machine::Machine) -> Vec<status::Missing> {
    status::missing(&app.state::<Shared>().shelf.have(m), m.class)
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let board = status::board();
        let machine = machine::detect();
        let log = engines::data_root().join("run/engine.log");
        let (mut seen, mut start_no, mut watching) = (0u64, usize::MAX, None::<live::Watching>);
        let mut missing_for: Option<(usize, Vec<String>, bool)> = None;
        let mut missing_now = vec![];
        let (mut memory, mut memory_at) = (None, Instant::now() - Duration::from_secs(60));
        let mut last_list = Instant::now() - Duration::from_secs(60);
        let mut last_sent = Instant::now() - Duration::from_secs(60);
        let mut busy = false;
        // models whose own process was not found: not looked for again while they stay loaded
        let mut missed = std::collections::HashSet::new();
        loop {
            let open = crate::panel::OPEN.load(Ordering::SeqCst)
                || app.get_webview_window("sheets").is_some();
            let tick = (open || busy).then_some(Duration::from_secs(1));
            let facts = board.wait(seen, tick);
            seen = facts.gen;
            // at most four pictures a second, however fast the facts change
            if let Some(wait) = Duration::from_millis(250).checked_sub(last_sent.elapsed()) {
                std::thread::sleep(wait);
            }
            let facts = board.facts();
            seen = seen.max(facts.gen);
            let shared = app.state::<Shared>();
            let engine = crate::app::engine_status(&app);
            let (port, key) = shared.shelf.engine();
            let ready = matches!(engine, status::Engine::Ready) && port != 0;

            // a new engine: follow its stream of model states, and read its list once
            let starts = shared.shelf.starts();
            if ready && starts != start_no {
                start_no = starts;
                if let Some(w) = watching.take() {
                    w.stop();
                }
                let log = log.clone();
                // where the log was when each model began to load: its error comes after that
                let mut began = std::collections::HashMap::<String, usize>::new();
                watching = Some(live::watch_lines(port, &key, move |line| {
                    if let Some((id, state, mem)) = status::parse_event(line) {
                        let at = std::fs::metadata(&log).map_or(0, |m| m.len() as usize);
                        let from = match state {
                            status::ModelState::Loading(_) => {
                                *began.entry(id.clone()).or_insert(at)
                            }
                            _ => began.remove(&id).unwrap_or(at),
                        };
                        let state = match state {
                            status::ModelState::Failed(why) => status::ModelState::Failed(
                                match std::fs::read_to_string(&log)
                                    .ok()
                                    .and_then(|l| status::last_error_after(&l, from))
                                {
                                    Some(said) => format!("{why} The engine said: {said}"),
                                    None => why,
                                },
                            ),
                            s => s,
                        };
                        status::board().model(&id, state, mem);
                    }
                }));
                last_list = Instant::now() - Duration::from_secs(60);
            }
            // the list, while someone looks or something changes, at most once a second
            if ready && (open || busy) && last_list.elapsed() >= Duration::from_secs(1) {
                last_list = Instant::now();
                if let Ok(text) = live::list_text(port, &key) {
                    for (id, st) in status::parse_models(&text).unwrap_or_default() {
                        let known = facts.models.get(&id).and_then(|m| m.state.clone());
                        // the stream has the reason for a failure; the list only its exit code
                        let keep = matches!(known, Some(status::ModelState::Failed(_)))
                            && matches!(st, status::ModelState::Failed(_));
                        if known.as_ref() != Some(&st)
                            && !keep
                            && !(known.is_none() && st == status::ModelState::Unloaded)
                        {
                            board.model(&id, st, None);
                        }
                    }
                }
            }
            // memory of a model whose load we did not see: its own process says it
            missed.retain(|id: &String| {
                facts
                    .models
                    .get(id)
                    .is_some_and(|m| m.state == Some(status::ModelState::Loaded))
            });
            if let Some(router) = facts.engine_pid {
                for (id, m) in &facts.models {
                    if m.memory.is_none() && m.state == Some(status::ModelState::Loaded) {
                        if let Some(ram) =
                            status::remembered(&mut missed, id, || status::process_ram(router, id))
                        {
                            board.report(|f| {
                                if let Some(m) = f.models.get_mut(id) {
                                    m.memory = Some(status::Memory { gpu: 0, ram });
                                }
                            });
                        }
                    }
                }
            }
            let facts = board.facts();
            seen = seen.max(facts.gen);

            // what is missing: again when the engine restarts, a download ends, or a window opens
            let keys: Vec<String> = facts.downloads.keys().cloned().collect();
            let wanted = (starts, keys, open);
            if ready && missing_for.as_ref() != Some(&wanted) {
                missing_now = missing(&app, &machine);
                missing_for = Some(wanted);
            }
            if open && memory_at.elapsed() >= Duration::from_secs(3) {
                memory = Some(status::machine_memory());
                memory_at = Instant::now();
            }

            let roles: BTreeMap<String, String> = shared
                .shelf
                .routes()
                .read()
                .unwrap()
                .aliases
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let answering = shared
                .answering
                .lock()
                .unwrap()
                .as_ref()
                .map(|(_, m)| m.clone());
            let seen = status::Seen {
                engine: &engine,
                facts: &facts,
                mic: shared.recorder.lock().unwrap().is_some(),
                speaking: shared.speaking.lock().unwrap().is_some(),
                roles: &roles,
                now: Instant::now(),
                answering: answering.as_deref(),
            };
            let (line, running) = status::picture(&seen);
            let using = status::using(&seen);
            // ticking on while anything is under way, or something shown will end by the clock
            busy = line.level == "work"
                || running.iter().any(|t| {
                    matches!(
                        t.state,
                        "Failed"
                            | "Stopped"
                            | "Stalled"
                            | "Downloading"
                            | "Loading"
                            | "Waking"
                            | "Unloading"
                    )
                });
            let now = Now {
                engine,
                line,
                running,
                missing: if ready { missing_now.clone() } else { vec![] },
                memory,
                using,
            };
            let mut last = LAST.lock().unwrap();
            if last.as_ref() == Some(&now) {
                continue;
            }
            if last.as_ref().is_none_or(|l| l.line.text != now.line.text) {
                say_line(&app, &now.line.text);
            }
            *last = Some(now.clone());
            drop(last);
            last_sent = Instant::now();
            WATCHERS
                .lock()
                .unwrap()
                .retain(|(_, on)| on.send(now.clone()).is_ok());
        }
    });
}

/// The one line for the bar: the Omarchy widget's tooltip reads it from a file, the tray shows it.
fn say_line(app: &AppHandle, text: &str) {
    if crate::app::selftest().is_some() {
        eprintln!("selftest: line {text}");
    }
    if let Some(p) = runtime_file("super-power-horse.line") {
        status::write_whole(&p, text);
    }
    let (a, t) = (app.clone(), format!("Super Power Horse: {text}"));
    let _ = app.run_on_main_thread(move || {
        if let Some(tray) = a.tray_by_id("horse") {
            let _ = tray.set_tooltip(Some(t));
        }
    });
}
