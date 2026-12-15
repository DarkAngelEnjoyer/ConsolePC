# ConsolePC

A controller-first game library for a Windows gaming PC: full-screen, driven
entirely by a controller, on the PC's own screen or on a TV through Apollo +
Moonlight. Steam and Ubisoft Connect games.

Two programs:

| Folder | What | Runs as |
|---|---|---|
| `consolepc-daemon/` | Rust. Reads the controller (SDL3), Guide button and chords, desktop-mode mouse and keyboard, game tracking and force-close | admin, Scheduled Task at sign-in |
| `consolepc-shell/` | Tauri 2 (Rust backend + plain HTML/CSS/JS in `ui/`). The home screen, game library, artwork, launching, desktop keyboard window | the signed-in user, never admin |

They talk over two named pipes: see [docs/PROTOCOL.md](docs/PROTOCOL.md).

## Download a build

Every push to `main` is built on GitHub (Windows). Open the latest run under
**Actions**, or the **latest-build** pre-release under **Releases**, and
download `ConsolePC-<version>.zip`. Then follow `README.txt` inside it.

## Build on your PC

Needs Rust (stable, MSVC), Visual Studio Build Tools with C++, and CMake.

```powershell
# Controller service: run from an ADMIN terminal (it must run as admin)
cd consolepc-daemon
cargo run

# ConsolePC screen: run from a normal (non-admin) terminal
cd consolepc-shell\src-tauri
cargo run
```

Or build the installable zip: `powershell -ExecutionPolicy Bypass -File .\build_alpha.ps1`
from an admin Developer PowerShell.

`ui/` also opens in a normal browser (`consolepc-shell/ui/index.html`) with
sample games, for working on the layout without Windows. Arrow keys, Enter,
Escape and F2 (settings) stand in for the controller.

## Logs

- Daemon (release): `%LOCALAPPDATA%\ConsolePC\daemon.log`
- Settings: `%APPDATA%\com.consolepc.shell\settings.json`
