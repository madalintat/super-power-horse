//! Sheets: every finished answer, picture, recording's words and spoken words
//! is kept as a folder under the app's data folder, with `sheet.json` and the
//! files it made. Sheets are never sent anywhere; delete is real deletion.
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ask,
    Draw,
    Listen,
    Speak,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sheet {
    /// The folder's name; set when the sheet is saved or listed.
    #[serde(default)]
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// Seconds since 1970.
    pub created: u64,
    /// What was asked, described, listened to or said.
    pub prompt: String,
    /// Ask: the whole conversation, as (role, text).
    #[serde(default)]
    pub turns: Vec<(String, String)>,
    /// Listen: the words written down.
    #[serde(default)]
    pub text: String,
    /// Files in the sheet's folder: Draw's picture.
    #[serde(default)]
    pub files: Vec<String>,
    /// Seeds the sheet's pen trace.
    pub seed: u64,
    #[serde(default)]
    pub model: Option<String>,
    /// How long it took, in milliseconds.
    #[serde(default)]
    pub took_ms: u64,
}

const RECORD: &str = "sheet.json";

/// `~/.local/share/super-power-horse/sheets`.
pub fn root() -> PathBuf {
    crate::engines::data_root().join("sheets")
}

impl Sheet {
    /// A new sheet made now, titled by the first line of `prompt`.
    pub fn new(kind: Kind, prompt: &str) -> Sheet {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let first = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let mut title: String = first.trim().chars().take(80).collect();
        if title.len() < first.trim().len() {
            title.push('…');
        }
        Sheet {
            id: String::new(),
            kind,
            title,
            created: now.as_secs(),
            prompt: prompt.to_string(),
            turns: vec![],
            text: String::new(),
            files: vec![],
            seed: (now.as_nanos() % 100_000) as u64,
            model: None,
            took_ms: 0,
        }
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.to_string())
}

/// A plain name inside one folder: no separators, no `..`, nothing hidden.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The folder of sheet `id`, only if it is one of ours.
pub fn folder(root: &Path, id: &str) -> io::Result<PathBuf> {
    if !plain(id) {
        return Err(invalid("That is not a sheet."));
    }
    let p = root.join(id);
    if !p.join(RECORD).is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "That sheet is gone.",
        ));
    }
    Ok(p)
}

/// Saves a new sheet with its files into a folder of its own, never into one
/// that exists. Returns its id. A Listen sheet keeps only words: the
/// recording, from a file or the microphone, is never stored.
pub fn save(root: &Path, sheet: &Sheet, files: &[(&str, &[u8])]) -> io::Result<String> {
    if sheet.kind == Kind::Listen && !files.is_empty() {
        return Err(invalid("A recording is never kept, only its words."));
    }
    if !files.iter().all(|(n, _)| plain(n) && *n != RECORD) {
        return Err(invalid("A sheet's file needs a plain name."));
    }
    std::fs::create_dir_all(root)?;
    let stamp = crate::draw::now_stamp().replace(' ', "-");
    let (id, dir) = (1..1000)
        .map(|n| match n {
            1 => stamp.clone(),
            n => format!("{stamp}-{n}"),
        })
        .find_map(|id| {
            let dir = root.join(&id);
            match std::fs::create_dir(&dir) {
                Ok(()) => Some(Ok((id, dir))),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e)),
            }
        })
        .unwrap_or(Err(io::Error::other("too many sheets this second")))?;
    let mut sheet = sheet.clone();
    sheet.id = id.clone();
    sheet.files = files.iter().map(|(n, _)| n.to_string()).collect();
    let written = files
        .iter()
        .try_for_each(|(n, bytes)| create_new(&dir.join(n), bytes))
        .and_then(|_| create_new(&dir.join(RECORD), &json(&sheet)?));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&dir); // no half sheet left behind
        return Err(e);
    }
    Ok(id)
}

fn create_new(p: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)?
        .write_all(bytes)
}

fn json(sheet: &Sheet) -> io::Result<Vec<u8>> {
    serde_json::to_vec_pretty(sheet).map_err(io::Error::other)
}

/// Rewrites sheet `id`'s record (a conversation that went on); its files stay.
pub fn update(root: &Path, id: &str, sheet: &Sheet) -> io::Result<()> {
    let dir = folder(root, id)?;
    let mut sheet = sheet.clone();
    sheet.id = id.to_string();
    let tmp = dir.join(".sheet.json.new");
    std::fs::write(&tmp, json(&sheet)?)?;
    std::fs::rename(tmp, dir.join(RECORD))
}

/// Adds a new file to sheet `id` (a picture drawn later in its conversation); never over one there.
pub fn add_file(root: &Path, id: &str, name: &str, bytes: &[u8]) -> io::Result<()> {
    if !plain(name) || name == RECORD {
        return Err(invalid("A sheet's file needs a plain name."));
    }
    create_new(&folder(root, id)?.join(name), bytes)
}

/// Every sheet, newest first.
/// shortcut: a directory scan each time, move to an index if listing gets slow past thousands of sheets.
pub fn list(root: &Path) -> Vec<Sheet> {
    let mut all: Vec<Sheet> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_str()?.to_string();
            let bytes = std::fs::read(e.path().join(RECORD)).ok()?;
            let mut s: Sheet = serde_json::from_slice(&bytes).ok()?;
            s.id = id;
            Some(s)
        })
        .collect();
    all.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id)));
    all
}

