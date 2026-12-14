//! The models on this computer, as the panel sees them: what each is, what it
//! is used for, whether it is on the card right now, and getting more.
use crate::app::{Msg, Shared};
use horse_core::gateway::Routes;
use horse_core::{catalog, config, hub, live, machine, models, models::LocalModel, scanner};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

/// The names a model can be chosen for. `talk` is what Ask uses.
const ROLES: &[&str] = &["talk", "talk-careful", "quick", "see"];

#[derive(Default)]
pub struct Shelf {
    routes: Mutex<Arc<RwLock<Routes>>>,
    /// (largest graphics card memory, computer memory, models folder)
    room: Mutex<(u64, u64, std::path::PathBuf)>,
    local: Mutex<Vec<LocalModel>>,
    /// One live connection per engine start; the panel's latest channel gets the news.
    watching: Mutex<Option<(usize, live::Watching)>>,
    /// Counts engine starts.
    starts: std::sync::atomic::AtomicUsize,
    listener: Arc<Mutex<Option<Channel<Change>>>>,
    downloading: Mutex<Option<Arc<AtomicBool>>>,
}

impl Shelf {
    pub fn set(
        &self,
        routes: Arc<RwLock<Routes>>,
        m: &machine::Machine,
        local: Vec<LocalModel>,
        cfg: &config::Config,
    ) {
        *self.routes.lock().unwrap() = routes;
        let vram = m.cards.iter().map(|c| c.vram).max().unwrap_or(0);
        *self.room.lock().unwrap() = (vram, m.ram, cfg.models_dir.clone());
        *self.local.lock().unwrap() = local;
        self.starts.fetch_add(1, Ordering::SeqCst);
    }
    pub fn routes(&self) -> Arc<RwLock<Routes>> {
        self.routes.lock().unwrap().clone()
    }
    pub fn resolve(&self, role: &str) -> Result<String, String> {
        self.routes().read().unwrap().resolve(Some(role))
    }
    pub(crate) fn engine(&self) -> (u16, String) {
        let r = self.routes();
        let r = r.read().unwrap();
        (r.upstream, r.upstream_key.clone())
    }
}

#[derive(Serialize)]
pub struct Row {
    id: String,
    /// Bytes on disk, all parts and the extra file included.
    size: u64,
    /// What it is chosen for: talk, quick, see...
    roles: Vec<String>,
    state: live::State,
    /// What it takes besides text, as the engine says: image, audio.
    inputs: Vec<String>,
    /// The context it runs with: our setting, else the model's own.
    context: u32,
}

/// A model's files on disk: all its parts, and its extra file (pictures or sound).
fn size_on_disk(m: &LocalModel) -> u64 {
    let len = |p: &Path| std::fs::metadata(p).map(|x| x.len()).unwrap_or(0);
    let stem = m
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let (base, _) = scanner::part_of(&stem);
    let parts: u64 = std::fs::read_dir(m.path.parent().unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "gguf"))
        .filter(|p| {
            p.file_stem()
                .is_some_and(|s| scanner::part_of(&s.to_string_lossy()).0 == base)
        })
        .map(|p| len(&p))
        .sum();
    parts.max(len(&m.path)) + m.mmproj.as_deref().map_or(0, len)
}

#[tauri::command]
pub async fn models(state: State<'_, Shared>) -> Result<Vec<Row>, String> {
    let shelf = &state.shelf;
    let (port, key) = shelf.engine();
    let on_card = live::list(port, &key).unwrap_or_default();
    let aliases = shelf.routes().read().unwrap().aliases.clone();
    let local = shelf.local.lock().unwrap().clone();
    Ok(local
        .iter()
        .map(|m| {
            let live = on_card.iter().find(|l| l.id == m.id);
            Row {
                id: m.id.clone(),
                size: size_on_disk(m),
                roles: aliases
                    .iter()
                    .filter(|(_, id)| **id == m.id)
                    .map(|(r, _)| r.clone())
                    .collect(),
                state: live.map_or(live::State::Unloaded, |l| l.state.clone()),
                inputs: live.map_or(vec![], |l| l.inputs.clone()),
                context: m.ctx.unwrap_or(live.map_or(0, |l| l.context)),
            }
        })
        .collect())
}

#[derive(Serialize, Clone)]
pub struct Change {
    id: String,
    state: live::State,
}

