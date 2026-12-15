//! Artwork and screenshots for the `steamart` URI scheme.
//!
//! The UI only ever loads images from this scheme (its content security
//! policy blocks the internet), so every download happens here, with fixed
//! hosts and checked paths, and is cached on disk.
//!
//! Paths:
//!   /steam/<appid>/<portrait|hero|logo|header>
//!   /ubisoft/<id>/<portrait|hero>      (SteamGridDB, needs an API key)
//!   /shot/<appid>/<n>                  (Steam store screenshots)

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

const MAX_IMAGE: u64 = 12 * 1024 * 1024;
const MAX_SCREENSHOTS: usize = 12;

/// URLs that failed this session, so we don't keep hammering them.
static MISSES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub struct ArtContext {
    pub cache_dir: PathBuf,
    pub steamgriddb_key: String,
    /// Ubisoft install id → title, for SteamGridDB searches.
    pub ubisoft_title: Option<String>,
}

pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.len() <= 12 && s.chars().all(|c| c.is_ascii_digit())
}

/// Split and validate a request path. Returns (source, id, kind).
pub fn parse_path(path: &str) -> Option<(&str, &str, &str)> {
    let mut parts = path.trim_matches('/').split('/');
    let source = parts.next()?;
    let id = parts.next()?;
    let kind = parts.next()?;
    if parts.next().is_some() || !is_number(id) {
        return None;
    }
    let ok = match source {
        "steam" => matches!(kind, "portrait" | "hero" | "logo" | "header"),
        "ubisoft" => matches!(kind, "portrait" | "hero"),
        "shot" => is_number(kind) && kind.parse::<usize>().map(|n| n < MAX_SCREENSHOTS).unwrap_or(false),
        _ => false,
    };
    ok.then_some((source, id, kind))
}

pub fn get(path: &str, ctx: &ArtContext) -> Option<Image> {
    let (source, id, kind) = parse_path(path)?;
    match source {
        "steam" => steam_art(id, kind, ctx),
        "ubisoft" => ubisoft_art(id, kind, ctx),
        "shot" => screenshot(id, kind.parse().ok()?, ctx),
        _ => None,
    }
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    }
}

fn read_file(path: &Path) -> Option<Image> {
    let bytes = fs::read(path).ok()?;
    (!bytes.is_empty()).then(|| Image { bytes, mime: mime_for(path) })
}

fn steam_art(appid: &str, kind: &str, ctx: &ArtContext) -> Option<Image> {
    if let Some(local) = crate::steam::local_art(appid, kind) {
        return read_file(&local);
    }
    let file = crate::steam::art_file_name(kind)?;
    let cached = ctx.cache_dir.join("art").join("steam").join(appid).join(file);
    if let Some(img) = read_file(&cached) {
        return Some(img);
    }
    let url = crate::steam::cdn_art_url(appid, kind)?;
    download_to(&url, &cached, &[])?;
    read_file(&cached)
}

fn ubisoft_art(id: &str, kind: &str, ctx: &ArtContext) -> Option<Image> {
    let cached = ctx.cache_dir.join("art").join("ubisoft").join(id).join(format!("{kind}.img"));
    if let Some(img) = read_file(&cached) {
        return Some(img);
    }
    if ctx.steamgriddb_key.is_empty() {
        return None;
    }
    let title = ctx.ubisoft_title.as_deref()?;
    let auth = format!("Bearer {}", ctx.steamgriddb_key);
    let headers = [("Authorization", auth.as_str())];

    let search = format!(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
        encode_path_segment(title)
    );
    let found = get_json(&search, &headers)?;
    let game_id = found["data"][0]["id"].as_u64()?;

    let list = match kind {
        "portrait" => format!("https://www.steamgriddb.com/api/v2/grids/game/{game_id}?dimensions=600x900"),
        _ => format!("https://www.steamgriddb.com/api/v2/heroes/game/{game_id}"),
    };
    let images = get_json(&list, &headers)?;
    let url = images["data"][0]["url"].as_str()?.to_string();
    if !url.starts_with("https://cdn2.steamgriddb.com/") {
        return None;
    }
    download_to(&url, &cached, &[])?;
    let bytes = fs::read(&cached).ok()?;
    let mime = if url.ends_with(".png") { "image/png" } else if url.ends_with(".webp") { "image/webp" } else { "image/jpeg" };
    Some(Image { bytes, mime })
}

