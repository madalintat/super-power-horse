//! Sheets in the app: kept when something finishes in the panel, and the
//! full-app window that shows them with the facts of this computer.
use base64::Engine as _;
use horse_core::sheets::{self, Kind, Sheet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// Saves a new sheet. Keeping it never gets in the way of the answer itself.
pub(crate) fn keep(sheet: &Sheet, files: &[(&str, &[u8])]) -> Option<String> {
    keep_in(&sheets::root(), sheet, files)
}

fn keep_in(root: &Path, sheet: &Sheet, files: &[(&str, &[u8])]) -> Option<String> {
    match sheets::save(root, sheet, files) {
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
/// Once its sheet is deleted, what came before is never written again.
pub(crate) fn keep_answer(
    root: &Path,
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
    let forgotten = match c.as_mut() {
        Some(s) if !s.id.is_empty() => {
            s.turns.extend([question.clone(), answered.clone()]);
            (s.model, s.took_ms) = (Some(model.into()), took_ms);
            match sheets::update(root, &s.id.clone(), s) {
                Ok(()) => return,
                // deleted outside the app: the same as deleted in it
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
                Err(e) => return eprintln!("Could not keep the sheet: {e}"),
            }
        }
        Some(_) => true,
        None => false,
    };
    let mut s = finished(Kind::Ask, &question.1, started);
    s.turns = if forgotten {
        vec![question.clone(), answered]
    } else {
        asked.iter().cloned().chain([answered]).collect()
    };
    s.model = Some(model.into());
    if let Some(id) = keep_in(root, &s, &[]) {
        s.id = id;
        *c = Some(s);
    }
}

/// The id of the conversation's sheet, once it has one.
pub(crate) fn conversation_id(conversation: &Mutex<Option<Sheet>>) -> Option<String> {
    let c = conversation.lock().unwrap();
    c.as_ref().map(|s| s.id.clone()).filter(|id| !id.is_empty())
}

/// A picture drawn in the conversation: it joins the conversation's sheet as a
/// ("picture", file name) turn after what was asked, or starts a Draw sheet.
/// `drew_in` is the conversation it was asked in: if New came meanwhile, the
/// picture keeps a sheet of its own and leaves the new conversation alone.
pub(crate) fn keep_picture(
    root: &Path,
    conversation: &Mutex<Option<Sheet>>,
    drew_in: Option<String>,
    asked: &str,
    png: &[u8],
    started: Instant,
) {
    let mut c = conversation.lock().unwrap();
    let same = c
        .as_ref()
        .map(|s| s.id.as_str())
        .filter(|id| !id.is_empty())
        == drew_in.as_deref();
    if let Some(s) = c.as_mut().filter(|s| same && !s.id.is_empty()) {
        let name = format!("picture-{}.png", s.files.len() + 1);
        let id = s.id.clone();
        let mut next = s.clone();
        next.turns.extend([
            ("user".into(), asked.into()),
            ("picture".into(), name.clone()),
        ]);
        next.files.push(name.clone());
        match sheets::add_file(root, &id, &name, png).and_then(|_| sheets::update(root, &id, &next))
        {
            Ok(()) => return *s = next,
            // deleted outside the app: the picture starts a sheet of its own
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return eprintln!("Could not keep the sheet: {e}"),
        }
    }
    let mut s = finished(Kind::Draw, asked, started);
    s.turns = vec![
        ("user".into(), asked.into()),
        ("picture".into(), "picture.png".into()),
    ];
    if let Some(id) = keep_in(root, &s, &[("picture.png", png)]) {
        (s.id, s.files) = (id, vec!["picture.png".into()]);
        if same {
            *c = Some(s);
        }
    }
}

/// The newest picture of the conversation, as PNG.
pub(crate) fn last_picture(
    root: &Path,
    conversation: &Mutex<Option<Sheet>>,
) -> Result<Vec<u8>, String> {
    let c = conversation.lock().unwrap();
    let s = c
        .as_ref()
        .ok_or("There is no picture in this conversation.")?;
    let name = s
        .turns
        .iter()
        .rev()
        .find(|(role, _)| role == "picture")
        .map(|(_, name)| name)
        .ok_or("There is no picture in this conversation.")?;
    sheets::file(root, &s.id, name)
        .map_err(|_| "That picture is gone: its sheet was deleted.".into())
}

/// The conversation's sheet `id` is being deleted: what it held is never saved again.
fn forget(conversation: &Mutex<Option<Sheet>>, id: &str) {
    let mut c = conversation.lock().unwrap();
    if c.as_ref().is_some_and(|s| s.id == id) {
        // an empty id marks it: the next answer starts a sheet of its own
        *c = Some(Sheet::new(Kind::Ask, ""));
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
    forget(&app.state::<crate::app::Shared>().conversation, &id);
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

/// Opens the full app; `view` "computer" opens it on This computer.
#[tauri::command]
pub fn open_sheets(app: AppHandle, view: Option<String>) {
    crate::panel::set_open(false);
    show_at(&app, view.as_deref() == Some("computer"));
}

/// The full-app window: a normal window, made the first time it is asked for.
pub fn show(app: &AppHandle) {
    show_at(app, false);
}

fn show_at(app: &AppHandle, computer: bool) {
    if let Some(w) = app.get_webview_window("sheets") {
        if computer {
            let _ = w.eval("location.hash = 'computer'; window.dispatchEvent(new HashChangeEvent('hashchange'))");
        }
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let page = if computer {
        "app/index.html#computer"
    } else {
        "app/index.html"
    };
    let made = tauri::WebviewWindowBuilder::new(app, "sheets", tauri::WebviewUrl::App(page.into()))
        .title("Super Power Horse")
        .inner_size(1200.0, 760.0)
        .min_inner_size(820.0, 520.0)
        .build();
    if let Err(e) = made {
        eprintln!("Could not open the sheets: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(role: &str, text: &str) -> (String, String) {
        (role.into(), text.into())
    }

    fn only_sheet(root: &std::path::Path) -> Sheet {
        let all = sheets::list(root);
        assert_eq!(all.len(), 1, "{all:?}");
        all.into_iter().next().unwrap()
    }

    #[test]
    fn a_deleted_conversation_never_comes_back_with_the_next_answer() {
        let d = tempfile::tempdir().unwrap();
        let c = Mutex::new(None);
        let q1 = turn("user", "my secret");
        keep_answer(
            d.path(),
            &c,
            std::slice::from_ref(&q1),
            "noted",
            "m",
            Instant::now(),
        );
        let id = only_sheet(d.path()).id;
        forget(&c, &id);
        sheets::delete(d.path(), &id).unwrap();
        let asked = [q1, turn("assistant", "noted"), turn("user", "the weather?")];
        keep_answer(d.path(), &c, &asked, "sunny", "m", Instant::now());
        let s = only_sheet(d.path());
        assert_eq!(
            s.turns,
            vec![turn("user", "the weather?"), turn("assistant", "sunny")]
        );
    }

    #[test]
    fn a_picture_and_the_questions_after_it_are_one_sheet() {
        let d = tempfile::tempdir().unwrap();
        let c = Mutex::new(None);
        assert!(last_picture(d.path(), &c).is_err(), "no picture yet");
        let drew = turn("user", "Draw me a picture of a horse.");
        keep_picture(
            d.path(),
            &c,
            conversation_id(&c),
            &drew.1,
            b"horse png",
            Instant::now(),
        );
        assert_eq!(last_picture(d.path(), &c).unwrap(), b"horse png");
        let asked = [
            drew.clone(),
            turn("assistant", "I drew it."),
            turn("user", "What do you think about this picture?"),
        ];
        keep_answer(
            d.path(),
            &c,
            &asked,
            "A brown horse.",
            "see-model",
            Instant::now(),
        );
        keep_picture(
            d.path(),
            &c,
            conversation_id(&c),
            "And a cat.",
            b"cat png",
            Instant::now(),
        );
        let s = only_sheet(d.path());
        assert_eq!(s.kind, Kind::Draw);
        assert_eq!(s.title, "Draw me a picture of a horse.");
        assert_eq!(
            s.turns,
            vec![
                drew,
                turn("picture", "picture.png"),
                turn("user", "What do you think about this picture?"),
                turn("assistant", "A brown horse."),
                turn("user", "And a cat."),
                turn("picture", "picture-2.png"),
            ]
        );
        assert_eq!(s.files, ["picture.png", "picture-2.png"]);
        assert_eq!(s.model.as_deref(), Some("see-model"));
        assert_eq!(last_picture(d.path(), &c).unwrap(), b"cat png");
    }

    #[test]
    fn a_picture_drawn_in_a_conversation_joins_its_sheet() {
        let d = tempfile::tempdir().unwrap();
        let c = Mutex::new(None);
        let q1 = turn("user", "Hi");
        keep_answer(
            d.path(),
            &c,
            std::slice::from_ref(&q1),
            "Hello.",
            "m",
            Instant::now(),
        );
        keep_picture(
            d.path(),
            &c,
            conversation_id(&c),
            "a fox",
            b"fox",
            Instant::now(),
        );
        let s = only_sheet(d.path());
        assert_eq!(s.kind, Kind::Ask);
        assert_eq!(s.turns.last(), Some(&turn("picture", "picture-1.png")));
        assert_eq!(s.files, ["picture-1.png"]);
        assert_eq!(
            sheets::file(d.path(), &s.id, "picture-1.png").unwrap(),
            b"fox"
        );
        // its sheet deleted: the next picture starts a sheet of its own
        forget(&c, &s.id);
        sheets::delete(d.path(), &s.id).unwrap();
        keep_picture(
            d.path(),
            &c,
            conversation_id(&c),
            "an owl",
            b"owl",
            Instant::now(),
        );
        let s = only_sheet(d.path());
        assert_eq!(
            s.turns,
            vec![turn("user", "an owl"), turn("picture", "picture.png")]
        );
    }

    #[test]
    fn a_picture_finished_after_new_keeps_to_itself() {
        let d = tempfile::tempdir().unwrap();
        let c = Mutex::new(None);
        let old = turn("user", "Hi");
        keep_answer(
            d.path(),
            &c,
            std::slice::from_ref(&old),
            "Hello.",
            "m",
            Instant::now(),
        );
        let drew_in = conversation_id(&c);
        assert!(drew_in.is_some());
        // New, and a question answered, while the picture was drawn
        *c.lock().unwrap() = None;
        let new = turn("user", "Fresh start");
        keep_answer(
            d.path(),
            &c,
            std::slice::from_ref(&new),
            "Yes.",
            "m",
            Instant::now(),
        );
        let now = conversation_id(&c);
        keep_picture(d.path(), &c, drew_in, "a fox", b"fox", Instant::now());
        assert_eq!(
            conversation_id(&c),
            now,
            "the new conversation stays the conversation"
        );
        let all = sheets::list(d.path());
        assert_eq!(all.len(), 3, "the picture has a sheet of its own");
        for s in &all {
            let pictures = s.turns.iter().filter(|(r, _)| r == "picture").count();
            assert_eq!(
                pictures,
                usize::from(s.turns[0].1 == "a fox"),
                "{:?}",
                s.turns
            );
        }
        // New with nothing asked yet: the picture does not start the next conversation either
        let drew_in = conversation_id(&c);
        *c.lock().unwrap() = None;
        keep_picture(d.path(), &c, drew_in, "an owl", b"owl", Instant::now());
        assert!(c.lock().unwrap().is_none());
    }

    #[test]
    fn a_conversation_whose_folder_went_away_starts_a_new_sheet() {
        let d = tempfile::tempdir().unwrap();
        let c = Mutex::new(None);
        let q1 = turn("user", "first");
        keep_answer(
            d.path(),
            &c,
            std::slice::from_ref(&q1),
            "one",
            "m",
            Instant::now(),
        );
        sheets::delete(d.path(), &only_sheet(d.path()).id).unwrap();
        let asked = [q1, turn("assistant", "one"), turn("user", "second")];
        keep_answer(d.path(), &c, &asked, "two", "m", Instant::now());
        let s = only_sheet(d.path());
        assert_eq!(
            s.turns,
            vec![turn("user", "second"), turn("assistant", "two")]
        );
    }
}
