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
    /// Game ids ("steam:620") pinned to the front of the shelf.
    pub favourites: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: "tide".into(),
            background: "screenshots".into(),
            show_ubisoft: true,
            steamgriddb_key: String::new(),
            favourites: Vec::new(),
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
        let mut seen = std::collections::HashSet::new();
        self.favourites.retain(|id| is_game_id(id) && seen.insert(id.clone()));
        self.favourites.truncate(500);
        self
    }
}

/// "steam:<digits>" or "ubisoft:<digits>".
pub fn is_game_id(id: &str) -> bool {
    let digits = id.strip_prefix("steam:").or_else(|| id.strip_prefix("ubisoft:"));
    matches!(digits, Some(d) if !d.is_empty() && d.len() <= 12 && d.chars().all(|c| c.is_ascii_digit()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_are_cleaned() {
        let s = Settings {
            favourites: vec!["steam:620".into(), "steam:620".into(), "bad".into(), "ubisoft:12".into()],
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.favourites, vec!["steam:620".to_string(), "ubisoft:12".to_string()]);
    }
}
