//! Installed Ubisoft Connect games, from the registry Ubisoft Connect keeps:
//! HKLM\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\<id>\InstallDir

use std::path::PathBuf;

use crate::library::{Game, Source};
use crate::winutil::{HKEY_LOCAL_MACHINE, reg_string, reg_subkeys};

const INSTALLS: &str = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";

pub fn installed_games() -> Vec<Game> {
    let mut games = Vec::new();
    for id in reg_subkeys(HKEY_LOCAL_MACHINE, INSTALLS) {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Some(dir) = reg_string(HKEY_LOCAL_MACHINE, &format!(r"{INSTALLS}\{id}"), "InstallDir") else {
            continue;
        };
        let dir = PathBuf::from(dir.replace('/', "\\"));
        if !dir.is_dir() {
            continue;
        }
        // Ubisoft doesn't store a display name here; the folder name is the
        // game's name in practice ("Assassin's Creed Valhalla").
        let title = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("Ubisoft game {id}"));
        games.push(Game {
            id: format!("ubisoft:{id}"),
            source: Source::Ubisoft,
            native_id: id,
            title,
            install_dir: Some(dir),
            last_played: 0,
        });
    }
    games
}

pub fn launch_url(id: &str) -> String {
    format!("uplay://launch/{id}/0")
}