/// Sends every change of every model's state until the panel asks again.
#[tauri::command]
pub fn watch_models(on: Channel<Change>, state: State<'_, Shared>) {
    let shelf = &state.shelf;
    *shelf.listener.lock().unwrap() = Some(on);
    let (port, key) = shelf.engine();
    let start = shelf.starts.load(Ordering::SeqCst);
    let mut watching = shelf.watching.lock().unwrap();
    if watching.as_ref().is_some_and(|(s, _)| *s == start) {
        return;
    }
    let listener = shelf.listener.clone();
    let w = live::watch(port, &key, move |id, state| {
        if let Some(on) = listener.lock().unwrap().as_ref() {
            let _ = on.send(Change { id, state });
        }
    });
    if let Some((_, old)) = watching.replace((start, w)) {
        old.stop();
    }
}

fn known(state: &Shared, id: &str) -> Result<(), String> {
    if state
        .shelf
        .routes()
        .read()
        .unwrap()
        .ids
        .iter()
        .any(|i| i == id)
    {
        Ok(())
    } else {
        Err(format!("There is no model called \"{id}\" here."))
    }
}

#[tauri::command]
pub async fn load(id: String, state: State<'_, Shared>) -> Result<(), String> {
    known(&state, &id)?;
    let (port, key) = state.shelf.engine();
    live::load(port, &key, &id)
}

#[tauri::command]
pub async fn unload(id: String, state: State<'_, Shared>) -> Result<(), String> {
    known(&state, &id)?;
    let (port, key) = state.shelf.engine();
    live::unload(port, &key, &id)
}

/// Makes `role` (talk, quick...) mean this model, now and after a restart.
#[tauri::command]
pub fn use_for(role: String, id: String, state: State<'_, Shared>) -> Result<(), String> {
    if !ROLES.contains(&role.as_str()) {
        return Err(format!(
            "\"{role}\" is not something a model can be chosen for."
        ));
    }
    known(&state, &id)?;
    config::choose(&role, &id)?;
    state
        .shelf
        .routes()
        .write()
        .unwrap()
        .aliases
        .insert(role, id);
    Ok(())
}

#[tauri::command]
pub async fn search(query: Option<String>) -> Result<Vec<hub::Found>, String> {
    hub::search(query.as_deref())
}

#[tauri::command]
pub async fn plan(repo: String, state: State<'_, Shared>) -> Result<hub::Pick, String> {
    let (vram, ram, _) = state.shelf.room.lock().unwrap().clone();
    hub::plan(&repo, vram, ram)
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind")]
pub enum Fetch {
    Progress {
        done: u64,
        total: u64,
    },
    /// On disk and checked; the engine is restarting to add it.
    Done,
    Failed {
        text: String,
    },
}

/// Downloads the version of `repo` that suits this computer into the models
/// folder, then restarts the engine with it. One download at a time.
#[tauri::command]
pub fn download(repo: String, on: Channel<Fetch>, app: AppHandle) -> Result<(), String> {
    fetch_then_restart(app, on, move |vram, ram, dir, progress, stop| {
        hub::plan(&repo, vram, ram).and_then(|p| hub::download(&p, dir, progress, stop).map(|_| ()))
    })
}

/// Runs a download on its own thread with progress on `on`, then restarts the
/// engine so the new models are used. One download at a time; Stop stops it.
fn fetch_then_restart(
    app: AppHandle,
    on: Channel<Fetch>,
    job: impl FnOnce(u64, u64, &Path, &mut dyn FnMut(u64, u64), &AtomicBool) -> Result<(), String>
        + Send
        + 'static,
) -> Result<(), String> {
    let state = app.state::<Shared>();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut d = state.shelf.downloading.lock().unwrap();
        if d.is_some() {
            return Err("Another model is downloading. Wait for it, or stop it.".into());
        }
        *d = Some(stop.clone());
    }
    let (vram, ram, dir) = state.shelf.room.lock().unwrap().clone();
    let app2 = app.clone();
    std::thread::spawn(move || {
        let shared = app2.state::<Shared>();
        shared.busy.fetch_add(1, Ordering::SeqCst);
        let result = job(
            vram,
            ram,
            &dir,
            &mut |done, total| {
                let _ = on.send(Fetch::Progress { done, total });
            },
            &stop,
        );
        shared.busy.fetch_sub(1, Ordering::SeqCst);
        *shared.shelf.downloading.lock().unwrap() = None;
        match result {
            Ok(_) => {
                let _ = on.send(Fetch::Done);
                if let Some(tx) = shared.engine.lock().unwrap().as_ref() {
                    let _ = tx.send(Msg::Restart);
                }
            }
            Err(text) => {
                let _ = on.send(Fetch::Failed { text });
            }
        }
    });
    Ok(())
}

