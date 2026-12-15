//! ConsolePC's screen: the game library you drive with a controller.
//!
//! The UI (ui/) is plain HTML/CSS/JS. This backend finds games, launches
//! them, serves artwork, and talks to the controller daemon, which reads the
//! controller and sends navigation events here.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod background;
mod daemon_link;
mod keyboard;
mod launcher;
mod library;
mod settings;
mod steam;
mod ubisoft;
mod updates;
mod vdf;
mod winutil;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Serialize;
use serde_json::json;
use tauri::http::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use daemon_link::{DaemonLink, LinkEvent};
use launcher::TrackEvent;
use library::{Game, GameDto, Source};
use settings::Settings;

/// Commands the UI may send to the daemon. Game tracking commands
/// (game_launched / game_exited) only ever come from this backend.
const UI_COMMANDS: &[&str] = &["resume_game", "quit_game", "enter_desktop"];
/// Power menu actions.
const POWER_ACTIONS: &[&str] = &["sleep", "restart", "shutdown"];

#[derive(Default)]
struct Status {
    mode: String,
    game: Option<String>,
    controllers: BTreeMap<u64, String>,
    keyboard_open: bool,
    asleep: bool,
}

/// The game this shell launched and is following.
struct Tracked {
    id: String,
    title: String,
    pid: Option<u32>,
    cancel: Arc<AtomicBool>,
}

struct AppState {
    link: Arc<DaemonLink>,
    status: Mutex<Status>,
    settings: Mutex<Settings>,
    library: Mutex<Vec<Game>>,
    tracked: Mutex<Option<Tracked>>,
    /// The last update check, so install uses what we checked, not what the UI says.
    update: Mutex<Option<updates::UpdateInfo>>,
    config_dir: PathBuf,
    cache_dir: PathBuf,
}

#[derive(Serialize)]
struct StatusDto {
    connected: bool,
    mode: String,
    game: Option<String>,
    playing_id: Option<String>,
    controllers: Vec<String>,
    keyboard_open: bool,
}

// ---------------------------------------------------------------------------
// Commands for the UI
// ---------------------------------------------------------------------------

#[tauri::command]
async fn get_library(state: State<'_, AppState>) -> Result<Vec<GameDto>, String> {
    let include_ubisoft = state.settings.lock().map_err(|e| e.to_string())?.show_ubisoft;
    let games = library::scan(include_ubisoft);
    let dtos = games.iter().map(GameDto::from).collect();
    *state.library.lock().map_err(|e| e.to_string())? = games;
    Ok(dtos)
}

#[tauri::command]
fn get_status(state: State<'_, AppState>) -> StatusDto {
    let status = state.status.lock().unwrap();
    let tracked = state.tracked.lock().unwrap();
    StatusDto {
        connected: state.link.connected(),
        mode: if status.mode.is_empty() { "shell".into() } else { status.mode.clone() },
        game: status.game.clone(),
        playing_id: tracked.as_ref().map(|t| t.id.clone()),
        controllers: status.controllers.values().cloned().collect(),
        keyboard_open: status.keyboard_open,
    }
}

#[tauri::command]
async fn launch_game(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let game = state
        .library
        .lock()
        .map_err(|e| e.to_string())?
        .iter()
        .find(|g| g.id == id)
        .cloned()
        .ok_or("That game isn't in the library any more.")?;

    {
        let tracked = state.tracked.lock().map_err(|e| e.to_string())?;
        if let Some(t) = tracked.as_ref() {
            if t.id == game.id {
                return state.link.send(&json!({ "type": "resume_game" }));
            }
            return Err(format!("{} is still running. Quit it first.", t.title));
        }
    }

    let cancel = Arc::new(AtomicBool::new(false));
    *state.tracked.lock().map_err(|e| e.to_string())? = Some(Tracked {
        id: game.id.clone(),
        title: game.title.clone(),
        pid: None,
        cancel: cancel.clone(),
    });

    let handle = app.clone();
    let game_id = game.id.clone();
    let title = game.title.clone();
    let result = launcher::launch(library::launch_url(&game), game.install_dir.clone(), cancel, move |event| {
        on_track_event(&handle, &game_id, &title, event)
    });
    if let Err(e) = result {
        *state.tracked.lock().map_err(|e| e.to_string())? = None;
        return Err(e);
    }
    let _ = app.emit_to("main", "launch", json!({ "status": "starting", "id": game.id, "title": game.title }));
    Ok(())
}

#[tauri::command]
fn ui_command(state: State<'_, AppState>, command: String) -> Result<(), String> {
    if !UI_COMMANDS.contains(&command.as_str()) {
        return Err(format!("unknown command {command}"));
    }
    state.link.send(&json!({ "type": command }))
}

#[tauri::command]
fn power(state: State<'_, AppState>, action: String) -> Result<(), String> {
    if !POWER_ACTIONS.contains(&action.as_str()) {
        return Err(format!("unknown power action {action}"));
    }
    state.link.send(&json!({ "type": "power", "action": action }))
}

