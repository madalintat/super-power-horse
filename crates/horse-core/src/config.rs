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
    fn a_broken_file_is_an_error_not_a_new_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        std::fs::write(&p, "{oops").unwrap();
        assert!(load_or_create_at(&p).unwrap_err().contains("config.json"));
    }
}
