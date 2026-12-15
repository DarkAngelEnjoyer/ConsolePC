# ConsolePC daemon ↔ shell protocol (v1)

Two one-way named pipes, local machine only:

| Pipe | Direction | Shell opens with |
|---|---|---|
| `\\.\pipe\consolepc-daemon.events` | daemon → shell | read |
| `\\.\pipe\consolepc-daemon.commands` | shell → daemon | write |

Open **events first**, then commands. One shell can be connected at a time.
If either side closes, the daemon drops both and waits for a new shell.

Only the user the daemon runs as can open the pipes (plus SYSTEM and
Administrators); the pipes carry a medium integrity label, so the shell does
**not** need to be elevated.

**Release builds check identities both ways.** The daemon disconnects any
client that isn't `ConsolePC.exe` (or `consolepc-shell.exe`) in its own
folder, and the shell ignores pipes not served by `consolepc-daemon.exe` in
its own folder. Installed, that folder is `C:\Program Files\ConsolePC`, which
only admins can change. Debug builds (`cargo run`) skip these checks.

Each message is one JSON object on one line, UTF-8, ending in `\n`. Every
message has a `"type"`. Unknown types are ignored by both sides.

## Events (daemon → shell)

| type | fields | when |
|---|---|---|
| `hello` | `protocol` (1), `mode`, `game` | first message after connecting |
| `state` | `mode`, `game` | the mode or running game changed |
| `nav` | `action` | a button, while ConsolePC (or its keyboard) has the controller |
| `show_home` | `suspended_game` (string or null) | Guide tapped: come to the front |
| `game_ended` | `pid`, `killed` (bool) | tracked game ended: force-closed (`true`) or reported by `game_exited` / the daemon's exit watch (`false`) |
| `controller_connected` | `id`, `name` | on connect, and replayed after `hello` |
| `controller_disconnected` | `id` | |
| `keyboard` | `open` (bool) | desktop mode's keyboard opened or closed (Triangle / Y) |

`mode` is `"shell"`, `"desktop"` or `"in_game"`. `game` is the running
game's title (in front or suspended behind the shell) or `null`.

`action` is one of `up`, `down`, `left`, `right` (D-pad or left stick, with
repeat while held), `confirm` (A / Cross), `back` (B / Circle), `secondary`
(X / Square), `options` (Y / Triangle), `menu` (Start / Options), `tab_left`
(LB / L1), `tab_right` (RB / R1).

While the desktop keyboard is open, `nav` events are for the keyboard; the
shell routes them to its keyboard window.

```json
{"type":"hello","protocol":1,"mode":"shell","game":null}
{"type":"nav","action":"confirm"}
{"type":"state","mode":"in_game","game":"Hades"}
{"type":"keyboard","open":true}
```

## Commands (shell → daemon)

| type | fields | effect |
|---|---|---|
| `game_launched` | `pid`, `title` | the shell started a game; daemon switches to `in_game` and watches the process. Sent again with the new `pid` when a launcher hands over to the real game exe |
| `game_exited` | `pid` | the game's processes ended; daemon returns to `shell` |
| `resume_game` | | back to the suspended game |
| `quit_game` | | force-close the tracked game |
| `enter_desktop` | | desktop mode (only with no game running) |
| `sleep` | | sleep the PC (same as `power` with `sleep`) |
| `power` | `action`: `sleep`, `restart` or `shutdown` | the power menu |
| `set_power_plan` | `guid` | switch power plan (not implemented yet) |
| `type_text` | `text` (≤ 256 chars) | desktop keyboard: type text into the app in front |
| `key_press` | `key` | desktop keyboard: `enter`, `backspace`, `delete`, `space`, `tab`, `escape`, `left`, `right`, `up`, `down`, `home`, `end` |
| `keyboard_close` | | close the desktop keyboard |

```json
{"type":"game_launched","pid":4242,"title":"Hades"}
{"type":"type_text","text":"hello"}
```

`type_text` and `key_press` only work while the desktop keyboard is open.
Invalid or unknown commands are logged by the daemon and ignored.

The daemon runs as admin, so it only treats a process as a game (and so only
ever force-closes it) if the process runs in the user's own sign-in session,
isn't in the Windows folder, and isn't ConsolePC itself. Reports about any
other process are logged and ignored. The shell's UI can only send
`resume_game`, `quit_game`, `enter_desktop` and `power`; game tracking
commands come from the shell's backend, and keyboard commands only from the
keyboard window.

## Controller chords (handled by the daemon in every mode)

| chord | effect |
|---|---|
| Guide tap | `show_home`, mode → `shell` |
| Guide + Start held 2 s | force-close the tracked game |
| Guide + Back | desktop mode on / off (no game running) |

## Window focus

Windows won't let a background app pull its window in front of a full-screen
game, so the daemon does it: whenever the mode becomes `shell` it brings the
shell's window titled "ConsolePC" (found from the pipe's client process) to
the front, and on `resume_game` it brings the game's window to the front.

While the mode is `in_game` or `desktop`, the shell hides its window and
suspends its WebView, so it uses no CPU and little memory. The keyboard window
is separate, so it still works in desktop mode.
