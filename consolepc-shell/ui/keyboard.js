// Desktop mode's keyboard window. It never takes focus: each key is sent to
// the daemon, which types it into whatever app is in front.

(function () {
  "use strict";

  const TAURI = window.__TAURI__;
  const invoke = TAURI ? TAURI.core.invoke : () => Promise.resolve();
  const listen = TAURI ? TAURI.event.listen : () => Promise.resolve();

  function send(kind, value) {
    invoke("keyboard_send", { kind, value }).catch(() => {});
  }

  const kb = new window.ControllerKeyboard(document.getElementById("keyboard"), {
    preview: false,
    hints: [
      ["✕", "Type"],
      ["○", "Delete"],
      ["□", "Space"],
      ["L1 R1", "Move cursor"],
      ["Options", "Enter"],
      ["△", "Close"],
    ],
    onText: (text) => send("text", text),
    onKey: (name) => send("key", name),
    onDone: () => send("close"),
  });

  listen("nav", (e) => kb.nav(e.payload));
  // Start each time on the letters, home row.
  listen("keyboard-open", () => {
    kb.symbols = false;
    kb.shift = false;
    kb.row = 2;
    kb.col = 0;
    kb.render();
  });
})();
