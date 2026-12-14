//! The models on this computer, as the panel sees them: what each is, what it
//! is used for, whether it is on the card right now, and getting more.
use crate::app::{Msg, Shared};
use horse_core::gateway::Routes;
use horse_core::{config, hub, live, machine, models::LocalModel, scanner};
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
        let result = hub::plan(&repo, vram, ram).and_then(|p| {
            hub::download(
                &p,
                &dir,
                &mut |done, total| {
                    let _ = on.send(Fetch::Progress { done, total });
                },
                &stop,
            )
        });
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

#[tauri::command]
pub fn stop_download(state: State<'_, Shared>) {
    if let Some(s) = state.shelf.downloading.lock().unwrap().as_ref() {
        s.store(true, Ordering::SeqCst);
    }
}
