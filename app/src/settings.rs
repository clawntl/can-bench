//! What the user chose about the app itself, in `settings.json`, and where its other files are.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tidy_store::{Folders, Store};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    /// Look for updates when the app starts.
    pub update_check: bool,
    /// Offer pre-releases as well.
    pub previews: bool,
    /// Show what we send next to the trace.
    pub transmit: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { look: Look::System, update_check: true, previews: false, transmit: true }
    }
}

/// Firmware files, the periodic list and the last profile: `%APPDATA%\CanBench`,
/// `~/.local/share/CanBench` or `~/Library/Application Support/CanBench`.
pub fn data_dir() -> PathBuf {
    Folders::new("CanBench").data().unwrap_or_else(|| PathBuf::from("CanBench"))
}

/// The settings. The first time, those of versions before 0.4 are taken over.
pub fn open() -> Store<Settings> {
    let path = Folders::new("CanBench").settings().map(|d| d.join("settings.json"));
    let new = path.as_ref().is_some_and(|p| !p.exists());
    let mut store = Store::open(path);
    if new {
        store.value = before(&data_dir());
    }
    store
}

/// `theme.txt` and `update-check.txt`, one word each.
fn before(dir: &Path) -> Settings {
    let word = |file: &str| std::fs::read_to_string(dir.join(file)).map(|s| s.trim().to_string()).unwrap_or_default();
    let look = match word("theme.txt").as_str() {
        "dark" => Look::Dark,
        "light" => Look::Light,
        _ => Look::System,
    };
    Settings { look, update_check: word("update-check.txt") != "off", ..Settings::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_choices_are_kept() {
        let dir = std::env::temp_dir().join(format!("can-bench-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(before(&dir), Settings::default());
        std::fs::write(dir.join("theme.txt"), "dark").unwrap();
        std::fs::write(dir.join("update-check.txt"), "off\n").unwrap();
        assert_eq!(before(&dir), Settings { look: Look::Dark, update_check: false, ..Settings::default() });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_and_missing_keys_do_no_harm() {
        let s: Settings = serde_json::from_str(r#"{ "look": "light", "later": 1 }"#).unwrap();
        assert_eq!(s, Settings { look: Look::Light, ..Settings::default() });
    }
}
