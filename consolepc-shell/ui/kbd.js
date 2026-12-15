// Controller keyboard, shared by search and the desktop keyboard window.
//
// new ControllerKeyboard(root, {
//   preview: true|false,        show what's been typed (search) or not (desktop)
//   placeholder: "Search",
//   onText(text), onKey(name), onDone(),
//   hints: [["✕", "Type"], ...]
// })
// Feed it navigation actions with kb.nav(action).

(function () {
  "use strict";

  const LETTERS = [
    "1234567890".split(""),
    "qwertyuiop".split(""),
    "asdfghjkl'".split(""),
    ["shift", ..."zxcvbnm,.".split("")],
  ];
  const SYMBOLS = [
    "1234567890".split(""),
    "!@#$%^&*()".split(""),
    "-_=+:;\"/?\\".split(""),
    ["shift", ..."<>[]{}|~`".split("")],
  ];
  const BOTTOM = ["symbols", "left", "space", "right", "backspace", "enter"];

  const LABELS = {
    shift: "⇧",
    symbols: "?123",
    letters: "abc",
    space: "Space",
    backspace: "⌫",
    enter: "Enter",
    left: "←",
    right: "→",
  };
  // Relative widths of special keys.
  const WIDTH = { shift: 1.5, symbols: 1.5, space: 5, backspace: 1.5, enter: 2, left: 1, right: 1 };

  class ControllerKeyboard {
    constructor(root, options) {
      this.root = root;
      this.opts = Object.assign({ preview: false, placeholder: "", hints: [] }, options || {});
      this.symbols = false;
      this.shift = false;
      this.row = 1;
      this.col = 0;
      this.value = "";
      this.build();
    }

    rows() {
      const top = this.symbols ? SYMBOLS : LETTERS;
      const bottom = BOTTOM.map((k) => (k === "symbols" && this.symbols ? "letters" : k));
      return [...top, bottom];
    }

    build() {
      this.root.innerHTML = "";
      const wrap = document.createElement("div");
      wrap.className = "kbd";

      this.previewEl = document.createElement("div");
      this.previewEl.className = "kbd-preview";
      this.previewEl.dataset.placeholder = this.opts.placeholder;
      this.previewEl.hidden = !this.opts.preview;
      wrap.appendChild(this.previewEl);

      this.rowsEl = document.createElement("div");
      this.rowsEl.className = "kbd-rows";
      wrap.appendChild(this.rowsEl);

      if (this.opts.hints.length) {
        const hints = document.createElement("div");
        hints.className = "kbd-hints";
        for (const [glyph, label] of this.opts.hints) {
          const h = document.createElement("span");
          h.className = "hint";
          const g = document.createElement("span");
          g.className = "glyph" + (glyph.length > 1 ? " wide" : "");
          g.textContent = glyph;
          h.append(g, document.createTextNode(label));
          hints.appendChild(h);
        }
        wrap.appendChild(hints);
      }

      this.root.appendChild(wrap);
      this.render();
    }

    render() {
      this.rowsEl.innerHTML = "";
      const rows = this.rows();
      this.row = Math.min(this.row, rows.length - 1);
      this.col = Math.min(this.col, rows[this.row].length - 1);
      rows.forEach((keys, r) => {
        const rowEl = document.createElement("div");
        rowEl.className = "kbd-row";
        keys.forEach((key, c) => {
          const k = document.createElement("div");
          const special = key.length > 1;
          k.className = "kbd-key" + (special ? " special" : "");
          if (key === "shift" && this.shift) k.classList.add("active");
          if (r === this.row && c === this.col) k.classList.add("selected");
          k.style.flexGrow = String(WIDTH[key] || 1);
          k.textContent = special ? LABELS[key] || key : this.shift ? key.toUpperCase() : key;
          rowEl.appendChild(k);
        });
        this.rowsEl.appendChild(rowEl);
      });
      this.previewEl.textContent = this.value;
    }

    setValue(text) {
      this.value = text || "";
      this.render();
    }

    // Move vertically to the key under the same horizontal position.
    moveRow(delta) {
      const rows = this.rows();
      const centre = this.keyCentre(rows[this.row], this.col);
      const target = (this.row + delta + rows.length) % rows.length;
      let best = 0;
      let bestDist = Infinity;
      rows[target].forEach((_, c) => {
        const d = Math.abs(this.keyCentre(rows[target], c) - centre);
        if (d < bestDist) {
          bestDist = d;
          best = c;
        }
      });
      this.row = target;
      this.col = best;
    }

    keyCentre(keys, index) {
      const widths = keys.map((k) => WIDTH[k] || 1);
      const total = widths.reduce((a, b) => a + b, 0);
      let before = 0;
      for (let i = 0; i < index; i++) before += widths[i];
      return (before + widths[index] / 2) / total;
    }

    press() {
      const key = this.rows()[this.row][this.col];
      switch (key) {
        case "shift":
          this.shift = !this.shift;
          break;
        case "symbols":
          this.symbols = true;
          break;
        case "letters":
          this.symbols = false;
          break;
        case "space":
          this.type(" ");
          break;
        case "backspace":
        case "enter":
        case "left":
        case "right":
          this.key(key);
          break;
        default: {
          const ch = this.shift ? key.toUpperCase() : key;
          this.type(ch);
          if (this.shift) this.shift = false;
        }
      }
      this.render();
    }

    type(text) {
      this.value += text;
      if (this.opts.onText) this.opts.onText(text);
    }

    key(name) {
      if (name === "backspace") this.value = this.value.slice(0, -1);
      if (this.opts.onKey) this.opts.onKey(name);
    }

    nav(action) {
      const rows = this.rows();
      switch (action) {
        case "up":
          this.moveRow(-1);
          break;
        case "down":
          this.moveRow(1);
          break;
        case "left":
          this.col = (this.col - 1 + rows[this.row].length) % rows[this.row].length;
          break;
        case "right":
          this.col = (this.col + 1) % rows[this.row].length;
          break;
        case "confirm":
          this.press();
          return;
        case "back":
          this.key("backspace");
          break;
        case "secondary":
          this.type(" ");
          break;
        case "tab_left":
          this.key("left");
          break;
        case "tab_right":
          this.key("right");
          break;
        case "menu":
          this.key("enter");
          break;
        case "options":
          if (this.opts.onDone) this.opts.onDone();
          return;
        default:
          return;
      }
      this.render();
    }
  }

  window.ControllerKeyboard = ControllerKeyboard;
})();
