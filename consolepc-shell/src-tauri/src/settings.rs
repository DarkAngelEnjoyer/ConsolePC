//! User settings, stored as JSON in %APPDATA%\com.consolepc.shell\settings.json.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Accent colour name, one of the UI's presets.
    pub accent: String,
    /// Home background: "screenshots", "art" or "plain".
    pub background: String,
    /// List Ubisoft Connect games.
    pub show_ubisoft: bool,
    /// SteamGridDB API key, for Ubisoft game artwork. Empty = text tiles.
    pub steamgriddb_key: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: "tide".into(),
            background: "screenshots".into(),
            show_ubisoft: true,
            steamgriddb_key: String::new(),
        }
    }
}

const ACCENTS: &[&str] = &["tide", "ember", "moss", "orchid", "gold", "frost"];
const BACKGROUNDS: &[&str] = &["screenshots", "art", "plain"];

impl Settings {
    /// Clamp anything the UI sent to known values.
    pub fn sanitized(mut self) -> Self {
        if !ACCENTS.contains(&self.accent.as_str()) {
            self.accent = Settings::default().accent;
        }
        if !BACKGROUNDS.contains(&self.background.as_str()) {
            self.background = Settings::default().background;
        }
        self.steamgriddb_key = self
            .steamgriddb_key
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(64)
            .collect();
        self
    }
}

pub fn path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

pub fn load(config_dir: &Path) -> Settings {
    fs::read_to_string(path(config_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
        .unwrap_or_default()
        .sanitized()
}

pub fn save(config_dir: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path(config_dir), text).map_err(|e| e.to_string())
}
