//! Settings in `<config dir>/super-power-horse/config.json`: the gateway port,
//! its key, where models live, and any friendly names the user changed.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_port")]
    pub gateway_port: u16,
    pub key: String,
    /// Friendly names the user set; they win over the defaults.
    #[serde(default)]
    pub aliases: Option<BTreeMap<String, String>>,
    #[serde(default = "default_models_dir")]
    pub models_dir: PathBuf,
    #[serde(default = "default_preset")]
    pub preset: Option<PathBuf>,
    /// Speak's voice model (its file name without .gguf); Kokoro when none.
    #[serde(default)]
    pub voice: Option<String>,
    /// Which of the voice's speakers; the voice's own default when none.
    #[serde(default)]
    pub speaker: Option<String>,
    /// Models taken off the list: their files stay, the engine leaves them out.
    #[serde(default)]
    pub hidden: Vec<String>,
}

fn default_port() -> u16 {
    4321
}
fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}
fn default_models_dir() -> PathBuf {
    home().join("models")
}
fn default_preset() -> Option<PathBuf> {
    Some(home().join(".config/llama/models.ini")).filter(|p| p.exists())
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| home().join(".config"))
        .join("super-power-horse/config.json")
}

/// Reads the settings, or writes new ones (with a fresh key, readable only by
/// this user) when there are none. A damaged file is reported, never replaced,
/// so apps already using the key keep working once it is fixed.
pub fn load_or_create_at(path: &Path) -> Result<Config, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            format!(
                "The settings file {} is damaged ({e}). Fix or delete it.",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let c = Config {
                gateway_port: default_port(),
                key: crate::gateway::new_key(),
                aliases: None,
                models_dir: default_models_dir(),
                preset: default_preset(),
                voice: None,
                speaker: None,
                hidden: vec![],
            };
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
                .map_err(|e| format!("Could not save settings to {}: {e}", path.display()))?;
            f.write_all(serde_json::to_string_pretty(&c).unwrap().as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(c)
        }
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

/// Changes the settings: written to a private temporary file and renamed
/// over the old one, so a crash never leaves half a settings file (and never
/// loses the key).
fn update_at(path: &Path, change: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut c = load_or_create_at(path)?;
    change(&mut c);
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("Could not save settings to {}: {e}", tmp.display()))?;
    f.write_all(serde_json::to_string_pretty(&c).unwrap().as_bytes())
        .and_then(|_| f.sync_all())
        .and_then(|_| std::fs::rename(&tmp, path))
        .map_err(|e| format!("Could not save settings to {}: {e}", path.display()))
}

/// Remembers that `role` (talk, quick, see...) means model `id`.
pub fn choose_at(path: &Path, role: &str, id: &str) -> Result<(), String> {
    update_at(path, |c| {
        c.aliases
            .get_or_insert_with(BTreeMap::new)
            .insert(role.to_string(), id.to_string());
    })
}

/// Remembers Speak's voice, and which of its speakers.
pub fn choose_voice_at(path: &Path, voice: &str, speaker: Option<&str>) -> Result<(), String> {
    update_at(path, |c| {
        c.voice = Some(voice.to_string());
        c.speaker = speaker.map(String::from);
    })
}

pub fn choose_voice(voice: &str, speaker: Option<&str>) -> Result<(), String> {
    choose_voice_at(&config_path(), voice, speaker)
}

/// Models are looked for, and downloaded, in `dir` from now on.
pub fn use_models_dir_at(path: &Path, dir: &Path) -> Result<(), String> {
    update_at(path, |c| c.models_dir = dir.to_path_buf())
}

pub fn use_models_dir(dir: &Path) -> Result<(), String> {
    use_models_dir_at(&config_path(), dir)
}

/// Takes model `id` off the list (`listed` false), or puts it back.
pub fn list_at(path: &Path, id: &str, listed: bool) -> Result<(), String> {
    update_at(path, |c| {
        c.hidden.retain(|h| h != id);
        if !listed {
            c.hidden.push(id.to_string());
        }
    })
}

pub fn list(id: &str, listed: bool) -> Result<(), String> {
    list_at(&config_path(), id, listed)
}

pub fn choose(role: &str, id: &str) -> Result<(), String> {
    choose_at(&config_path(), role, id)
}

pub fn load_or_create() -> Result<Config, String> {
    load_or_create_at(&config_path())
}

