//! Launching a game and following its process.
//!
//! Games start through their launcher's URL (steam://, uplay://), so we
//! don't get a process handle. Instead we watch for a process whose exe is
//! inside the game's install folder, report it to the daemon, and keep
//! following it: launchers and anti-cheat wrappers often hand over to the
//! real game exe, which gets reported as the new pid.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::winutil::{ProcessInfo, is_alive, is_inside, open_url, processes};

/// How long to wait for the game's process to appear.
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// Checks while the game runs; this many misses in a row = the game ended.
const RUNNING_POLL: Duration = Duration::from_secs(2);
const MISSES_BEFORE_ENDED: u32 = 3;

#[derive(Debug, Clone)]
pub enum TrackEvent {
    /// The game's process appeared (or a launcher handed over to a new one).
    Running { pid: u32 },
    /// Nothing appeared in time.
    NotStarted,
    /// We can't follow this game (no install folder known).
    Untracked,
    /// The game's processes are all gone.
    Ended { pid: u32 },
}

/// Helper exes that live in game folders but aren't the game.
fn is_helper(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.contains("crash")
        || name.contains("report")
        || name.contains("redist")
        || name.starts_with("dxsetup")
        || name.starts_with("vcredist")
        || name == "cefsharp.browsersubprocess.exe"
}

/// The game's main process: inside the install folder, not a helper, and
/// preferably not started by another process from the same folder.
pub fn find_game_process(dir: &Path, all: &[ProcessInfo]) -> Option<u32> {
    let candidates: Vec<&ProcessInfo> = all
        .iter()
        .filter(|p| p.path.as_deref().map(|path| is_inside(path, dir) && !is_helper(path)).unwrap_or(false))
        .collect();
    let roots: Vec<&&ProcessInfo> = candidates
        .iter()
        .filter(|p| !candidates.iter().any(|c| c.pid == p.parent))
        .collect();
    roots
        .iter()
        .map(|p| p.pid)
        .max()
        .or_else(|| candidates.iter().map(|p| p.pid).max())
}

/// Open the game's URL and follow it on a background thread. `cancel` stops
/// following (another game was launched, or the daemon closed this one).
pub fn launch<F>(url: String, install_dir: Option<PathBuf>, cancel: Arc<AtomicBool>, on_event: F) -> Result<(), String>
where
    F: Fn(TrackEvent) + Send + 'static,
{
    open_url(&url)?;
    thread::Builder::new()
        .name("game-tracker".into())
        .spawn(move || {
            let Some(dir) = install_dir else {
                on_event(TrackEvent::Untracked);
                return;
            };
            // ---- Wait for the game to appear --------------------------------
            let started = Instant::now();
            let mut pid = loop {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(pid) = find_game_process(&dir, &processes()) {
                    on_event(TrackEvent::Running { pid });
                    break pid;
                }
                if started.elapsed() > START_TIMEOUT {
                    on_event(TrackEvent::NotStarted);
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            };
            // ---- Follow it until it's gone ----------------------------------
            let mut misses = 0;
            loop {
                thread::sleep(RUNNING_POLL);
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                if is_alive(pid) {
                    misses = 0;
                    continue;
                }
                match find_game_process(&dir, &processes()) {
                    Some(next) => {
                        misses = 0;
                        if next != pid {
                            pid = next;
                            on_event(TrackEvent::Running { pid });
                        }
                    }
                    None => {
                        misses += 1;
                        if misses >= MISSES_BEFORE_ENDED {
                            on_event(TrackEvent::Ended { pid });
                            return;
                        }
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, path: &str) -> ProcessInfo {
        ProcessInfo { pid, parent, path: Some(PathBuf::from(path)) }
    }

    #[test]
    fn picks_root_game_process_and_skips_helpers() {
        let dir = Path::new(r"D:\Steam\steamapps\common\Hades");
        let all = vec![
            p(10, 1, r"C:\Program Files (x86)\Steam\steam.exe"),
            p(20, 10, r"D:\Steam\steamapps\common\Hades\x64\Hades.exe"),
            p(21, 20, r"D:\Steam\steamapps\common\Hades\x64\Hades.exe"),
            p(22, 20, r"D:\Steam\steamapps\common\Hades\UnityCrashHandler64.exe"),
        ];
        assert_eq!(find_game_process(dir, &all), Some(20));
    }

    #[test]
    fn nothing_when_not_running() {
        let dir = Path::new(r"D:\Games\Other");
        let all = vec![p(10, 1, r"C:\Windows\explorer.exe")];
        assert_eq!(find_game_process(dir, &all), None);
    }
}