/// Pin a game to the front of the shelf, or unpin it. Returns the new list.
#[tauri::command]
fn toggle_favourite(state: State<'_, AppState>, id: String) -> Result<Vec<String>, String> {
    if !settings::is_game_id(&id) {
        return Err("not a game".into());
    }
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    if let Some(i) = settings.favourites.iter().position(|f| *f == id) {
        settings.favourites.remove(i);
    } else {
        settings.favourites.push(id);
    }
    let cleaned = settings.clone().sanitized();
    settings::save(&state.config_dir, &cleaned)?;
    *settings = cleaned;
    Ok(settings.favourites.clone())
}

/// From the desktop keyboard window only.
#[tauri::command]
fn keyboard_send(window: WebviewWindow, state: State<'_, AppState>, kind: String, value: Option<String>) -> Result<(), String> {
    if window.label() != keyboard::LABEL {
        return Err("not allowed from this window".into());
    }
    let value = value.unwrap_or_default();
    let command = match kind.as_str() {
        "text" => json!({ "type": "type_text", "text": value.chars().take(256).collect::<String>() }),
        "key" => json!({ "type": "key_press", "key": value }),
        "close" => json!({ "type": "keyboard_close" }),
        _ => return Err(format!("unknown keyboard action {kind}")),
    };
    state.link.send(&command)
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: Settings) -> Result<Settings, String> {
    let settings = settings.sanitized();
    settings::save(&state.config_dir, &settings)?;
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();
    Ok(settings)
}

#[tauri::command]
async fn screenshot_count(state: State<'_, AppState>, appid: String) -> Result<usize, String> {
    let cache = state.cache_dir.clone();
    Ok(art::screenshot_count(&appid, &cache))
}

#[tauri::command]
fn current_build() -> Option<u32> {
    updates::current_build()
}

#[tauri::command]
async fn check_update(state: State<'_, AppState>) -> Result<updates::UpdateInfo, String> {
    let info = tauri::async_runtime::spawn_blocking(updates::check)
        .await
        .map_err(|e| e.to_string())??;
    *state.update.lock().map_err(|e| e.to_string())? = Some(info.clone());
    Ok(info)
}

