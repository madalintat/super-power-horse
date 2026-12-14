//! Sheets in the app: kept when something finishes in the panel, and the
//! full-app window that shows them with the facts of this computer.
use base64::Engine as _;
use horse_core::sheets::{self, Kind, Sheet};
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// Saves a new sheet. Keeping it never gets in the way of the answer itself.
pub(crate) fn keep(sheet: &Sheet, files: &[(&str, &[u8])]) -> Option<String> {
    match sheets::save(&sheets::root(), sheet, files) {
        Ok(id) => {
            if crate::app::selftest().is_some() {
                eprintln!("selftest: sheet {id}");
            }
            Some(id)
        }
        Err(e) => {
            eprintln!("Could not keep the sheet: {e}");
            None
        }
    }
}

/// A finished sheet of `kind`, timed from `started`.
pub(crate) fn finished(kind: Kind, prompt: &str, started: Instant) -> Sheet {
    Sheet {
        took_ms: started.elapsed().as_millis() as u64,
        ..Sheet::new(kind, prompt)
    }
}

/// An answer in the conversation: the first one starts its sheet, the next
/// ones add to it. `asked` is what was sent, ending with the question.
pub(crate) fn keep_answer(
    conversation: &Mutex<Option<Sheet>>,
    asked: &[(String, String)],
    answer: &str,
    model: &str,
    started: Instant,
) {
    let Some(question) = asked.last() else { return };
    let mut c = conversation.lock().unwrap();
    let answered = ("assistant".to_string(), answer.to_string());
    let took_ms = started.elapsed().as_millis() as u64;
    match c.as_mut() {
        Some(s) => {
            s.turns.extend([question.clone(), answered]);
            (s.model, s.took_ms) = (Some(model.into()), took_ms);
            if let Err(e) = sheets::update(&sheets::root(), &s.id.clone(), s) {
                eprintln!("Could not keep the sheet: {e}");
            }
        }
        None => {
            let mut s = finished(Kind::Ask, &question.1, started);
            s.turns = asked.iter().cloned().chain([answered]).collect();
            s.model = Some(model.into());
            if let Some(id) = keep(&s, &[]) {
                s.id = id;
                *c = Some(s);
            }
        }
    }
}

#[tauri::command]
pub fn list_sheets() -> Vec<Sheet> {
    sheets::list(&sheets::root())
}

/// A file a sheet made (its picture), as base64 for the page to show.
#[tauri::command]
pub fn sheet_file(id: String, name: String) -> Result<String, String> {
    sheets::file(&sheets::root(), &id, &name)
        .map(|b| base64::engine::general_purpose::STANDARD.encode(b))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_sheet(id: String, app: AppHandle) -> Result<(), String> {
    // the conversation going on in the panel starts a new sheet once its own is gone
    let shared = app.state::<crate::app::Shared>();
    let mut c = shared.conversation.lock().unwrap();
    if c.as_ref().is_some_and(|s| s.id == id) {
        *c = None;
    }
    sheets::delete(&sheets::root(), &id).map_err(|e| e.to_string())
}

/// The graphics cards, memory and processor, for This computer.
#[tauri::command]
pub async fn this_computer() -> serde_json::Value {
    let m = horse_core::machine::detect();
    let (cpu, threads) = horse_core::machine::cpu();
    serde_json::json!({
        "cards": m.cards.iter().map(|c| serde_json::json!({"name": c.name, "vram": c.vram})).collect::<Vec<_>>(),
        "ram": m.ram,
        "cpu": cpu,
        "threads": threads,
    })
}

#[tauri::command]
pub fn open_sheets(app: AppHandle) {
    crate::panel::set_open(false);
    show(&app);
}

/// The full-app window: a normal window, made the first time it is asked for.
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("sheets") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let made = tauri::WebviewWindowBuilder::new(
        app,
        "sheets",
        tauri::WebviewUrl::App("app/index.html".into()),
    )
    .title("Super Power Horse")
    .inner_size(1200.0, 760.0)
    .min_inner_size(820.0, 520.0)
    .build();
    if let Err(e) = made {
        eprintln!("Could not open the sheets: {e}");
    }
}
