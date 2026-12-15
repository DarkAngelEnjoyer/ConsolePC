//! "Check for updates": compares this build with the newest GitHub build
//! (the "latest-build" release) and installs it on request.
//!
//! Installing downloads the zip from GitHub, extracts it to a temporary
//! folder and runs its installer with -Update. The installer asks Windows for
//! admin rights, so the person has to approve one prompt (with a mouse: UAC
//! prompts can't be answered with a controller).

use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

const RELEASE_API: &str = "https://api.github.com/repos/DarkAngelEnjoyer/ConsolePC/releases/tags/latest-build";
const DOWNLOAD_PREFIX: &str = "https://github.com/darkangelenjoyer/consolepc/releases/download/";
const MAX_ZIP: u64 = 200 * 1024 * 1024;

/// Set by the GitHub build (run number). Missing in local builds.
pub fn current_build() -> Option<u32> {
    option_env!("CONSOLEPC_BUILD").and_then(|b| b.parse().ok())
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current: Option<u32>,
    pub latest: u32,
    pub version: String,
    pub available: bool,
    #[serde(skip)]
    pub url: String,
}

/// "ConsolePC-0.2.0-build.9.zip" → ("0.2.0-build.9", 9)
pub fn parse_asset_name(name: &str) -> Option<(String, u32)> {
    let version = name.strip_prefix("ConsolePC-")?.strip_suffix(".zip")?;
    let build = version.rsplit_once("-build.")?.1.parse().ok()?;
    Some((version.to_string(), build))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(300))
        .user_agent("ConsolePC")
        .build()
}

pub fn check() -> Result<UpdateInfo, String> {
    let release: Value = agent()
        .get(RELEASE_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?
        .into_json()
        .map_err(|e| format!("GitHub sent something unexpected: {e}"))?;
    let assets = release["assets"].as_array().ok_or("The latest build has no files yet.")?;
    for asset in assets {
        let (Some(name), Some(url)) = (asset["name"].as_str(), asset["browser_download_url"].as_str()) else {
            continue;
        };
        let Some((version, latest)) = parse_asset_name(name) else { continue };
        if !url.to_lowercase().starts_with(DOWNLOAD_PREFIX) {
            return Err("The download link isn't from ConsolePC's GitHub page.".into());
        }
        let current = current_build();
        return Ok(UpdateInfo {
            current,
            latest,
            version,
            available: current.map(|c| latest > c).unwrap_or(true),
            url: url.to_string(),
        });
    }
    Err("The latest build has no ConsolePC zip.".into())
}

/// Download the update and start its installer. Returns once the installer
/// has been started; ConsolePC is closed by the installer and reopened after.
pub fn download_and_install(info: &UpdateInfo) -> Result<(), String> {
    let dir = std::env::temp_dir().join("ConsolePC-update");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join(format!("ConsolePC-{}.zip", info.version));
    download(&info.url, &zip)?;

    let script = dir.join("apply-update.ps1");
    fs::write(&script, APPLY_SCRIPT).map_err(|e| e.to_string())?;
    let extract_to = dir.join(&info.version);

    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&script)
        .arg("-Zip")
        .arg(&zip)
        .arg("-Destination")
        .arg(&extract_to)
        .spawn()
        .map_err(|e| format!("Couldn't start the installer: {e}"))?;
    Ok(())
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let response = agent().get(url).call().map_err(|e| format!("Download failed: {e}"))?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_ZIP)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Download failed: {e}"))?;
    // Every zip starts with "PK".
    if bytes.len() < 1024 || !bytes.starts_with(b"PK") {
        return Err("The download wasn't a ConsolePC zip.".into());
    }
    fs::write(dest, bytes).map_err(|e| e.to_string())
}

/// Extracts the zip and runs its installer in update mode.
const APPLY_SCRIPT: &str = r#"param([string]$Zip, [string]$Destination)
$ErrorActionPreference = "Stop"
Expand-Archive -LiteralPath $Zip -DestinationPath $Destination -Force
Get-ChildItem -LiteralPath $Destination -Recurse -File | Unblock-File
$installer = Join-Path $Destination "setup\install.ps1"
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $installer -Update
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_build_number_from_zip_name() {
        assert_eq!(parse_asset_name("ConsolePC-0.2.0-build.9.zip"), Some(("0.2.0-build.9".into(), 9)));
        assert_eq!(parse_asset_name("ConsolePC-0.2.0.zip"), None);
        assert_eq!(parse_asset_name("Other-0.2.0-build.9.zip"), None);
    }
}
