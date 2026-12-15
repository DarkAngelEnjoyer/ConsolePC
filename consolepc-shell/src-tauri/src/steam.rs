//! Installed Steam games, read from Steam's own files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::library::{Game, Source};
use crate::vdf;
use crate::winutil::{HKEY_CURRENT_USER, reg_string};

/// Steam's install folder, from the registry.
pub fn steam_dir() -> Option<PathBuf> {
    let path = reg_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?;
    let path = PathBuf::from(path.replace('/', "\\"));
    path.is_dir().then_some(path)
}

/// Every Steam library folder ("steamapps" parents).
fn library_dirs(steam: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![steam.to_path_buf()];
    let file = steam.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(file) {
        let root = vdf::parse(&text);
        if let Some(folders) = root.get("libraryfolders").and_then(|v| v.block()) {
            for value in folders.values() {
                // New format: { "path" "D:\\SteamLibrary" ... }; old: "1" "D:\\SteamLibrary".
                let path = match value {
                    vdf::Value::Text(t) => Some(t.clone()),
                    block => block.text("path").map(str::to_string),
                };
                if let Some(p) = path {
                    let p = PathBuf::from(p);
                    if p.is_dir() && !dirs.iter().any(|d| same_path(d, &p)) {
                        dirs.push(p);
                    }
                }
            }
        }
    }
    dirs
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().trim_end_matches('\\') == b.to_string_lossy().to_lowercase().trim_end_matches('\\')
}

/// Apps that Steam installs but that aren't games.
const NOT_GAMES: &[u32] = &[
    228980,  // Steamworks Common Redistributables
    1070560, // Steam Linux Runtime
    1391110, // Steam Linux Runtime - Soldier
    1628350, // Steam Linux Runtime - Sniper
    1493710, // Proton Experimental
    1826330, // Proton EasyAntiCheat Runtime
    1161040, // Proton BattlEye Runtime
    250820,  // SteamVR
    431960,  // Wallpaper Engine
];

fn looks_like_a_tool(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("proton ")
        || n.starts_with("steam linux runtime")
        || n.contains("redistributable")
        || n.contains("dedicated server")
        || n.ends_with(" sdk")
}

pub fn installed_games() -> Vec<Game> {
    let Some(steam) = steam_dir() else { return Vec::new() };
    let mut games = Vec::new();
    for lib in library_dirs(&steam) {
        let apps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&apps) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            let root = vdf::parse(&text);
            let Some(app) = root.get("appstate") else { continue };
            let Some(appid) = app.text("appid").and_then(|a| a.parse::<u32>().ok()) else { continue };
            let title = app.text("name").unwrap_or_default().to_string();
            let flags: u32 = app.text("stateflags").and_then(|f| f.parse().ok()).unwrap_or(0);
            // Bit 4 = fully installed. Skip half-downloaded games and tools.
            if flags & 4 == 0 || title.is_empty() || NOT_GAMES.contains(&appid) || looks_like_a_tool(&title) {
                continue;
            }
            let install_dir = app
                .text("installdir")
                .map(|d| apps.join("common").join(d))
                .filter(|d| d.is_dir());
            let last_played: u64 = app.text("lastplayed").and_then(|t| t.parse().ok()).unwrap_or(0);
            if games.iter().any(|g: &Game| g.source == Source::Steam && g.native_id == appid.to_string()) {
                continue;
            }
            games.push(Game {
                id: format!("steam:{appid}"),
                source: Source::Steam,
                native_id: appid.to_string(),
                title,
                install_dir,
                last_played,
            });
        }
    }
    games
}

pub fn launch_url(appid: &str) -> String {
    format!("steam://rungameid/{appid}")
}

/// Which local artwork file to look for.
pub fn art_file_name(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "portrait" => "library_600x900.jpg",
        "hero" => "library_hero.jpg",
        "logo" => "logo.png",
        "header" => "header.jpg",
        _ => return None,
    })
}

/// Find artwork in Steam's local library cache. Steam has used two layouts:
/// `librarycache/620_library_600x900.jpg`, and since 2024
/// `librarycache/620/library_600x900.jpg` (sometimes in a hashed sub-folder).
pub fn local_art(appid: &str, kind: &str) -> Option<PathBuf> {
    let file = art_file_name(kind)?;
    let cache = steam_dir()?.join("appcache").join("librarycache");
    let old = cache.join(format!("{appid}_{file}"));
    if old.is_file() {
        return Some(old);
    }
    let dir = cache.join(appid);
    let direct = dir.join(file);
    if direct.is_file() {
        return Some(direct);
    }
    // One level of sub-folders.
    let entries = fs::read_dir(&dir).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join(file);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Steam's public CDN copy of the same artwork.
pub fn cdn_art_url(appid: &str, kind: &str) -> Option<String> {
    let file = art_file_name(kind)?;
    Some(format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{appid}/{file}"))
}