/// Folders other apps keep models in, under the home folder.
const ELSEWHERE: &[&str] = &[
    "models",
    ".cache/llama.cpp",
    ".lmstudio/models",
    ".cache/lm-studio/models",
    ".cache/huggingface/hub",
    "Downloads",
];

#[derive(Serialize)]
pub struct Folder {
    path: String,
    /// The path as people write it: `~/Downloads`.
    label: String,
    models: Vec<String>,
}

#[derive(Serialize)]
pub struct FirstRun {
    /// What this computer can do, in plain words.
    can: String,
    /// Folders with talk models in them, to use with no download.
    found: Vec<Folder>,
    starter: catalog::Pack,
    talk: catalog::Pack,
}

fn talk_models(preset: Option<&Path>, dir: &Path) -> Vec<String> {
    models::import(preset, dir, &|p| p.exists())
        .0
        .iter()
        .filter(|m| !models::is_transcriber(m))
        .map(|m| m.id.clone())
        .collect()
}

fn found_elsewhere(models_dir: &Path) -> Vec<Folder> {
    let home = dirs::home_dir().unwrap_or_default();
    ELSEWHERE
        .iter()
        .map(|d| (home.join(d), format!("~/{d}")))
        .filter(|(d, _)| d != models_dir && d.is_dir())
        .filter_map(|(d, label)| {
            let models = talk_models(None, &d);
            (!models.is_empty()).then(|| Folder {
                path: d.to_string_lossy().into(),
                label,
                models,
            })
        })
        .collect()
}

/// What the first-run sheet shows, or nothing when there is a model to talk to.
#[tauri::command]
pub async fn first_run() -> Result<Option<FirstRun>, String> {
    let cfg = config::load_or_create()?;
    if !talk_models(cfg.preset.as_deref(), &cfg.models_dir).is_empty() {
        return Ok(None);
    }
    let m = machine::detect();
    Ok(Some(FirstRun {
        can: catalog::can_do(&m),
        found: found_elsewhere(&cfg.models_dir),
        starter: catalog::pack(&catalog::starter(m.class), &cfg.models_dir),
        talk: catalog::pack(&catalog::just_talk(m.class), &cfg.models_dir),
    }))
}

/// Uses the models in a folder the first-run sheet found: it becomes the
/// models folder, and the engine starts with them.
#[tauri::command]
pub fn use_folder(path: String, state: State<'_, Shared>) -> Result<(), String> {
    let dir = Path::new(&path);
    let models_dir = state.shelf.room.lock().unwrap().2.clone();
    if !found_elsewhere(&models_dir)
        .iter()
        .any(|f| Path::new(&f.path) == dir)
    {
        return Err(format!("There are no models to use in {path}."));
    }
    config::use_models_dir(dir)?;
    state.shelf.room.lock().unwrap().2 = dir.to_path_buf();
    if let Some(tx) = state.engine.lock().unwrap().as_ref() {
        let _ = tx.send(Msg::Restart);
    }
    Ok(())
}

/// Downloads the starter pack (`starter`) or just the quick model (`talk`)
/// for this computer, then restarts the engine with them.
#[tauri::command]
pub fn get_pack(which: String, on: Channel<Fetch>, app: AppHandle) -> Result<(), String> {
    let class = machine::detect().class;
    let entries = match which.as_str() {
        "starter" => catalog::starter(class),
        "talk" => catalog::just_talk(class),
        _ => return Err(format!("There is no pack called \"{which}\".")),
    };
    fetch_then_restart(app, on, move |_, _, dir, progress, stop| {
        catalog::download(&entries, dir, progress, stop)
    })
}

#[tauri::command]
pub fn stop_download(state: State<'_, Shared>) {
    if let Some(s) = state.shelf.downloading.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}