/// A file the sheet made, by its name in the sheet.
pub fn file(root: &Path, id: &str, name: &str) -> io::Result<Vec<u8>> {
    if !plain(name) || name == RECORD {
        return Err(invalid("That is not a file of this sheet."));
    }
    std::fs::read(folder(root, id)?.join(name))
}

/// Deletes sheet `id` and everything in it, for real.
pub fn delete(root: &Path, id: &str) -> io::Result<()> {
    std::fs::remove_dir_all(folder(root, id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(kind: Kind, prompt: &str, created: u64) -> Sheet {
        Sheet {
            created,
            ..Sheet::new(kind, prompt)
        }
    }

    #[test]
    fn saved_sheets_list_newest_first_with_their_files() {
        let t = tempfile::tempdir().unwrap();
        let png: &[u8] = b"\x89PNG fake";
        save(t.path(), &sheet(Kind::Ask, "old", 100), &[]).unwrap();
        let id = save(
            t.path(),
            &sheet(Kind::Draw, "a fox", 300),
            &[("picture.png", png)],
        )
        .unwrap();
        save(t.path(), &sheet(Kind::Speak, "middle", 200), &[]).unwrap();
        let all = list(t.path());
        let titles: Vec<&str> = all.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["a fox", "middle", "old"]);
        assert_eq!(all[0].id, id);
        assert_eq!(all[0].files, ["picture.png"]);
        assert_eq!(file(t.path(), &id, "picture.png").unwrap(), png);
    }

    #[test]
    fn a_sheet_never_lands_in_a_folder_that_exists() {
        let t = tempfile::tempdir().unwrap();
        let a = save(t.path(), &sheet(Kind::Ask, "first", 1), &[]).unwrap();
        let b = save(t.path(), &sheet(Kind::Ask, "second", 1), &[]).unwrap();
        assert_ne!(a, b);
        let mut titles: Vec<String> = list(t.path()).into_iter().map(|s| s.title).collect();
        titles.sort();
        assert_eq!(titles, ["first", "second"]);
    }

    #[test]
    fn a_listen_sheet_keeps_the_words_never_the_recording() {
        let t = tempfile::tempdir().unwrap();
        let mut s = sheet(Kind::Listen, "From the microphone", 1);
        assert!(save(t.path(), &s, &[("recording.wav", b"RIFF")]).is_err());
        assert!(
            list(t.path()).is_empty(),
            "nothing is left of the refused sheet"
        );
        s.text = "hello there".into();
        let id = save(t.path(), &s, &[]).unwrap();
        let inside: Vec<_> = std::fs::read_dir(t.path().join(&id))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(inside, ["sheet.json"]);
        assert_eq!(list(t.path())[0].text, "hello there");
    }

    #[test]
    fn a_conversation_that_goes_on_stays_one_sheet() {
        let t = tempfile::tempdir().unwrap();
        let mut s = sheet(Kind::Ask, "Why?", 1);
        s.turns = vec![("user".into(), "Why?".into())];
        let id = save(t.path(), &s, &[]).unwrap();
        s.turns.push(("assistant".into(), "Because.".into()));
        update(t.path(), &id, &s).unwrap();
        let all = list(t.path());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].turns.len(), 2);
        assert!(update(t.path(), "no-such-sheet", &s).is_err());
    }

    #[test]
    fn delete_removes_the_folder_and_only_ours() {
        let t = tempfile::tempdir().unwrap();
        let id = save(t.path(), &sheet(Kind::Ask, "x", 1), &[]).unwrap();
        std::fs::write(t.path().join("keep.txt"), "mine").unwrap();
        for bad in ["", "..", "../x", "a/b", "keep.txt", ".hidden"] {
            assert!(delete(t.path(), bad).is_err(), "{bad}");
        }
        delete(t.path(), &id).unwrap();
        assert!(!t.path().join(&id).exists());
        assert!(t.path().join("keep.txt").exists());
        assert!(list(t.path()).is_empty());
    }

    #[test]
    fn only_a_sheets_own_files_can_be_read() {
        let t = tempfile::tempdir().unwrap();
        let id = save(t.path(), &sheet(Kind::Ask, "x", 1), &[]).unwrap();
        for bad in ["../x", "/etc/passwd", "sheet.json", ""] {
            assert!(file(t.path(), &id, bad).is_err(), "{bad}");
        }
        assert!(save(t.path(), &sheet(Kind::Draw, "x", 1), &[("../up.png", b"x")]).is_err());
    }

    #[test]
    fn a_broken_folder_is_skipped() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("empty")).unwrap();
        std::fs::create_dir(t.path().join("bad")).unwrap();
        std::fs::write(t.path().join("bad/sheet.json"), "{").unwrap();
        save(t.path(), &sheet(Kind::Ask, "good", 1), &[]).unwrap();
        assert_eq!(list(t.path()).len(), 1);
    }

    #[test]
    fn the_title_is_the_first_line_kept_short() {
        assert_eq!(
            Sheet::new(Kind::Ask, "\n  Hi there \nmore").title,
            "Hi there"
        );
        let long = "word ".repeat(40);
        let t = Sheet::new(Kind::Ask, &long).title;
        assert!(t.ends_with('…') && t.chars().count() == 81, "{t}");
    }
}