pub fn merged_aliases(
    cfg: &Config,
    mut defaults: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    if let Some(user) = &cfg.aliases {
        defaults.extend(user.clone());
    }
    defaults
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_new_models_folder_is_kept_with_the_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        let key = load_or_create_at(&p).unwrap().key;
        use_models_dir_at(&p, Path::new("/somewhere/models")).unwrap();
        let c = load_or_create_at(&p).unwrap();
        assert_eq!(c.models_dir, Path::new("/somewhere/models"));
        assert_eq!(c.key, key);
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn first_load_creates_a_private_file_with_a_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/config.json");
        let c = load_or_create_at(&p).unwrap();
        assert!(c.key.starts_with("horse-"));
        assert_eq!(c.gateway_port, 4321);
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn second_load_keeps_the_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        let a = load_or_create_at(&p).unwrap();
        let b = load_or_create_at(&p).unwrap();
        assert_eq!(a.key, b.key);
    }

    #[test]
    fn user_aliases_win() {
        let d = tempfile::tempdir().unwrap();
        let mut c = load_or_create_at(&d.path().join("c.json")).unwrap();
        c.aliases = Some(BTreeMap::from([(
            "talk".to_string(),
            "lfm3-1.7b".to_string(),
        )]));
        let defaults = BTreeMap::from([
            ("talk".to_string(), "minicpm".to_string()),
            ("quick".to_string(), "lfm3-1.7b".to_string()),
        ]);
        let m = merged_aliases(&c, defaults);
        assert_eq!(m["talk"], "lfm3-1.7b");
        assert_eq!(m["quick"], "lfm3-1.7b");
    }

    #[test]
    fn a_chosen_model_is_saved_privately_and_kept() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        let c = load_or_create_at(&p).unwrap();
        choose_at(&p, "talk", "lfm3-1.7b").unwrap();
        let back = load_or_create_at(&p).unwrap();
        assert_eq!(back.key, c.key);
        assert_eq!(back.aliases.unwrap()["talk"], "lfm3-1.7b");
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        choose_at(&p, "quick", "nanbeige-3b").unwrap();
        let back = load_or_create_at(&p).unwrap().aliases.unwrap();
        assert_eq!(
            (back["talk"].as_str(), back["quick"].as_str()),
            ("lfm3-1.7b", "nanbeige-3b")
        );
    }

    #[test]
    fn the_voice_and_its_speaker_are_kept_with_the_roles() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        // a settings file from before voices could be chosen
        std::fs::write(
            &p,
            r#"{"key": "horse-old", "aliases": {"talk": "lfm3-1.7b"}}"#,
        )
        .unwrap();
        let c = load_or_create_at(&p).unwrap();
        assert_eq!((c.voice, c.speaker), (None, None));
        choose_voice_at(&p, "pocket-tts-en", Some("alba")).unwrap();
        choose_at(&p, "talk-spoken", "lfm3-1.7b").unwrap();
        let c = load_or_create_at(&p).unwrap();
        assert_eq!(c.voice.as_deref(), Some("pocket-tts-en"));
        assert_eq!(c.speaker.as_deref(), Some("alba"));
        assert_eq!(c.key, "horse-old");
        assert_eq!(c.aliases.unwrap()["talk-spoken"], "lfm3-1.7b");
        choose_voice_at(&p, "Kokoro-82M-F32", None).unwrap();
        assert_eq!(load_or_create_at(&p).unwrap().speaker, None);
    }

    #[test]
    fn a_model_taken_off_the_list_stays_off_until_put_back() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        std::fs::write(&p, r#"{"key": "horse-old"}"#).unwrap();
        assert!(load_or_create_at(&p).unwrap().hidden.is_empty());
        list_at(&p, "huge-400b", false).unwrap();
        list_at(&p, "huge-400b", false).unwrap();
        list_at(&p, "lfm3", false).unwrap();
        let c = load_or_create_at(&p).unwrap();
        assert_eq!(c.hidden, vec!["huge-400b", "lfm3"]);
        assert_eq!(c.key, "horse-old");
        list_at(&p, "huge-400b", true).unwrap();
        assert_eq!(load_or_create_at(&p).unwrap().hidden, vec!["lfm3"]);
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_new_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        std::fs::write(&p, "{oops").unwrap();
        assert!(load_or_create_at(&p).unwrap_err().contains("config.json"));
    }
}