/// Number of store screenshots for a Steam game (fetches the list once).
pub fn screenshot_count(appid: &str, cache_dir: &Path) -> usize {
    screenshot_urls(appid, cache_dir).len().min(MAX_SCREENSHOTS)
}

fn screenshot_urls(appid: &str, cache_dir: &Path) -> Vec<String> {
    if !is_number(appid) {
        return Vec::new();
    }
    let list_file = cache_dir.join("shots").join(format!("{appid}.json"));
    let json = match fs::read_to_string(&list_file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(j) => j,
        None => {
            let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&filters=screenshots");
            let Some(j) = get_json(&url, &[]) else { return Vec::new() };
            let list = &j[appid]["data"]["screenshots"];
            let _ = fs::create_dir_all(list_file.parent().unwrap_or(cache_dir));
            let _ = fs::write(&list_file, list.to_string());
            list.clone()
        }
    };
    json.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|s| s["path_full"].as_str())
                .filter(|u| is_steam_cdn(u))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Only download screenshots from Steam's own image hosts.
fn is_steam_cdn(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_lowercase();
    !host.contains(':') && !host.contains('@') && host.ends_with(".steamstatic.com")
}

fn screenshot(appid: &str, n: usize, ctx: &ArtContext) -> Option<Image> {
    let cached = ctx.cache_dir.join("shots").join(format!("{appid}_{n}.jpg"));
    if let Some(img) = read_file(&cached) {
        return Some(img);
    }
    let urls = screenshot_urls(appid, &ctx.cache_dir);
    let url = urls.get(n)?;
    download_to(url, &cached, &[])?;
    read_file(&cached)
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn missed(url: &str) -> bool {
    MISSES.lock().ok().and_then(|m| m.as_ref().map(|s| s.contains(url))).unwrap_or(false)
}

fn remember_miss(url: &str) {
    if let Ok(mut m) = MISSES.lock() {
        m.get_or_insert_with(HashSet::new).insert(url.to_string());
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .user_agent("ConsolePC")
        .build()
}

fn get_json(url: &str, headers: &[(&str, &str)]) -> Option<Value> {
    if missed(url) {
        return None;
    }
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    match req.call().ok().and_then(|r| r.into_json::<Value>().ok()) {
        Some(v) => Some(v),
        None => {
            remember_miss(url);
            None
        }
    }
}

fn download_to(url: &str, dest: &Path, headers: &[(&str, &str)]) -> Option<()> {
    if missed(url) {
        return None;
    }
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let result = req.call().ok().and_then(|resp| {
        let mut bytes = Vec::new();
        resp.into_reader().take(MAX_IMAGE).read_to_end(&mut bytes).ok()?;
        (!bytes.is_empty()).then_some(bytes)
    });
    match result {
        Some(bytes) => {
            fs::create_dir_all(dest.parent()?).ok()?;
            fs::write(dest, bytes).ok()
        }
        None => {
            remember_miss(url);
            None
        }
    }
}

fn encode_path_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_checked() {
        assert_eq!(parse_path("/steam/620/portrait"), Some(("steam", "620", "portrait")));
        assert_eq!(parse_path("/shot/620/3"), Some(("shot", "620", "3")));
        assert_eq!(parse_path("/steam/../portrait"), None);
        assert_eq!(parse_path("/steam/620/../../x"), None);
        assert_eq!(parse_path("/ubisoft/12/logo"), None);
        assert_eq!(parse_path("/shot/620/99"), None);
    }

    #[test]
    fn screenshots_only_from_steam() {
        assert!(is_steam_cdn("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/620/ss_1.jpg"));
        assert!(!is_steam_cdn("https://shared.evil.example/ss.jpg"));
        assert!(!is_steam_cdn("https://evil.example/x.steamstatic.com/ss.jpg"));
        assert!(!is_steam_cdn("https://user@evil.steamstatic.com.example/ss.jpg"));
        assert!(!is_steam_cdn("http://shared.akamai.steamstatic.com/ss.jpg"));
    }
}
