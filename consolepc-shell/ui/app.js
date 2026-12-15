// ConsolePC home screen.
//
// Navigation arrives as "nav" events from the controller daemon (via the
// backend). Arrow keys, Enter and Escape also work, for testing at a desk.
// Opened in a normal browser (no Tauri), it runs on sample data so the layout
// can be checked without Windows.

(function () {
  "use strict";

  const TAURI = window.__TAURI__;
  const invoke = TAURI ? TAURI.core.invoke : mockInvoke;
  const listen = TAURI ? TAURI.event.listen : () => Promise.resolve(() => {});
  const art = (path) => (TAURI ? `http://steamart.localhost/${path}` : "");

  const ACCENTS = [
    ["tide", "Tide"],
    ["ember", "Ember"],
    ["moss", "Moss"],
    ["orchid", "Orchid"],
    ["gold", "Gold"],
    ["frost", "Frost"],
  ];
  const BACKGROUNDS = [
    ["screenshots", "Screenshots"],
    ["art", "Game art"],
    ["plain", "Plain"],
  ];

  const $ = (id) => document.getElementById(id);

  const ui = {
    games: [],
    visible: [],
    sel: 0,
    zone: "games", // "search" | "games" | "actions"
    actionSel: 0,
    query: "",
    status: { connected: false, mode: "shell", game: null, playing_id: null, controllers: [] },
    settings: { accent: "tide", background: "screenshots", show_ubisoft: true, steamgriddb_key: "", favourites: [] },
    overlay: null, // "settings" | "dialog" | "keyboard" | "launching"
    settingsSel: 0,
    dialog: null,
    keyboard: null,
    shotCounts: {},
    build: null,
  };

  // ---------------------------------------------------------------------
  // Start-up
  // ---------------------------------------------------------------------

  async function start() {
    tickClock();
    setInterval(tickClock, 15000);

    try {
      ui.settings = await invoke("get_settings");
      ui.build = await invoke("current_build");
    } catch (_) {}
    applySettings();

    await Promise.all([loadLibrary(), refreshStatus()]);

    listen("nav", (e) => onNav(e.payload));
    listen("daemon", (e) => onDaemon(e.payload));
    listen("launch", (e) => onLaunch(e.payload));
    listen("link", () => refreshStatus());
    listen("resync", () => {
      refreshStatus();
      loadLibrary();
    });

    document.addEventListener("keydown", onKey);
  }

  async function loadLibrary() {
    try {
      ui.games = await invoke("get_library");
    } catch (e) {
      ui.games = [];
      toast(String(e));
    }
    const current = ui.visible[ui.sel] && ui.visible[ui.sel].id;
    filter();
    const again = ui.visible.findIndex((g) => g.id === current);
    if (again >= 0) ui.sel = again;
    renderAll();
  }

  async function refreshStatus() {
    try {
      ui.status = await invoke("get_status");
    } catch (_) {}
    // A playing game sits first on the shelf.
    filter();
    renderAll();
  }

  function filter() {
    const q = ui.query.trim().toLowerCase();
    let list = q ? ui.games.filter((g) => g.title.toLowerCase().includes(q)) : ui.games.slice();
    if (!q) {
      // Favourites first (in the order they were added), then the playing game in front of everything.
      const favs = ui.settings.favourites || [];
      const rank = (g) => {
        const i = favs.indexOf(g.id);
        return i < 0 ? Infinity : i;
      };
      list = list.map((g, i) => [g, i]).sort((a, b) => rank(a[0]) - rank(b[0]) || a[1] - b[1]).map((x) => x[0]);
      const playing = ui.status.playing_id;
      const i = playing ? list.findIndex((g) => g.id === playing) : -1;
      if (i > 0) list.unshift(list.splice(i, 1)[0]);
    }
    ui.visible = list;
    ui.sel = Math.max(0, Math.min(ui.sel, list.length - 1));
  }

  // ---------------------------------------------------------------------
  // Rendering
  // ---------------------------------------------------------------------

  function renderAll() {
    renderStatus();
    renderSearch();
    renderShelf();
    renderFeature();
    renderActions();
    renderHints();
  }

  function tickClock() {
    $("clock").textContent = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  }

  function chip(text, warn) {
    const c = document.createElement("span");
    c.className = "chip" + (warn ? " warn" : "");
    const dot = document.createElement("span");
    dot.className = "dot";
    c.append(dot, document.createTextNode(text));
    return c;
  }

  function renderStatus() {
    const el = $("status");
    el.innerHTML = "";
    if (!ui.status.connected) {
      el.appendChild(chip("Controller service isn't running", true));
      return;
    }
    const pads = ui.status.controllers || [];
    el.appendChild(chip(pads.length ? shortPadName(pads[0]) : "No controller", !pads.length));
  }

  function shortPadName(name) {
    return name.replace(/ Wireless Controller$/i, "").replace(/^Xbox (Series X|One) Controller$/i, "Xbox controller");
  }

  function renderSearch() {
    const box = $("search");
    box.classList.toggle("focused", ui.zone === "search" && !ui.overlay);
    box.classList.toggle("has-query", !!ui.query);
    $("search-text").textContent = ui.query || "Search your games";
  }

  function renderShelf() {
    const shelf = $("shelf");
    shelf.innerHTML = "";
    shelf.classList.toggle("focused", ui.zone === "games" && !ui.overlay);

    if (!ui.visible.length) {
      const li = document.createElement("li");
      li.className = "empty";
      li.textContent = ui.query
        ? `No games match "${ui.query}". Press Circle to clear the search.`
        : "No games found. Install a game with Steam or Ubisoft Connect and it'll show up here.";
      shelf.appendChild(li);
      shelf.style.transform = "";
      return;
    }

    ui.visible.forEach((g, i) => {
      const li = document.createElement("li");
      li.className = "tile" + (i === ui.sel ? " selected" : "");
      const playing = g.id === ui.status.playing_id;

      const img = document.createElement("img");
      img.alt = "";
      img.loading = "lazy";
      img.decoding = "async";
      img.addEventListener("error", () => {
        img.remove();
        li.classList.add("no-art");
        name.hidden = false;
      });
      img.addEventListener("load", () => {
        name.hidden = true;
      });
      const src = art(`${g.source}/${g.native_id}/portrait`);
      if (src) img.src = src;
      else setTimeout(() => img.dispatchEvent(new Event("error")));

      const name = document.createElement("div");
      name.className = "tile-name";
      name.textContent = g.title;
      name.hidden = true;

      li.append(img, name);
      if (g.source === "ubisoft") {
        const s = document.createElement("span");
        s.className = "source";
        s.textContent = "Ubisoft";
        li.appendChild(s);
      }
      if (playing || isFavourite(g)) {
        const b = document.createElement("span");
        b.className = "badge" + (playing ? "" : " fav");
        b.textContent = playing ? "Playing" : "★";
        if (!playing) b.title = "Favourite";
        li.appendChild(b);
      }
      shelf.appendChild(li);
    });
    positionShelf();
  }

  function positionShelf() {
    const shelf = $("shelf");
    const first = shelf.querySelector(".tile");
    if (!first) return;
    const gap = parseFloat(getComputedStyle(shelf).columnGap || getComputedStyle(shelf).gap) || 0;
    const step = first.offsetWidth + gap;
    // Keep one tile visible to the left of the selection.
    const offset = Math.max(0, ui.sel - 1) * step;
    shelf.style.transform = `translateX(${-offset}px)`;
  }

  function isFavourite(g) {
    return (ui.settings.favourites || []).includes(g.id);
  }

  function selectedGame() {
    return ui.visible[ui.sel] || null;
  }

  function playedText(unix) {
    if (!unix) return null;
    const days = Math.floor((Date.now() / 1000 - unix) / 86400);
    if (days <= 0) return "Played today";
    if (days === 1) return "Played yesterday";
    if (days < 30) return `Played ${days} days ago`;
    const months = Math.round(days / 30);
    if (months < 12) return `Played ${months} month${months > 1 ? "s" : ""} ago`;
    return "Played over a year ago";
  }

  let featureFor = null;
  function renderFeature() {
    const g = selectedGame();
    const title = $("feature-title");
    const logo = $("feature-logo");
    const meta = $("feature-meta");
    if (!g) {
      title.textContent = "";
      logo.hidden = true;
      meta.innerHTML = "";
      setBackdrop(null);
      featureFor = null;
      return;
    }

    meta.innerHTML = "";
    const tags = [];
    if (g.id === ui.status.playing_id) tags.push(["Playing", "playing"]);
    if (isFavourite(g)) tags.push(["★ Favourite", ""]);
    tags.push([g.source === "steam" ? "Steam" : "Ubisoft Connect", ""]);
    const played = playedText(g.last_played);
    if (played) tags.push([played, ""]);
    for (const [text, cls] of tags) {
      const t = document.createElement("span");
      t.className = "tag" + (cls ? " " + cls : "");
      t.textContent = text;
      meta.appendChild(t);
    }

    if (featureFor === g.id) return;
    featureFor = g.id;

    title.textContent = g.title;
    title.className = "feature-title" + (g.title.length > 28 ? " small" : "");
    logo.hidden = true;
    logo.onload = () => {
      if (featureFor !== g.id) return;
      logo.hidden = false;
      title.classList.add("sr");
    };
    logo.onerror = () => {
      logo.hidden = true;
    };
    logo.removeAttribute("src");
    if (g.source === "steam" && art("x")) logo.src = art(`steam/${g.native_id}/logo`);

    setBackdrop(g);
  }

  function renderActions() {
    const nav = $("actions");
    nav.innerHTML = "";
    nav.classList.toggle("focused", ui.zone === "actions" && !ui.overlay);
    const list = actionList();
    ui.actionSel = Math.min(ui.actionSel, list.length - 1);
    list.forEach((a, i) => {
      const b = document.createElement("div");
      b.className = "action" + (a.danger ? " danger" : "") + (i === ui.actionSel ? " selected" : "");
      b.textContent = a.label;
      nav.appendChild(b);
    });
  }

  function actionList() {
    const list = [];
    if (ui.status.game) {
      list.push({ label: `Resume ${ui.status.game}`, run: () => command("resume_game") });
      list.push({ label: "Quit game", danger: true, run: confirmQuit });
    }
    list.push({ label: "Desktop mode", run: enterDesktop });
    list.push({ label: "Settings", run: openSettings });
    list.push({ label: "Power", run: openPower });
    return list;
  }

  function hint(glyph, label) {
    const h = document.createElement("span");
    h.className = "hint";
    const g = document.createElement("span");
    g.className = "glyph" + (glyph.length > 1 ? " wide" : "");
    g.textContent = glyph;
    h.append(g, document.createTextNode(label));
    return h;
  }

  function renderHints() {
    const el = $("hints");
    el.innerHTML = "";
    let hints = [];
    if (ui.overlay === "settings") hints = [["◀▶", "Change"], ["✕", "Select"], ["○", "Close"]];
    else if (ui.overlay === "dialog") hints = [["✕", "Select"], ["○", "Cancel"]];
    else if (ui.overlay === "keyboard" || ui.overlay === "launching") hints = [];
    else if (ui.zone === "search") hints = [["✕", "Type"], ["○", ui.query ? "Clear" : "Back"]];
    else if (ui.zone === "actions") hints = [["✕", "Select"], ["Options", "Settings"]];
    else {
      const g = selectedGame();
      const playing = g && g.id === ui.status.playing_id;
      if (g) hints.push(["✕", playing ? "Resume" : "Play"], ["△", isFavourite(g) ? "Unfavourite" : "Favourite"]);
      hints.push(["Options", "Settings"], ["L1 R1", "Jump"]);
    }
    for (const [glyph, label] of hints) el.appendChild(hint(glyph, label));
  }

  // ---------------------------------------------------------------------
  // Backdrop
  // ---------------------------------------------------------------------

  let backdropToken = 0;
  let backdropTimer = null;
  let cycleTimer = null;
  let frontLayer = "a";

  function setBackdrop(game) {
    const token = ++backdropToken;
    clearTimeout(backdropTimer);
    clearInterval(cycleTimer);
    if (!game || ui.settings.background === "plain" || !art("x")) {
      showLayer(null);
      return;
    }
    backdropTimer = setTimeout(async () => {
      const heroPath = `${game.source}/${game.native_id}/hero`;
      let shots = 0;
      if (game.source === "steam" && ui.settings.background === "screenshots") {
        if (!(game.native_id in ui.shotCounts)) {
          try {
            ui.shotCounts[game.native_id] = await invoke("screenshot_count", { appid: game.native_id });
          } catch (_) {
            ui.shotCounts[game.native_id] = 0;
          }
        }
        shots = ui.shotCounts[game.native_id];
      }
      if (token !== backdropToken) return;
      if (shots > 0) {
        let n = 0;
        const next = () => loadInto(art(`shot/${game.native_id}/${n++ % shots}`), token, art(heroPath));
        next();
        cycleTimer = setInterval(next, 9000);
      } else {
        loadInto(art(heroPath), token, null);
      }
    }, 350);
  }

  function loadInto(url, token, fallback) {
    const img = new Image();
    img.onload = () => {
      if (token === backdropToken) showLayer(url);
    };
    img.onerror = () => {
      if (token === backdropToken && fallback) loadInto(fallback, token, null);
    };
    img.src = url;
  }

  function showLayer(url) {
    const back = frontLayer === "a" ? "b" : "a";
    const front = $("backdrop-" + frontLayer);
    const next = $("backdrop-" + back);
    if (!url) {
      front.classList.remove("shown");
      next.classList.remove("shown");
      return;
    }
    next.style.backgroundImage = `url("${url}")`;
    next.classList.add("shown");
    front.classList.remove("shown");
    frontLayer = back;
  }

  // ---------------------------------------------------------------------
  // Settings, dialogs, keyboard
  // ---------------------------------------------------------------------

  function applySettings() {
    document.body.dataset.accent = ui.settings.accent;
    document.body.classList.toggle("plain", ui.settings.background === "plain");
  }

  function settingsRows() {
    const s = ui.settings;
    const accent = ACCENTS.find((a) => a[0] === s.accent) || ACCENTS[0];
    const bg = BACKGROUNDS.find((b) => b[0] === s.background) || BACKGROUNDS[0];
    return [
      { label: "Accent colour", value: accent[1], swatch: true, cycle: (d) => cycle(ACCENTS, "accent", d) },
      { label: "Background", value: bg[1], cycle: (d) => cycle(BACKGROUNDS, "background", d) },
      {
        label: "Show Ubisoft Connect games",
        value: s.show_ubisoft ? "On" : "Off",
        cycle: () => {
          s.show_ubisoft = !s.show_ubisoft;
        },
      },
      {
        label: "SteamGridDB key (Ubisoft artwork)",
        value: s.steamgriddb_key ? "Set" : "Not set",
        confirm: () =>
          openKeyboard({
            initial: s.steamgriddb_key,
            placeholder: "Paste or type your SteamGridDB API key",
            onChange: (v) => {
              s.steamgriddb_key = v;
            },
            onClose: () => {
              ui.overlay = "settings";
              renderSettings();
            },
          }),
      },
      { label: "Reload game library", value: "", confirm: () => loadLibrary().then(() => toast("Library reloaded.")) },
      { label: "Check for updates", value: ui.build ? `Build ${ui.build}` : "Local build", confirm: checkForUpdates },
      { label: "Exit ConsolePC", value: "", confirm: confirmExit },
    ];
  }

  function cycle(options, key, dir) {
    const i = options.findIndex((o) => o[0] === ui.settings[key]);
    ui.settings[key] = options[(i + dir + options.length) % options.length][0];
    applySettings();
  }

  function openSettings() {
    ui.overlay = "settings";
    ui.settingsSel = 0;
    $("settings").hidden = false;
    renderSettings();
    renderAll();
  }

  function renderSettings() {
    const list = $("settings-list");
    list.innerHTML = "";
    settingsRows().forEach((row, i) => {
      const li = document.createElement("li");
      li.className = "setting" + (i === ui.settingsSel ? " selected" : "");
      const label = document.createElement("span");
      label.textContent = row.label;
      const value = document.createElement("span");
      value.className = "value";
      if (row.swatch) {
        const sw = document.createElement("span");
        sw.className = "swatch";
        value.appendChild(sw);
      }
      if (row.value) value.appendChild(document.createTextNode(row.value));
      if (row.cycle) {
        const arrows = document.createElement("span");
        arrows.className = "arrows";
        arrows.textContent = "◀ ▶";
        value.appendChild(arrows);
      }
      li.append(label, value);
      list.appendChild(li);
    });
  }

  async function closeSettings() {
    try {
      ui.settings = await invoke("save_settings", { settings: ui.settings });
    } catch (e) {
      toast("Couldn't save settings: " + e);
    }
    applySettings();
    $("settings").hidden = true;
    ui.overlay = null;
    featureFor = null;
    await loadLibrary();
    renderAll();
  }

  function settingsNav(action) {
    const rows = settingsRows();
    const row = rows[ui.settingsSel];
    switch (action) {
      case "up":
        ui.settingsSel = (ui.settingsSel - 1 + rows.length) % rows.length;
        break;
      case "down":
        ui.settingsSel = (ui.settingsSel + 1) % rows.length;
        break;
      case "left":
      case "right":
        if (row.cycle) row.cycle(action === "left" ? -1 : 1);
        break;
      case "confirm":
        if (row.confirm) row.confirm();
        else if (row.cycle) row.cycle(1);
        break;
      case "back":
      case "options":
      case "menu":
        closeSettings();
        return;
    }
    if (ui.overlay === "settings") renderSettings();
  }

  function openDialog(title, body, buttons) {
    ui.dialog = { buttons, sel: 0, previous: ui.overlay };
    ui.overlay = "dialog";
    $("dialog-title").textContent = title;
    $("dialog-body").textContent = body;
    $("dialog").hidden = false;
    renderDialog();
    renderHints();
  }

  function renderDialog() {
    const el = $("dialog-buttons");
    el.innerHTML = "";
    ui.dialog.buttons.forEach((b, i) => {
      const d = document.createElement("div");
      d.className = "action" + (b.danger ? " danger" : "") + (i === ui.dialog.sel ? " selected" : "");
      d.textContent = b.label;
      el.appendChild(d);
    });
  }

  function closeDialog() {
    const previous = ui.dialog ? ui.dialog.previous : null;
    $("dialog").hidden = true;
    ui.dialog = null;
    ui.overlay = previous;
    renderAll();
  }

  function dialogNav(action) {
    const d = ui.dialog;
    if (action === "left") d.sel = (d.sel - 1 + d.buttons.length) % d.buttons.length;
    else if (action === "right") d.sel = (d.sel + 1) % d.buttons.length;
    else if (action === "confirm") {
      const b = d.buttons[d.sel];
      closeDialog();
      if (b.run) b.run();
      return;
    } else if (action === "back") {
      closeDialog();
      return;
    }
    renderDialog();
  }

  function confirmQuit() {
    const name = ui.status.game || "the game";
    openDialog(`Quit ${name}?`, "Anything you haven't saved will be lost.", [
      { label: "Keep playing" },
      { label: "Quit game", danger: true, run: () => command("quit_game") },
    ]);
  }

  async function toggleFavourite(game) {
    const was = isFavourite(game);
    try {
      ui.settings.favourites = await invoke("toggle_favourite", { id: game.id });
    } catch (e) {
      toast(String(e));
      return;
    }
    toast(was ? `Removed ${game.title} from favourites.` : `Added ${game.title} to favourites.`);
    filter();
    // Stay on the same game after it moves.
    const i = ui.visible.findIndex((g) => g.id === game.id);
    if (i >= 0) ui.sel = i;
    renderAll();
  }

  function openPower() {
    const power = (action) => () =>
      invoke("power", { action }).catch((e) => toast(String(e)));
    const running = ui.status.game ? ` ${ui.status.game} is still running and will lose unsaved progress.` : "";
    openDialog("Power", `Choose what the PC should do.${running}`, [
      { label: "Cancel" },
      { label: "Sleep", run: power("sleep") },
      { label: "Restart", danger: true, run: power("restart") },
      { label: "Shut down", danger: true, run: power("shutdown") },
    ]);
  }

  async function checkForUpdates() {
    toast("Checking for updates…");
    let info;
    try {
      info = await invoke("check_update");
    } catch (e) {
      toast(String(e));
      return;
    }
    if (!info.available) {
      toast(`You're up to date (build ${info.current}).`);
      return;
    }
    const have = info.current ? `You have build ${info.current}.` : "This is a build made on the PC itself.";
    openDialog(`Build ${info.latest} is available`, `${have} Updating closes ConsolePC for a moment. Windows will ask for permission: approve it with a mouse, because Windows doesn't accept a controller there.`, [
      { label: "Not now" },
      {
        label: "Update",
        run: () => {
          toast("Downloading the update…");
          invoke("install_update")
            .then(() => toast("Installing. ConsolePC will reopen by itself."))
            .catch((e) => toast(String(e)));
        },
      },
    ]);
  }

  function confirmExit() {
    openDialog("Exit ConsolePC?", "Open it again from the Start menu. The controller service keeps running.", [
      { label: "Cancel" },
      { label: "Exit", danger: true, run: () => invoke("exit_app") },
    ]);
  }

  function openKeyboard({ initial, placeholder, onChange, onClose }) {
    const dock = $("search-kbd");
    dock.hidden = false;
    const previous = ui.overlay;
    ui.overlay = "keyboard";
    let value = initial || "";
    const done = () => {
      dock.hidden = true;
      ui.keyboard = null;
      ui.overlay = previous === "keyboard" ? null : previous;
      if (onClose) onClose(value);
      renderAll();
    };
    ui.keyboard = {
      close: done,
      kb: new window.ControllerKeyboard(dock, {
        preview: true,
        placeholder,
        hints: [
          ["✕", "Type"],
          ["○", "Delete"],
          ["□", "Space"],
          ["△", "Done"],
        ],
        onText: (t) => {
          value += t;
          onChange(value);
        },
        onKey: (name) => {
          if (name === "backspace") {
            value = value.slice(0, -1);
            onChange(value);
          } else if (name === "enter") done();
        },
        onDone: done,
      }),
    };
    ui.keyboard.kb.setValue(value);
    renderAll();
  }

  function openSearchKeyboard() {
    openKeyboard({
      initial: ui.query,
      placeholder: "Search your games",
      onChange: (v) => {
        ui.query = v;
        ui.sel = 0;
        featureFor = null;
        filter();
        renderSearch();
        renderShelf();
        renderFeature();
      },
      onClose: () => {
        ui.zone = ui.visible.length ? "games" : "search";
      },
    });
  }

  // ---------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------

  async function command(name) {
    try {
      await invoke("ui_command", { command: name });
    } catch (e) {
      toast(String(e));
    }
  }

  function enterDesktop() {
    if (ui.status.game) {
      toast(`Quit ${ui.status.game} before switching to desktop mode.`);
      return;
    }
    command("enter_desktop");
  }

  async function play(game) {
    if (game.id === ui.status.playing_id) {
      command("resume_game");
      return;
    }
    try {
      await invoke("launch_game", { id: game.id });
    } catch (e) {
      toast(String(e));
    }
  }

  function showLaunching(text) {
    $("launching-text").textContent = text;
    $("launching").hidden = false;
    ui.overlay = "launching";
    renderHints();
  }

  function hideLaunching() {
    if (ui.overlay !== "launching") return;
    $("launching").hidden = true;
    ui.overlay = null;
    renderAll();
  }

  function onLaunch(p) {
    switch (p.status) {
      case "starting":
        showLaunching(`Starting ${p.title}…`);
        break;
      case "running":
        hideLaunching();
        refreshStatus();
        break;
      case "failed":
        hideLaunching();
        toast(`${p.title} didn't start. Check Steam or Ubisoft Connect on the desktop (PS + Create).`);
        refreshStatus();
        break;
      case "untracked":
        hideLaunching();
        toast(`Started ${p.title}. ConsolePC can't follow this game, so press PS to come back.`);
        break;
      case "ended":
        refreshStatus();
        loadLibrary();
        break;
    }
  }

  function onDaemon(msg) {
    switch (msg.type) {
      case "show_home":
        hideLaunching();
        refreshStatus();
        break;
      case "game_ended":
        if (msg.killed) toast("Game closed.");
        refreshStatus();
        loadLibrary();
        break;
      case "hello":
      case "state":
      case "controller_connected":
      case "controller_disconnected":
        refreshStatus();
        break;
    }
  }

  // ---------------------------------------------------------------------
  // Navigation
  // ---------------------------------------------------------------------

  function onNav(action) {
    if (ui.overlay === "keyboard" && ui.keyboard) {
      if (action === "back" && !ui.keyboard.kb.value) {
        ui.keyboard.close();
        return;
      }
      ui.keyboard.kb.nav(action);
      return;
    }
    if (ui.overlay === "dialog") return dialogNav(action);
    if (ui.overlay === "settings") return settingsNav(action);
    if (ui.overlay === "launching") {
      if (action === "back") hideLaunching();
      return;
    }

    if (action === "menu") {
      openSettings();
      return;
    }
    if (action === "options") {
      if (ui.zone === "games" && selectedGame()) toggleFavourite(selectedGame());
      else openSettings();
      return;
    }

    switch (ui.zone) {
      case "search":
        if (action === "down") ui.zone = "games";
        else if (action === "confirm") return openSearchKeyboard();
        else if (action === "back" && ui.query) {
          ui.query = "";
          featureFor = null;
          filter();
        } else if (action === "back") ui.zone = "games";
        break;

      case "games": {
        const n = ui.visible.length;
        if (action === "left" && ui.sel > 0) ui.sel--;
        else if (action === "right" && ui.sel < n - 1) ui.sel++;
        else if (action === "tab_left") ui.sel = Math.max(0, ui.sel - 5);
        else if (action === "tab_right") ui.sel = Math.min(n - 1, ui.sel + 5);
        else if (action === "up") ui.zone = "search";
        else if (action === "down") ui.zone = "actions";
        else if (action === "back" && ui.query) {
          ui.query = "";
          featureFor = null;
          filter();
        } else if (action === "confirm" && selectedGame()) {
          play(selectedGame());
          return;
        }
        break;
      }

      case "actions": {
        const list = actionList();
        if (action === "left") ui.actionSel = Math.max(0, ui.actionSel - 1);
        else if (action === "right") ui.actionSel = Math.min(list.length - 1, ui.actionSel + 1);
        else if (action === "up" || action === "back") ui.zone = "games";
        else if (action === "confirm") {
          list[ui.actionSel].run();
          return;
        }
        break;
      }
    }
    renderAll();
  }

  const KEYS = {
    ArrowUp: "up",
    ArrowDown: "down",
    ArrowLeft: "left",
    ArrowRight: "right",
    Enter: "confirm",
    Escape: "back",
    Backspace: "back",
    PageUp: "tab_left",
    PageDown: "tab_right",
    F2: "options",
    Insert: "secondary",
  };

  function onKey(e) {
    const action = KEYS[e.key];
    if (!action) return;
    e.preventDefault();
    onNav(action);
  }

  // ---------------------------------------------------------------------

  let toastTimer = null;
  function toast(text) {
    const t = $("toast");
    t.textContent = text;
    t.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      t.hidden = true;
    }, 5000);
  }

  window.addEventListener("resize", positionShelf);

  // Sample data for opening the page in a normal browser.
  function mockInvoke(cmd, args) {
    const games = [
      ["steam", "1145360", "Hades", 1765700000],
      ["steam", "1091500", "Cyberpunk 2077", 1765000000],
      ["ubisoft", "4923", "Assassin's Creed Valhalla", 0],
      ["steam", "620", "Portal 2", 1700000000],
      ["steam", "292030", "The Witcher 3: Wild Hunt", 1690000000],
      ["steam", "1245620", "Elden Ring", 1680000000],
      ["steam", "367520", "Hollow Knight", 0],
      ["steam", "413150", "Stardew Valley", 0],
    ].map(([source, native_id, title, last_played]) => ({
      id: `${source}:${native_id}`,
      source,
      native_id,
      title,
      last_played,
    }));
    switch (cmd) {
      case "get_library":
        return Promise.resolve(games);
      case "get_status":
        return Promise.resolve({
          connected: true,
          mode: "shell",
          game: null,
          playing_id: null,
          controllers: ["DualSense Wireless Controller"],
          keyboard_open: false,
        });
      case "get_settings":
        return Promise.resolve(ui.settings);
      case "save_settings":
        return Promise.resolve(args.settings);
      case "screenshot_count":
        return Promise.resolve(0);
      case "current_build":
        return Promise.resolve(7);
      case "check_update":
        return Promise.resolve({ current: 7, latest: 9, version: "0.2.0-build.9", available: true });
      case "toggle_favourite": {
        const f = ui.settings.favourites || [];
        const i = f.indexOf(args.id);
        return Promise.resolve(i >= 0 ? f.filter((x) => x !== args.id) : [...f, args.id]);
      }
      default:
        return Promise.resolve(null);
    }
  }

  start();
})();