#[tauri::command]
async fn install_update(state: State<'_, AppState>) -> Result<(), String> {
    let info = state
        .update
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .filter(|i| i.available)
        .ok_or("Check for updates first.")?;
    if state.tracked.lock().map_err(|e| e.to_string())?.is_some() {
        return Err("Quit your game before updating.".into());
    }
    tauri::async_runtime::spawn_blocking(move || updates::download_and_install(&info))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn exit_app(app: AppHandle) {
    app.exit(0);
}

// ---------------------------------------------------------------------------
// Game tracking and daemon events
// ---------------------------------------------------------------------------

fn on_track_event(app: &AppHandle, game_id: &str, title: &str, event: TrackEvent) {
    let state = app.state::<AppState>();
    let still_ours = |tracked: &Option<Tracked>| tracked.as_ref().map(|t| t.id == game_id).unwrap_or(false);
    match event {
        TrackEvent::Running { pid } => {
            {
                let mut tracked = state.tracked.lock().unwrap();
                if !still_ours(&tracked) {
                    return;
                }
                if let Some(t) = tracked.as_mut() {
                    t.pid = Some(pid);
                }
            }
            let _ = state.link.send(&json!({ "type": "game_launched", "pid": pid, "title": title }));
            let _ = app.emit_to("main", "launch", json!({ "status": "running", "id": game_id, "title": title }));
        }
        TrackEvent::NotStarted | TrackEvent::Untracked => {
            {
                let mut tracked = state.tracked.lock().unwrap();
                if !still_ours(&tracked) {
                    return;
                }
                *tracked = None;
            }
            let status = if matches!(event, TrackEvent::NotStarted) { "failed" } else { "untracked" };
            let _ = app.emit_to("main", "launch", json!({ "status": status, "id": game_id, "title": title }));
        }
        TrackEvent::Ended { pid } => {
            {
                let mut tracked = state.tracked.lock().unwrap();
                if !still_ours(&tracked) {
                    return;
                }
                *tracked = None;
            }
            let _ = state.link.send(&json!({ "type": "game_exited", "pid": pid }));
            let _ = app.emit_to("main", "launch", json!({ "status": "ended", "id": game_id, "title": title }));
        }
    }
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn set_asleep(app: &AppHandle, asleep: bool) {
    let state = app.state::<AppState>();
    {
        let mut status = state.status.lock().unwrap();
        if status.asleep == asleep {
            return;
        }
        status.asleep = asleep;
    }
    if let Some(window) = main_window(app) {
        if asleep {
            background::sleep(&window);
        } else {
            background::wake(&window);
            // The UI may have missed events while suspended.
            let _ = app.emit_to("main", "resync", ());
        }
    }
}

fn set_keyboard(app: &AppHandle, open: bool) {
    let state = app.state::<AppState>();
    state.status.lock().unwrap().keyboard_open = open;
    if let Some(window) = app.get_webview_window(keyboard::LABEL) {
        if open {
            keyboard::show(&window);
            let _ = app.emit_to(keyboard::LABEL, "keyboard-open", ());
        } else {
            keyboard::hide(&window);
        }
    }
}

fn on_link_event(app: &AppHandle, event: LinkEvent) {
    let state = app.state::<AppState>();
    match event {
        LinkEvent::Connected => {
            // If the daemon restarted mid-game, tell it about the game again.
            let resend = state
                .tracked
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|t| t.pid.map(|pid| json!({ "type": "game_launched", "pid": pid, "title": t.title })));
            if let Some(cmd) = resend {
                let _ = state.link.send(&cmd);
            }
            let _ = app.emit_to("main", "link", json!({ "connected": true }));
        }
        LinkEvent::Disconnected => {
            state.status.lock().unwrap().controllers.clear();
            set_keyboard(app, false);
            set_asleep(app, false);
            let _ = app.emit_to("main", "link", json!({ "connected": false }));
        }
        LinkEvent::Message(msg) => {
            let kind = msg["type"].as_str().unwrap_or_default().to_string();
            match kind.as_str() {
                "hello" | "state" => {
                    let mode = msg["mode"].as_str().unwrap_or("shell").to_string();
                    {
                        let mut status = state.status.lock().unwrap();
                        status.mode = mode.clone();
                        status.game = msg["game"].as_str().map(str::to_string);
                    }
                    set_asleep(app, mode == "in_game" || mode == "desktop");
                }
                "show_home" => set_asleep(app, false),
                "nav" => {
                    let action = msg["action"].clone();
                    let keyboard_open = state.status.lock().unwrap().keyboard_open;
                    let target = if keyboard_open { keyboard::LABEL } else { "main" };
                    let _ = app.emit_to(target, "nav", action);
                    return;
                }
                "keyboard" => {
                    set_keyboard(app, msg["open"].as_bool().unwrap_or(false));
                    return;
                }
                "game_ended" => {
                    let pid = msg["pid"].as_u64().map(|p| p as u32);
                    let mut tracked = state.tracked.lock().unwrap();
                    let matches = tracked.as_ref().map(|t| t.pid.is_none() || t.pid == pid).unwrap_or(false);
                    if matches {
                        if let Some(t) = tracked.take() {
                            t.cancel.store(true, Ordering::SeqCst);
                        }
                    }
                }
                "controller_connected" => {
                    if let (Some(id), Some(name)) = (msg["id"].as_u64(), msg["name"].as_str()) {
                        state.status.lock().unwrap().controllers.insert(id, name.to_string());
                    }
                }
                "controller_disconnected" => {
                    if let Some(id) = msg["id"].as_u64() {
                        state.status.lock().unwrap().controllers.remove(&id);
                    }
                }
                _ => {}
            }
            let _ = app.emit_to("main", "daemon", msg);
        }
    }
}

// ---------------------------------------------------------------------------
// Artwork scheme
// ---------------------------------------------------------------------------

fn art_response(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let state = app.state::<AppState>();
    let ubisoft_title = match art::parse_path(path) {
        Some(("ubisoft", id, _)) => state.library.lock().ok().and_then(|lib| {
            lib.iter()
                .find(|g| g.source == Source::Ubisoft && g.native_id == id)
                .map(|g| g.title.clone())
        }),
        _ => None,
    };
    let ctx = art::ArtContext {
        cache_dir: state.cache_dir.clone(),
        steamgriddb_key: state.settings.lock().map(|s| s.steamgriddb_key.clone()).unwrap_or_default(),
        ubisoft_title,
    };
    match art::get(path, &ctx) {
        Some(image) => Response::builder()
            .status(200)
            .header("Content-Type", image.mime)
            .header("Cache-Control", "max-age=604800")
            .header("Access-Control-Allow-Origin", "*")
            .body(image.bytes)
            .unwrap(),
        None => Response::builder().status(404).body(Vec::new()).unwrap(),
    }
}

// ---------------------------------------------------------------------------

fn main() {
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("steamart", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            thread::spawn(move || responder.respond(art_response(&app, &path)));
        })
        .invoke_handler(tauri::generate_handler![
            get_library,
            get_status,
            launch_game,
            ui_command,
            power,
            toggle_favourite,
            keyboard_send,
            get_settings,
            save_settings,
            screenshot_count,
            current_build,
            check_update,
            install_update,
            exit_app,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app.path().app_config_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            let settings = settings::load(&config_dir);
            let link = Arc::new(DaemonLink::default());
            app.manage(AppState {
                link: link.clone(),
                status: Mutex::new(Status::default()),
                settings: Mutex::new(settings),
                library: Mutex::new(Vec::new()),
                tracked: Mutex::new(None),
                update: Mutex::new(None),
                config_dir,
                cache_dir,
            });
            keyboard::create(&handle)?;
            let events_handle = handle.clone();
            link.start(move |event| on_link_event(&events_handle, event));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("ConsolePC couldn't start");
}
