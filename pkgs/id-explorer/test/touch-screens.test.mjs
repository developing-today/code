import assert from "node:assert/strict";
import { test } from "node:test";
import { edges, message, numbers, plain, repeats, spotIndex, spotName } from "../player/touch/parts.mjs";
import { screens } from "../player/touch/screens.mjs";
import { createTouch, edgeAt, flowText, itemCommands, tileAt, touchBoards, touchItems, touchScreen, usesTouchScreen } from "../player/touch/view.mjs";

const box = { left: 100, top: 50, width: 240, height: 120 };

test("a tap finds the square under it, and nothing outside the board", () => {
  const board = { rows: ["....", "...."] };
  assert.deepEqual(tileAt(board, box, 101, 51), [0, 0]);
  assert.deepEqual(tileAt(board, box, 339, 169), [3, 1]);
  assert.equal(tileAt(board, box, 341, 60), null);
  assert.equal(tileAt(board, box, 99, 60), null);
});

test("a tap near an edge picks that edge, and the middle of a square picks none", () => {
  const square = { left: 0, top: 0, width: 570, height: 570 }; // 5 squares and a margin of 0.35: 100 pixels each.
  assert.deepEqual(edgeAt(5, square, 35 + 150, 35 + 205), ["h", 2, 1]);
  assert.deepEqual(edgeAt(5, square, 35 + 95, 35 + 250), ["v", 2, 1]);
  assert.deepEqual(edgeAt(5, square, 35 + 250, 10), ["h", 0, 2]);
  assert.equal(edgeAt(5, square, 35 + 150, 35 + 150), null);
});

test("squares are named by row letter and column number", () => {
  assert.equal(spotName(7, 6), "B2");
  assert.equal(spotIndex("b2", 6), 7);
  for (let i = 0; i < 36; i++) assert.equal(spotIndex(spotName(i, 6), 6), i);
});

test("a cage is outlined where its neighbours belong to another", () => {
  const cages = [0, 0, 1, 1];
  assert.equal(edges(0, 2, cages), "tbl");
  assert.equal(edges(1, 2, cages), "trb");
});

test("equal numbers in a row or column are marked", () => {
  assert.deepEqual(repeats(["1", "1", "", "2"], 2), [true, true, false, false]);
  assert.deepEqual(repeats(["1", "", "", "1"], 2), [false, false, false, false]);
});

test("a number goes to the chosen square, as a note when notes are on", () => {
  const squares = [{ value: "" }, { value: "2" }, { value: "3", fixed: true }, { value: "" }];
  const board = state => numbers({ state, n: 2, squares, place: (i, d) => `set ${i} ${d}`, note: (i, d) => `note ${i} ${d}`, erase: i => `clear ${i}` });
  const digits = state => board(state).groups[0].items;
  assert.ok(digits({}).every(item => item.off), "no square is chosen yet");
  assert.equal(digits({ at: 0 })[1].do, "set 0 2");
  assert.equal(digits({ at: 0, marks: true })[1].do, "note 0 2");
  assert.ok(digits({ at: 1, marks: true })[1].off, "a filled square takes no notes");
  assert.ok(digits({ at: 2 })[1].off, "a given square cannot be chosen");
  assert.equal(board({}).cells.items[2].do, undefined);
});

test("a guest's message loses its typing instructions", () => {
  assert.equal(plain("Drew 6m. Discard with 'discard <n>' or 'discard <code>'."), "Drew 6m.");
  assert.equal(plain("Gen 1 ascends! Move n/s/e/w, attack/a, guard/g, help."), "Gen 1 ascends!");
  assert.equal(plain("You can't dig here. It's too hard."), "You can't dig here. It's too hard.");
  assert.equal(message("HEADER\n> The gate opens\nslowly.\nCmd: go | look"), "The gate opens slowly.");
  assert.equal(message("nothing said"), "");
});

test("text keeps its tables and rejoins sentences that were wrapped", () => {
  const blocks = flowText("--- BAG (1/12) ---\nThe keykeeper saw Orin carrying the archive key when the\nalarm sounded.\n\nOre 9 | Wood 6\n+----+\n| ab |");
  assert.deepEqual(blocks[0], { kind: "title", text: "BAG (1/12)" });
  assert.equal(blocks[1].text, "The keykeeper saw Orin carrying the archive key when the alarm sounded.");
  assert.deepEqual(blocks.find(block => block.kind === "facts").parts, ["Ore 9", "Wood 6"]);
});

test("KenKen: choose a square, press a number", () => {
  const records = { cages: ["A1 A2: 3+", "B1 B2: 1-"], values: "0".repeat(36), notes: Array(36).fill(""), won: false, filled: 0, conflicts: 0, history_length: 0 };
  const open = touchScreen("kenken", records, "", {});
  assert.equal(open.cells.items.length, 36);
  assert.equal(open.cells.items[0].sub, "3+");
  assert.deepEqual(open.cells.items[7].do, { at: 7 });
  const chosen = touchScreen("kenken", records, "", { at: 7 });
  assert.equal(chosen.groups[0].items[4].do, "b2 5");
});

test("Slitherlink: an edge goes from open to line to cross and back", () => {
  const records = { size: 2, clues: ["..", ".."], h_edges: ["#.", "..", ".."], v_edges: ["x..", "..."], won: false, moves: 1 };
  const [board] = touchBoards(touchScreen("slitherlink", records, "", {}));
  assert.equal(board.tap("h", 1, 1), "line h 2 2");
  assert.equal(board.tap("h", 0, 0), "cross h 1 1");
  assert.equal(board.tap("v", 0, 0), "clear v 1 1");
});

test("Missile Command: a tap on the sky moves the crosshair there and fires", () => {
  const rows = Array.from({ length: 14 }, (_, y) => y === 6 ? ".".repeat(12) + "+" + ".".repeat(12) : ".".repeat(25));
  const records = { board: rows, phase: "in_progress", wave: 1, cities: [true], silos: [true, true, true], ammo: [1, 1, 1], score: 0 };
  const [board] = touchBoards(touchScreen("missile-command", records, "a\nb\nc", {}));
  assert.deepEqual(board.tap(14, 5), ["d", "d", "w", "f"]);
});

test("every touch screen belongs to an app that is still in the catalog", async () => {
  const { readFile } = await import("node:fs/promises");
  const catalog = JSON.parse(await readFile(new URL("../src/packaged.json", import.meta.url), "utf8"));
  const known = new Set(catalog.map(({ id }) => id));
  for (const id of Object.keys(screens)) assert.ok(known.has(id), id);
  assert.ok(usesTouchScreen("kenken") && !usesTouchScreen("toString") && !usesTouchScreen("chess"));
  assert.equal(createTouch("chess", { send() {} }), null);
});

test("an item sends one command, several in order, or none for a local choice", () => {
  assert.deepEqual(itemCommands({ do: "drop" }), ["drop"]);
  assert.deepEqual(itemCommands({ do: ["col 3", "drop"] }), ["col 3", "drop"]);
  assert.deepEqual(itemCommands({ do: { at: 3 } }), []);
  const screen = { groups: [{ items: [{ t: "On", do: "a" }, { t: "Off", do: "b", off: true }, { t: "Label" }] }] };
  assert.deepEqual(touchItems(screen).map(item => item.t), ["On"]);
});

test("oracle: F19 twinstick-arena exposes dual 8-way sticks with release stop and 11 arcade screens have stick+repeat", () => {
  const twin = touchScreen("twinstick-arena", {
    phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
    enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
  }, "#..................#\n#..................#", {});
  const twinPads = twin.groups.filter(g => g.kind === "pad");
  assert.equal(twinPads.length, 2);
  assert.equal(twinPads[0].label, "Move");
  assert.equal(twinPads[0].stick, "8way");
  assert.equal(twinPads[0].stickRelease, true);
  assert.equal(twinPads[1].label, "Fire");
  assert.equal(twinPads[1].stick, "8way");
  assert.equal(twinPads[1].stickRelease, true);

  // Repeat fixes on horde-survival, joust-flap, echo-spire, vaultbreak
  const horde = touchScreen("horde-survival", {
    phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
    xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
  }, "", {});
  const hordePad = horde.groups.find(g => g.kind === "pad");
  assert.equal(hordePad.stick, "4way");
  assert.equal(hordePad.repeat, 150);
  assert.ok(hordePad.items.some(i => i.do === "w" && i.repeat === 150));

  const joust = touchScreen("joust-flap", { phase: "in_progress", wave: 1, lives: 3, score: 0 }, "Top\nP.\nRiders\nInfo", {});
  assert.equal(joust.groups[0].items.find(i => i.do === "a").repeat, 150);
  assert.equal(joust.groups[0].items.find(i => i.do === "d").repeat, 150);

  const echo = touchScreen("echo-spire", { room: 1, roomName: "Gate", deaths: 0, clearedRooms: [] }, "#...............#\nDash:ready\nInfo\nEnd", {});
  const echoPad = echo.groups.find(g => g.kind === "pad");
  assert.equal(echoPad.stick, "4way");
  assert.equal(echoPad.repeat, 170);

  const vault = touchScreen("vaultbreak", { phase: "in_progress", vault_name: "A", trace_left: 10, score: 0, cloak_turns: 0, vault_index: 0 }, "0 #.........#\nCloak:1(1)", {});
  const vaultPad = vault.groups.find(g => g.kind === "pad");
  assert.equal(vaultPad.stick, "4way");
  assert.equal(vaultPad.repeat, 190);
});

test("oracle: twinstick-arena stick teardown (game-over paint, stop) and inactive release emit zero spurious commands while active pointerup emits stop", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = () => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextTimer = 1;
  const timers = new Map();
  const win = {
    ...makeTarget(),
    setTimeout(fn) { const id = nextTimer++; timers.set(id, fn); return id; },
    clearTimeout(id) { timers.delete(id); },
    setInterval(fn) { const id = nextTimer++; timers.set(id, fn); return id; },
    clearInterval(id) { timers.delete(id); },
    pendingTimers() { return timers.size; },
  };
  const doc = {
    ...makeTarget(),
    hidden: false,
    defaultView: win,
    createElement(tag) {
      const target = makeTarget();
      const attrs = new Map();
      const classes = new Set();
      let rect = { left: 0, top: 0, width: 100, height: 100 };
      const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
      const node = {
        ...target,
        tagName: tag.toUpperCase(),
        nodeName: tag.toUpperCase(),
        textContent: "",
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
        childNodes: [],
        parentNode: null,
        ownerDocument: doc,
        width: 360,
        height: 200,
        clientWidth: 360,
        get isConnected() {
          for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
          return false;
        },
        get className() { return [...classes].join(" "); },
        set className(val) {
          classes.clear();
          for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
        },
        classList: {
          toggle(c, force) {
            const on = force === undefined ? !classes.has(c) : Boolean(force);
            if (on) classes.add(c); else classes.delete(c);
            return on;
          },
          contains: c => classes.has(c),
        },
        get lastChild() { return this.childNodes.at(-1) ?? null; },
        setAttribute(k, v) { attrs.set(k, String(v)); },
        getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
        removeAttribute(k) { attrs.delete(k); },
        append(...kids) {
          for (const k of kids) {
            if (k.parentNode) k.remove();
            k.parentNode = this;
            this.childNodes.push(k);
          }
        },
        replaceChildren(...kids) {
          for (const c of [...this.childNodes]) c.parentNode = null;
          this.childNodes.length = 0;
          this.append(...kids);
        },
        replaceWith(fresh) {
          const p = this.parentNode;
          if (!p) return;
          const idx = p.childNodes.indexOf(this);
          if (idx >= 0) {
            this.parentNode = null;
            fresh.parentNode = p;
            p.childNodes[idx] = fresh;
          }
        },
        remove() {
          if (!this.parentNode) return;
          const idx = this.parentNode.childNodes.indexOf(this);
          if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
          this.parentNode = null;
        },
        contains(other) {
          for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
          return false;
        },
        closest() { return null; },
        querySelectorAll(sel) {
          const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
          const out = [];
          const walk = n => {
            for (const c of n.childNodes) {
              if (wantClass && c.classList.contains(wantClass)) out.push(c);
              walk(c);
            }
          };
          walk(this);
          return out;
        },
        setBoundingClientRect(r) { rect = r; },
        getBoundingClientRect() { return rect; },
        setPointerCapture() {},
        releasePointerCapture() {},
        getContext() { return ctx; },
      };
      return node;
    },
  };
  const body = doc.createElement("body");
  doc.body = body;

  const oldDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  const oldWin = Object.getOwnPropertyDescriptor(globalThis, "window");
  const oldLS = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
  Object.defineProperty(globalThis, "window", { value: win, configurable: true });
  Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
  t.after(() => {
    for (const [k, d] of [["document", oldDoc], ["window", oldWin], ["localStorage", oldLS]]) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  setPadStyle("stick");
  const baseRecords = {
    phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
    enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
  };
  const text = "#..................#\n#..@............E..#\n#..................#";
  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });

  // Case A: game-over paint() while Move stick is held emits zero commands and cleans up sticks cleanly
  {
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, baseRecords, text);
    const sticks = surface.querySelectorAll(".virtual-stick");
    assert.equal(sticks.length, 2);
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    assert.equal(sent.length, 1);
    const beforeGameOver = sent.length;
    touch.paint(surface, { ...baseRecords, phase: "won" }, text);
    assert.deepEqual(sent.slice(beforeGameOver), [], "game-over paint() must emit zero commands on stick teardown");
    assert.equal(surface.querySelectorAll(".virtual-stick").length, 0, "sticks unmounted on game-over screen");
    assert.equal(win.listenerCount(), 0, "zero leaked window listeners after game-over stick teardown");
    assert.equal(doc.listenerCount(), 0, "zero leaked document listeners after game-over stick teardown");
    assert.equal(win.pendingTimers(), 0, "zero leaked timers after game-over stick teardown");
    touch.stop();
    surface.remove();
  }

  // Case B: touch.stop() while dual sticks are held (both active() === false and active() === true) emits zero commands and leaks nothing
  for (const activeAtStop of [false, true]) {
    const sent = [];
    let isActive = true;
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c), active: () => isActive });
    touch.paint(surface, baseRecords, text);
    const sticks = surface.querySelectorAll(".virtual-stick");
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[1].setBoundingClientRect({ left: 200, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    sticks[1].dispatchEvent(ptr("pointerdown", { pointerId: 2, clientX: 290, clientY: 50 }));
    isActive = activeAtStop;
    const beforeStop = sent.length;
    touch.stop();
    assert.deepEqual(
      sent.slice(beforeStop),
      [],
      `touch.stop() with active()=${activeAtStop} must emit zero commands`,
    );
    assert.equal(win.listenerCount(), 0, `touch.stop() (active=${activeAtStop}) leaves zero window listeners`);
    assert.equal(doc.listenerCount(), 0, `touch.stop() (active=${activeAtStop}) leaves zero document listeners`);
    assert.equal(win.pendingTimers(), 0, `touch.stop() (active=${activeAtStop}) leaves zero pending timers`);
    surface.remove();
  }

  // Case C: releasing a stick that was held while active still emits ["move stop"] if active() flips false (preventing stuck movement on unpause), while dragging while inactive emits zero commands and never poisons lastSector
  {
    const sent = [];
    let isActive = true;
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c), active: () => isActive });
    touch.paint(surface, baseRecords, text);
    const sticks = surface.querySelectorAll(".virtual-stick");
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });

    // Hold while active ("move e" sent), flip active() -> false, then release -> must emit ["move stop"]
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.at(-1), ["move e"]);
    isActive = false;
    const beforeInactiveUp = sent.length;
    sticks[0].dispatchEvent(ptr("pointerup", { pointerId: 1, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.slice(beforeInactiveUp), [["move stop"]], "releasing an already-moving stick while paused/inactive must emit ['move stop']");

    // Start while active() === false -> zero commands, and lastSector is NOT poisoned
    const beforeInactiveDown = sent.length;
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 2, clientX: 90, clientY: 50 }));
    sticks[0].dispatchEvent(ptr("pointerup", { pointerId: 2, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.slice(beforeInactiveDown), [], "starting/releasing while inactive emits zero commands");

    // Re-enable active() -> true, hold in the SAME sector ("e") and release -> emits ["move e"] and ["move stop"]
    isActive = true;
    const beforeActiveGesture = sent.length;
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 3, clientX: 90, clientY: 50 }));
    sticks[0].dispatchEvent(ptr("pointerup", { pointerId: 3, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.slice(beforeActiveGesture), [["move e"], ["move stop"]], "active gesture after inactive release emits move and stop cleanly");

    touch.stop();
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    surface.remove();
  }
});

test("oracle: touch.stop() invalidates painted so re-painting identical state remounts virtual sticks cleanly without duplicates", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = () => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextId = 1;
  const timeouts = new Map();
  const intervals = new Map();
  const timeoutDelays = [], intervalDelays = [];
  const fakeSetTimeout = (fn, ms) => { const id = nextId++; timeouts.set(id, fn); timeoutDelays.push(ms); return id; };
  const fakeClearTimeout = id => { timeouts.delete(id); };
  const fakeSetInterval = (fn, ms) => { const id = nextId++; intervals.set(id, fn); intervalDelays.push(ms); return id; };
  const fakeClearInterval = id => { intervals.delete(id); };

  const win = {
    ...makeTarget(),
    setTimeout: fakeSetTimeout,
    clearTimeout: fakeClearTimeout,
    setInterval: fakeSetInterval,
    clearInterval: fakeClearInterval,
  };
  const doc = {
    ...makeTarget(),
    hidden: false,
    defaultView: win,
    createElement(tag) {
      const target = makeTarget();
      const attrs = new Map();
      const classes = new Set();
      let rect = { left: 0, top: 0, width: 100, height: 100 };
      const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
      const node = {
        ...target,
        tagName: tag.toUpperCase(),
        nodeName: tag.toUpperCase(),
        textContent: "",
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
        childNodes: [],
        parentNode: null,
        ownerDocument: doc,
        width: 360,
        height: 200,
        clientWidth: 360,
        get isConnected() {
          for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
          return false;
        },
        get className() { return [...classes].join(" "); },
        set className(val) {
          classes.clear();
          for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
        },
        classList: {
          toggle(c, force) {
            const on = force === undefined ? !classes.has(c) : Boolean(force);
            if (on) classes.add(c); else classes.delete(c);
            return on;
          },
          contains: c => classes.has(c),
        },
        get lastChild() { return this.childNodes.at(-1) ?? null; },
        setAttribute(k, v) { attrs.set(k, String(v)); },
        getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
        removeAttribute(k) { attrs.delete(k); },
        append(...kids) {
          for (const k of kids) {
            if (k.parentNode) k.remove();
            k.parentNode = this;
            this.childNodes.push(k);
          }
        },
        replaceChildren(...kids) {
          for (const c of [...this.childNodes]) c.parentNode = null;
          this.childNodes.length = 0;
          this.append(...kids);
        },
        replaceWith(fresh) {
          const p = this.parentNode;
          if (!p) return;
          const idx = p.childNodes.indexOf(this);
          if (idx >= 0) {
            this.parentNode = null;
            fresh.parentNode = p;
            p.childNodes[idx] = fresh;
          }
        },
        remove() {
          if (!this.parentNode) return;
          const idx = this.parentNode.childNodes.indexOf(this);
          if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
          this.parentNode = null;
        },
        contains(other) {
          for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
          return false;
        },
        closest(sel) {
          const want = sel.toUpperCase();
          for (let cur = this; cur; cur = cur.parentNode) if (cur.tagName === want) return cur;
          return null;
        },
        querySelectorAll(sel) {
          const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
          const wantTag = !wantClass ? sel.toUpperCase() : null;
          const out = [];
          const walk = n => {
            for (const c of n.childNodes) {
              if ((wantClass && c.classList.contains(wantClass)) || (wantTag && c.tagName === wantTag)) out.push(c);
              walk(c);
            }
          };
          walk(this);
          return out;
        },
        setBoundingClientRect(r) { rect = r; },
        getBoundingClientRect() { return rect; },
        setPointerCapture() {},
        releasePointerCapture() {},
        getContext() { return ctx; },
      };
      return node;
    },
  };
  const body = doc.createElement("body");
  doc.body = body;

  const savedGlobals = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["setTimeout", Object.getOwnPropertyDescriptor(globalThis, "setTimeout")],
    ["clearTimeout", Object.getOwnPropertyDescriptor(globalThis, "clearTimeout")],
    ["setInterval", Object.getOwnPropertyDescriptor(globalThis, "setInterval")],
    ["clearInterval", Object.getOwnPropertyDescriptor(globalThis, "clearInterval")],
  ];
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
  Object.defineProperty(globalThis, "window", { value: win, configurable: true });
  Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
  Object.defineProperty(globalThis, "setTimeout", { value: fakeSetTimeout, configurable: true });
  Object.defineProperty(globalThis, "clearTimeout", { value: fakeClearTimeout, configurable: true });
  Object.defineProperty(globalThis, "setInterval", { value: fakeSetInterval, configurable: true });
  Object.defineProperty(globalThis, "clearInterval", { value: fakeClearInterval, configurable: true });
  t.after(() => {
    for (const [k, d] of savedGlobals) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  setPadStyle("stick");
  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });

  // 1. paint() -> stop() -> paint(same records, same text) remounts both twinstick sticks without duplicates
  {
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const records = {
      phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
      enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
    };
    const text = "#..................#\n#..@............E..#\n#..................#";
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c), active: () => true });
    assert.equal(touch.paint(surface, records, text), true);
    assert.equal(surface.querySelectorAll(".virtual-stick").length, 2);

    touch.stop();
    assert.equal(surface.querySelectorAll(".virtual-stick").length, 0, "stop() destroys mounted sticks");

    assert.equal(touch.paint(surface, records, text), true);
    const remounted = surface.querySelectorAll(".virtual-stick");
    assert.equal(remounted.length, 2, "paint(same records, same text) after stop() must remount both sticks");

    // Repeated paint with identical state does not create duplicate sticks
    assert.equal(touch.paint(surface, records, text), true);
    assert.equal(surface.querySelectorAll(".virtual-stick").length, 2, "idempotent paint must not duplicate sticks");

    // Remounted stick still emits commands cleanly
    remounted[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    remounted[0].dispatchEvent(ptr("pointerdown", { pointerId: 5, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.at(-1), ["move e"]);
    remounted[0].dispatchEvent(ptr("pointerup", { pointerId: 5, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent.at(-1), ["move stop"]);

    touch.stop();
    surface.remove();
  }

  // 2. Empty or empty-row tile boards never throw or produce NaN/Infinity canvas dimensions
  {
    assert.equal(tileAt({ rows: [] }, box, 120, 80), null);
    assert.equal(tileAt({ rows: null }, box, 120, 80), null);

    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("horde-survival", { send() {}, active: () => true });
    const emptyBoardRecords = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, board: [], hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    assert.doesNotThrow(() => touch.paint(surface, emptyBoardRecords, ""));
    const canvas = surface.querySelectorAll("canvas")[0];
    assert.ok(canvas && Number.isFinite(canvas.width) && Number.isFinite(canvas.height));

    assert.doesNotThrow(() => touch.paint(surface, { ...emptyBoardRecords, board: [""] }, ""));
    assert.ok(Number.isFinite(canvas.width) && canvas.width > 0 && Number.isFinite(canvas.height) && canvas.height > 0);
    touch.stop();
    surface.remove();
  }

  // 3. D-pad hold repeat interval pauses while document.hidden === true and resumes when visible
  {
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("horde-survival", { send: c => sent.push(c), active: () => true });
    const records = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    touch.paint(surface, records, "");
    const root = surface.childNodes[0];
    const upBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Up" || b.textContent.includes("↑"))
      ?? surface.querySelectorAll("button")[0];
    assert.ok(upBtn, "horde-survival pad button exists");

    timeouts.clear();
    intervals.clear();
    doc.hidden = false;
    root.dispatchEvent(ptr("pointerdown", { target: upBtn }));
    assert.equal(sent.length, 1, "initial pointerdown emits once");

    // Trigger initial delay timeout -> schedules repeat interval
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1, "repeat interval armed after initial delay");

    // Tick while hidden -> must NOT emit
    doc.hidden = true;
    for (const fn of [...intervals.values()]) fn();
    assert.equal(sent.length, 1, "D-pad hold repeat must pause while document.hidden is true");

    // Tick once visible again -> emits repeat
    doc.hidden = false;
    for (const fn of [...intervals.values()]) fn();
    assert.equal(sent.length, 2, "D-pad hold repeat resumes when document.hidden becomes false");

    root.dispatchEvent(ptr("pointerup", { target: upBtn }));
    touch.stop();
    assert.equal(intervals.size, 0);
    surface.remove();
  }

  // Tetromino Well: explicit horizontal DAS 210ms and ARR 160ms,
  // with rotation/drop edge-triggered and no timer after release/pause.
  {
    setPadStyle("dpad");
    const records = { phase:"in_progress", topped_out:false, paused:false, score:0, lines:0, current_piece:"T", next_three:["I","O","S"] };
    const surface = doc.createElement("div");
    body.append(surface);
    const sent=[];
    const touch=createTouch("tetromino-well",{send:c=>sent.push(c),active:()=>true});
    const text=Array.from({length:20},(_,i)=>`${i+1}|..........|`).join("\n");
    touch.paint(surface,records,text);
    const root=surface.childNodes[0];
    const button=name=>surface.querySelectorAll("button").find(b=>b.getAttribute("aria-label")===name);
    const left=button("Left"), up=button("Up"), down=button("Down");
    assert.ok(left&&up&&down);
    timeouts.clear(); intervals.clear(); timeoutDelays.length=0; intervalDelays.length=0;
    root.dispatchEvent(ptr("pointerdown",{target:left,pointerId:1}));
    assert.deepEqual(sent,[["a"]]);
    assert.equal(timeoutDelays.at(-1),210);
    for(const [id,fn] of [...timeouts]) {timeouts.delete(id);fn();}
    assert.deepEqual(sent,[["a"],["a"]],"first repeat at DAS, not DAS+ARR");
    assert.equal(intervalDelays.at(-1),160);
    for(const fn of [...intervals.values()]) fn();
    assert.deepEqual(sent,[["a"],["a"],["a"]]);
    root.dispatchEvent(ptr("pointerup",{target:left,pointerId:1}));
    root.dispatchEvent(ptr("click",{target:left,detail:1}));
    assert.equal(intervals.size,0);
    assert.equal(sent.length,3,"no compatible-click extra command");
    for(const [b,command] of [[up,"q"],[down,"drop"]]) {
      // The renderer may already have a 180ms refused-command notice
      // pending. A nonrepeat press must not add another timeout or interval.
      const pending = [...timeouts.keys()];
      const count = sent.length;
      root.dispatchEvent(ptr("pointerdown",{target:b,pointerId:2}));
      assert.deepEqual([...timeouts.keys()],pending,"rotation/drop never arms a hold timeout");
      assert.equal(intervals.size,0);
      assert.equal(sent.length,count,"edge action waits for compatible click");
      root.dispatchEvent(ptr("pointerup",{target:b,pointerId:2}));
      root.dispatchEvent(ptr("click",{target:b,detail:1}));
      assert.equal(sent.length,count+1);
      assert.deepEqual(sent.at(-1),[command]);
    }
    assert.equal(sent.length,5);
    touch.paint(surface,{...records,paused:true},text);
    assert.ok(!button("Left")&&!button("Down"),"paused well has no repeated movement target");
    touch.stop(); surface.remove();
  }

  // 4. Sparse arrays, null/non-string row entries, and null board in tileAt/drawTiles never throw or produce NaN
  {
    const squareBox = { left: 0, top: 0, width: 100, height: 100 };
    assert.equal(tileAt(null, squareBox, 25, 75), null);
    assert.equal(tileAt(undefined, squareBox, 25, 75), null);
    assert.deepEqual(tileAt({ rows: [, "##"] }, squareBox, 25, 75), [0, 1]);
    assert.deepEqual(tileAt({ rows: [null, "##"] }, squareBox, 25, 75), [0, 1]);
    assert.deepEqual(tileAt({ rows: [123, undefined, "##"] }, squareBox, 75, 80), [1, 2]);

    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("horde-survival", { send() {}, active: () => true });
    const baseRecords = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    for (const board of [[, "@#"], [null, "@#"], [42, undefined, "@#"]]) {
      assert.doesNotThrow(() => touch.paint(surface, { ...baseRecords, board }, ""));
      const canvas = surface.querySelectorAll("canvas")[0];
      assert.ok(canvas && Number.isFinite(canvas.width) && canvas.width > 0 && Number.isFinite(canvas.height) && canvas.height > 0);
    }
    touch.stop();
    surface.remove();
  }

  // 5. Re-entrant touch.stop() inside send() during pointerdown must NOT arm a leaked repeat timer
  {
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    let touch;
    touch = createTouch("horde-survival", {
      send: c => {
        sent.push(c);
        touch.stop();
      },
      active: () => true,
    });
    const records = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    touch.paint(surface, records, "");
    const root = surface.childNodes[0];
    const upBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Up" || b.textContent.includes("↑"));
    assert.ok(upBtn);

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: upBtn }));
    assert.equal(sent.length, 1);
    for (const fn of [...timeouts.values()]) fn();
    for (const fn of [...intervals.values()]) fn();
    assert.equal(intervals.size, 0, "re-entrant stop() during pointerdown must not arm held repeat interval");
    assert.equal(sent.length, 1, "stopped touch screen must not emit repeated commands");
    surface.remove();
  }

  // 6. Toggling padStyle (dpad -> stick) via keyboard click mid-hold immediately cancels active D-pad repeat
  {
    setPadStyle("dpad");
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("horde-survival", { send: c => sent.push(c), active: () => true });
    const records = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    touch.paint(surface, records, "");
    const root = surface.childNodes[0];
    assert.equal(root.dataset.padStyle, "dpad");
    const upBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Up" || b.textContent.includes("↑"));
    const toggleBtn = surface.querySelectorAll(".touch-pad-toggle")[0];
    assert.ok(upBtn && toggleBtn);

    timeouts.clear();
    intervals.clear();
    doc.hidden = false;
    root.dispatchEvent(ptr("pointerdown", { target: upBtn }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1);
    assert.equal(sent.length, 1);

    // Switch dpad -> stick via keyboard click (detail: 0) while D-pad repeat interval is active
    root.dispatchEvent({ type: "click", detail: 0, target: toggleBtn });
    assert.equal(root.dataset.padStyle, "stick");
    assert.equal(intervals.size, 0, "switching dpad -> stick must immediately cancel active D-pad hold interval");
    for (const fn of [...intervals.values()]) fn();
    assert.equal(sent.length, 1, "hidden D-pad must not emit repeats after switching to stick mode");
    touch.stop();
    surface.remove();
  }

  // 7. pointerdown on a disabled (item.off) repeat button must not arm repeat timers
  {
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("orb-merge", { send: c => sent.push(c), active: () => true });
    const overRecords = { phase: "lost", over: true, score: 10, target_tier: 5, next: [1, 2] };
    const text = "|" + ".".repeat(40) + "|";
    touch.paint(surface, overRecords, text);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Left");
    assert.ok(leftBtn && leftBtn.getAttribute("aria-disabled") === "true");

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn }));
    assert.equal(sent.length, 0, "disabled repeat button must not send commands");
    assert.equal(timeouts.size, 0, "disabled repeat button must not arm repeat timeout");
    assert.equal(intervals.size, 0);
    touch.stop();
    surface.remove();
  }

  // 8. Throwing active() inside D-pad repeat interval and toggleLoop interval is safely caught via isActive()
  {
    let boom = false;
    const sent = [];
    const surface = doc.createElement("div");
    body.append(surface);
    const touch = createTouch("horde-survival", {
      send: c => sent.push(c),
      active: () => { if (boom) throw new Error("active-boom"); return true; },
    });
    const records = {
      phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
      xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
    };
    touch.paint(surface, records, "");
    const root = surface.childNodes[0];
    const upBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Up" || b.textContent.includes("↑"));
    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: upBtn }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    boom = true;
    assert.doesNotThrow(() => {
      for (const fn of [...intervals.values()]) fn();
    }, "throwing active() must be caught inside D-pad repeat interval");
    assert.equal(sent.length, 1);
    touch.stop();
    surface.remove();

    // Also test toggleLoop interval (sand-factory Run button) with throwing active()
    const loopSent = [];
    const loopSurface = doc.createElement("div");
    body.append(loopSurface);
    const loopTouch = createTouch("sand-factory", {
      send: c => loopSent.push(c),
      active: () => { throw new Error("loop-active-boom"); },
    });
    loopTouch.paint(loopSurface, { mode: "sandbox", tick: 0, budget_left: 50 }, "#" + ".".repeat(22) + "#");
    const loopRoot = loopSurface.childNodes[0];
    const runBtn = loopSurface.querySelectorAll("button").find(b => b.textContent === "Run" || b.childNodes.some(c => c.textContent === "Run"));
    assert.ok(runBtn, "sand-factory Run loop button exists");
    intervals.clear();
    loopRoot.dispatchEvent({ type: "click", detail: 1, target: runBtn });
    assert.equal(intervals.size, 1);
    assert.doesNotThrow(() => {
      for (const fn of [...intervals.values()]) fn();
    }, "throwing active() must be caught inside toggleLoop interval");
    assert.equal(loopSent.length, 0);
    loopTouch.stop();
    loopSurface.remove();
  }
});

test("oracle: D-pad hold repeat teardown (blur/pagehide/visibilitychange/off-root), pointerId isolation, and re-entrant stop() checking timer cleanup", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = ({ honorSignal = true } = {}) => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (honorSignal && opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextId = 1;
  const timeouts = new Map();
  const intervals = new Map();
  const fakeSetTimeout = fn => { const id = nextId++; timeouts.set(id, fn); return id; };
  const fakeClearTimeout = id => { timeouts.delete(id); };
  const fakeSetInterval = fn => { const id = nextId++; intervals.set(id, fn); return id; };
  const fakeClearInterval = id => { intervals.delete(id); };

  const makeDom = ({ honorSignal = true } = {}) => {
    const win = {
      ...makeTarget({ honorSignal }),
      setTimeout: fakeSetTimeout,
      clearTimeout: fakeClearTimeout,
      setInterval: fakeSetInterval,
      clearInterval: fakeClearInterval,
    };
    const doc = {
      ...makeTarget({ honorSignal }),
      hidden: false,
      defaultView: win,
      createElement(tag) {
        const target = makeTarget({ honorSignal });
        const attrs = new Map();
        const classes = new Set();
        const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
        const node = {
          ...target,
          tagName: tag.toUpperCase(),
          nodeName: tag.toUpperCase(),
          textContent: "",
          dataset: {},
          style: { setProperty() {}, removeProperty() {} },
          childNodes: [],
          parentNode: null,
          ownerDocument: doc,
          width: 360,
          height: 200,
          clientWidth: 360,
          get isConnected() {
            for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
            return false;
          },
          get className() { return [...classes].join(" "); },
          set className(val) {
            classes.clear();
            for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
          },
          classList: {
            toggle(c, force) {
              const on = force === undefined ? !classes.has(c) : Boolean(force);
              if (on) classes.add(c); else classes.delete(c);
              return on;
            },
            contains: c => classes.has(c),
          },
          get lastChild() { return this.childNodes.at(-1) ?? null; },
          setAttribute(k, v) { attrs.set(k, String(v)); },
          getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
          removeAttribute(k) { attrs.delete(k); },
          append(...kids) {
            for (const k of kids) {
              if (k.parentNode) k.remove();
              k.parentNode = this;
              this.childNodes.push(k);
            }
          },
          replaceChildren(...kids) {
            for (const c of [...this.childNodes]) c.parentNode = null;
            this.childNodes.length = 0;
            this.append(...kids);
          },
          replaceWith(fresh) {
            const p = this.parentNode;
            if (!p) return;
            const idx = p.childNodes.indexOf(this);
            if (idx >= 0) {
              this.parentNode = null;
              fresh.parentNode = p;
              p.childNodes[idx] = fresh;
            }
          },
          remove() {
            if (!this.parentNode) return;
            const idx = this.parentNode.childNodes.indexOf(this);
            if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
            this.parentNode = null;
          },
          contains(other) {
            for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
            return false;
          },
          closest(sel) {
            const want = sel.toUpperCase();
            for (let cur = this; cur; cur = cur.parentNode) if (cur.tagName === want) return cur;
            return null;
          },
          querySelectorAll(sel) {
            const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
            const wantTag = !wantClass ? sel.toUpperCase() : null;
            const out = [];
            const walk = n => {
              for (const c of n.childNodes) {
                if ((wantClass && c.classList.contains(wantClass)) || (wantTag && c.tagName === wantTag)) out.push(c);
                walk(c);
              }
            };
            walk(this);
            return out;
          },
          setBoundingClientRect() {},
          getBoundingClientRect() { return { left: 0, top: 0, width: 100, height: 100 }; },
          setPointerCapture() {},
          releasePointerCapture() {},
          getContext() { return ctx; },
        };
        return node;
      },
    };
    const body = doc.createElement("body");
    doc.body = body;
    return { win, doc, body };
  };

  const savedGlobals = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["setTimeout", Object.getOwnPropertyDescriptor(globalThis, "setTimeout")],
    ["clearTimeout", Object.getOwnPropertyDescriptor(globalThis, "clearTimeout")],
    ["setInterval", Object.getOwnPropertyDescriptor(globalThis, "setInterval")],
    ["clearInterval", Object.getOwnPropertyDescriptor(globalThis, "clearInterval")],
  ];
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  const installDom = ({ win, doc }) => {
    Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
    Object.defineProperty(globalThis, "window", { value: win, configurable: true });
    Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
    Object.defineProperty(globalThis, "setTimeout", { value: fakeSetTimeout, configurable: true });
    Object.defineProperty(globalThis, "clearTimeout", { value: fakeClearTimeout, configurable: true });
    Object.defineProperty(globalThis, "setInterval", { value: fakeSetInterval, configurable: true });
    Object.defineProperty(globalThis, "clearInterval", { value: fakeClearInterval, configurable: true });
  };
  t.after(() => {
    for (const [k, d] of savedGlobals) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });
  const joustRecords = { phase: "in_progress", wave: 1, lives: 3, score: 0 };
  const joustText = "Top\nP.\nRiders\nInfo";

  const mountJoust = ({ send, honorSignal = true } = {}) => {
    const dom = makeDom({ honorSignal });
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const touch = createTouch("joust-flap", { send, active: () => true });
    touch.paint(surface, joustRecords, joustText);
    const root = surface.childNodes[0];
    const buttons = surface.querySelectorAll("button");
    const leftBtn = buttons.find(b => b.getAttribute("aria-label") === "Left");
    const flapBtn = buttons.find(b => b.textContent.includes("Flap") || b.childNodes.some(c => c.textContent.includes("Flap")));
    const rightBtn = buttons.find(b => b.getAttribute("aria-label") === "Right");
    assert.ok(leftBtn && flapBtn && rightBtn, "joust-flap Left, Flap, and Right buttons must exist");
    return { ...dom, surface, touch, root, leftBtn, flapBtn, rightBtn };
  };

  // 1. D-pad hold stops immediately on window blur and pagehide (0 further repeats, 0 leaked listeners)
  for (const eventName of ["blur", "pagehide"]) {
    for (const honorSignal of [true, false]) {
      const sent = [];
      const { win, doc, surface, touch, root, rightBtn } = mountJoust({ send: c => sent.push(c), honorSignal });
      timeouts.clear();
      intervals.clear();
      const baseWinListeners = win.listenerCount();
      const baseDocListeners = doc.listenerCount();

      root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
      assert.equal(sent.length, 1);
      // Fire 260ms initial delay -> arms repeat interval (and clear checking timer)
      for (const fn of [...timeouts.values()]) fn();
      timeouts.clear();
      assert.equal(intervals.size, 1, `${eventName} (signal=${honorSignal}): repeat interval armed`);
      assert.ok(win.listenerCount() > baseWinListeners, "hold global window listeners attached");
      assert.ok(doc.listenerCount() > baseDocListeners, "hold global document listener attached");

      win.dispatchEvent({ type: eventName });
      assert.equal(intervals.size, 0, `${eventName} (signal=${honorSignal}): must clear repeat interval immediately`);
      assert.equal(win.listenerCount(), baseWinListeners, `${eventName} (signal=${honorSignal}): zero leaked window listeners`);
      assert.equal(doc.listenerCount(), baseDocListeners, `${eventName} (signal=${honorSignal}): zero leaked document listeners`);

      // Simulate ticks after teardown -> zero further commands
      for (const fn of [...intervals.values()]) fn();
      assert.equal(sent.length, 1, `${eventName} (signal=${honorSignal}): zero further repeats after ${eventName}`);
      touch.stop();
      surface.remove();
    }
  }

  // 2. D-pad hold releases on document visibilitychange (hidden=true) and does NOT zombie-resume when visible again
  {
    const sent = [];
    const { win, doc, surface, touch, root, rightBtn } = mountJoust({ send: c => sent.push(c) });
    timeouts.clear();
    intervals.clear();
    const baseWinListeners = win.listenerCount();
    const baseDocListeners = doc.listenerCount();

    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1);
    assert.equal(sent.length, 1);

    doc.hidden = true;
    doc.dispatchEvent({ type: "visibilitychange" });
    assert.equal(intervals.size, 0, "visibilitychange(hidden=true) must release D-pad hold interval");
    assert.equal(win.listenerCount(), baseWinListeners, "visibilitychange(hidden=true) detaches window listeners");
    assert.equal(doc.listenerCount(), baseDocListeners, "visibilitychange(hidden=true) detaches document listeners");

    doc.hidden = false;
    doc.dispatchEvent({ type: "visibilitychange" });
    for (const fn of [...intervals.values()]) fn();
    assert.equal(intervals.size, 0, "tab returning visible must NOT re-arm D-pad repeat interval");
    assert.equal(sent.length, 1, "tab returning visible must NOT zombie-resume D-pad repeats");
    touch.stop();
    surface.remove();
  }

  // 3. Off-root window pointerup / pointercancel stops D-pad hold repeat cleanly
  for (const endType of ["pointerup", "pointercancel"]) {
    const sent = [];
    const { win, doc, surface, touch, root, leftBtn } = mountJoust({ send: c => sent.push(c) });
    timeouts.clear();
    intervals.clear();
    const baseWinListeners = win.listenerCount();
    const baseDocListeners = doc.listenerCount();

    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 7 }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1);

    // Off-root release directly on window (not root)
    win.dispatchEvent(ptr(endType, { pointerId: 7 }));
    assert.equal(intervals.size, 0, `off-root window ${endType} must clear D-pad repeat interval`);
    assert.equal(win.listenerCount(), baseWinListeners, `off-root window ${endType} detaches window listeners`);
    assert.equal(doc.listenerCount(), baseDocListeners, `off-root window ${endType} detaches document listeners`);
    assert.equal(sent.length, 1);
    touch.stop();
    surface.remove();
  }

  // 4. Secondary-finger pointerId isolation: tapping/lifting pointerId 2 on Flap does NOT cancel pointerId 1 D-pad hold
  {
    const sent = [];
    const { win, doc, surface, touch, root, leftBtn, flapBtn, rightBtn } = mountJoust({ send: c => sent.push(c) });
    timeouts.clear();
    intervals.clear();
    const baseWinListeners = win.listenerCount();
    const baseDocListeners = doc.listenerCount();

    // Finger 1 holds Left (repeat: 150)
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1);
    assert.deepEqual(sent, [["a"]]);

    // Finger 2 taps and lifts sibling action button Flap (non-repeat) -> bubbles to root & window
    root.dispatchEvent(ptr("pointerdown", { target: flapBtn, pointerId: 2, isPrimary: false }));
    root.dispatchEvent(ptr("pointerup", { target: flapBtn, pointerId: 2, isPrimary: false }));
    win.dispatchEvent(ptr("pointerup", { target: flapBtn, pointerId: 2, isPrimary: false }));
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.equal(intervals.size, 1, "secondary-finger pointerup on sibling button must NOT cancel primary D-pad hold");

    // Tick interval -> finger 1 Left hold still emits repeats!
    for (const fn of [...intervals.values()]) fn();
    assert.deepEqual(sent, [["a"], ["f"], ["a"]], "finger 1 D-pad hold keeps repeating after finger 2 lifts");

    // Secondary-finger pointercancel on window also does NOT cancel finger 1 hold
    win.dispatchEvent(ptr("pointercancel", { pointerId: 2, isPrimary: false }));
    assert.equal(intervals.size, 1, "secondary-finger pointercancel must NOT cancel primary D-pad hold");

    // Finger 2 pressing a different repeat button (Right) replaces finger 1 cleanly without leaking listeners
    timeouts.clear();
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 2, isPrimary: false }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1, "switching repeat button replaces old interval cleanly");
    assert.deepEqual(sent.at(-1), ["d"]);

    // Lifting finger 1 does NOT cancel finger 2's Right hold
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    win.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    assert.equal(intervals.size, 1, "old pointerId 1 release must NOT cancel new pointerId 2 repeat hold");
    for (const fn of [...intervals.values()]) fn();
    assert.deepEqual(sent.at(-1), ["d"]);

    // Lifting finger 2 DOES release cleanly with zero leaked listeners/timers
    root.dispatchEvent(ptr("pointerup", { target: rightBtn, pointerId: 2, isPrimary: false }));
    assert.equal(intervals.size, 0, "matching pointerId 2 pointerup must stop repeat interval");
    assert.equal(win.listenerCount(), baseWinListeners, "zero leaked window listeners after matching pointerup");
    assert.equal(doc.listenerCount(), baseDocListeners, "zero leaked document listeners after matching pointerup");
    touch.stop();
    surface.remove();
  }

  // 5. Re-entrant touch.stop() inside send() leaves ZERO pending checking timers (click, pointerdown, and repeat tick)
  {
    // 5a: Non-repeat button click whose send() calls touch.stop() synchronously
    const sent = [];
    let touchRef = null;
    const { win, doc, surface, touch, root, flapBtn } = mountJoust({
      send: c => {
        sent.push(c);
        touchRef.stop();
      },
    });
    touchRef = touch;
    timeouts.clear();
    intervals.clear();
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.deepEqual(sent, [["f"]]);
    assert.equal(timeouts.size, 0, "re-entrant stop() inside send() on click must leave zero pending checking timers");
    assert.equal(intervals.size, 0);
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0);
    surface.remove();
  }
  {
    // 5b: Repeat button pointerdown whose send() calls touch.stop() synchronously
    const sent = [];
    let touchRef = null;
    const { win, doc, surface, touch, root, rightBtn } = mountJoust({
      send: c => {
        sent.push(c);
        touchRef.stop();
      },
    });
    touchRef = touch;
    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    assert.deepEqual(sent, [["d"]]);
    assert.equal(timeouts.size, 0, "re-entrant stop() inside send() on pointerdown must leave zero checking/delay timers");
    assert.equal(intervals.size, 0);
    assert.equal(win.listenerCount(), 0);
    assert.equal(doc.listenerCount(), 0);
    surface.remove();
  }
  {
    // 5c: Repeat interval tick whose send() calls touch.stop() synchronously
    const sent = [];
    let touchRef = null;
    const { win, doc, surface, touch, root, rightBtn } = mountJoust({
      send: c => {
        sent.push(c);
        if (sent.length >= 2) touchRef.stop();
      },
    });
    touchRef = touch;
    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    for (const fn of [...timeouts.values()]) fn();
    timeouts.clear();
    assert.equal(intervals.size, 1);

    // Second send fires inside interval tick and calls touch.stop() synchronously
    for (const fn of [...intervals.values()]) fn();
    assert.equal(sent.length, 2);
    assert.equal(timeouts.size, 0, "re-entrant stop() inside repeat tick must leave zero pending checking timers");
    assert.equal(intervals.size, 0, "re-entrant stop() inside repeat tick must clear repeat interval");
    assert.equal(win.listenerCount(), 0, "re-entrant stop() inside repeat tick must detach window listeners");
    assert.equal(doc.listenerCount(), 0, "re-entrant stop() inside repeat tick must detach document listeners");
    surface.remove();
  }
  {
    // 5d: Detaching root inside send() (root.isConnected === false) skips scheduling checking timer
    const sent = [];
    let rootRef = null;
    const { surface, touch, root, flapBtn } = mountJoust({
      send: c => {
        sent.push(c);
        rootRef.remove();
      },
    });
    rootRef = root;
    timeouts.clear();
    intervals.clear();
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.deepEqual(sent, [["f"]]);
    assert.equal(timeouts.size, 0, "detaching root inside send() must not schedule checking timer");
    touch.stop();
    surface.remove();
  }
});

test("oracle: touch/view hardening for re-entrant button reuse, refused-banner clearing, throwing hold globals, re-entrant stop in pad toggle, and ownerDocument.hidden consistency", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = ({ honorSignal = true, onAdd } = {}) => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (onAdd) onAdd(type, fn, opts);
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (honorSignal && opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextId = 1;
  const timeouts = new Map();
  const intervals = new Map();
  const fakeSetTimeout = (fn, ms) => { const id = nextId++; timeouts.set(id, { fn, ms }); return id; };
  const fakeClearTimeout = id => { timeouts.delete(id); };
  const fakeSetInterval = (fn, ms) => { const id = nextId++; intervals.set(id, { fn, ms }); return id; };
  const fakeClearInterval = id => { intervals.delete(id); };
  const flushTimeouts = () => {
    const batch = [...timeouts.entries()];
    timeouts.clear();
    for (const [, entry] of batch) entry.fn();
  };
  const tickIntervals = () => {
    for (const entry of [...intervals.values()]) entry.fn();
  };

  const makeDom = ({ honorSignal = true, onWinAdd } = {}) => {
    const win = {
      ...makeTarget({ honorSignal, onAdd: onWinAdd }),
      setTimeout: fakeSetTimeout,
      clearTimeout: fakeClearTimeout,
      setInterval: fakeSetInterval,
      clearInterval: fakeClearInterval,
    };
    const doc = {
      ...makeTarget({ honorSignal }),
      hidden: false,
      defaultView: win,
      createElement(tag) {
        const target = makeTarget({ honorSignal });
        const attrs = new Map();
        const classes = new Set();
        let rect = { left: 0, top: 0, width: 100, height: 100 };
        const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
        const node = {
          ...target,
          tagName: tag.toUpperCase(),
          nodeName: tag.toUpperCase(),
          textContent: "",
          dataset: {},
          style: { setProperty() {}, removeProperty() {} },
          childNodes: [],
          parentNode: null,
          ownerDocument: doc,
          width: 360,
          height: 200,
          clientWidth: 360,
          get isConnected() {
            for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
            return false;
          },
          get className() { return [...classes].join(" "); },
          set className(val) {
            classes.clear();
            for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
          },
          classList: {
            toggle(c, force) {
              const on = force === undefined ? !classes.has(c) : Boolean(force);
              if (on) classes.add(c); else classes.delete(c);
              return on;
            },
            contains: c => classes.has(c),
          },
          get lastChild() { return this.childNodes.at(-1) ?? null; },
          setAttribute(k, v) { attrs.set(k, String(v)); },
          getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
          removeAttribute(k) { attrs.delete(k); },
          append(...kids) {
            for (const k of kids) {
              if (k.parentNode) k.remove();
              k.parentNode = this;
              this.childNodes.push(k);
            }
          },
          replaceChildren(...kids) {
            for (const c of [...this.childNodes]) c.parentNode = null;
            this.childNodes.length = 0;
            this.append(...kids);
          },
          replaceWith(fresh) {
            const p = this.parentNode;
            if (!p) return;
            const idx = p.childNodes.indexOf(this);
            if (idx >= 0) {
              this.parentNode = null;
              fresh.parentNode = p;
              p.childNodes[idx] = fresh;
            }
          },
          remove() {
            if (!this.parentNode) return;
            const idx = this.parentNode.childNodes.indexOf(this);
            if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
            this.parentNode = null;
          },
          contains(other) {
            for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
            return false;
          },
          closest(sel) {
            const want = sel.toUpperCase();
            for (let cur = this; cur; cur = cur.parentNode) if (cur.tagName === want) return cur;
            return null;
          },
          querySelectorAll(sel) {
            const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
            const wantTag = !wantClass ? sel.toUpperCase() : null;
            const out = [];
            const walk = n => {
              for (const c of n.childNodes) {
                if ((wantClass && c.classList.contains(wantClass)) || (wantTag && c.tagName === wantTag)) out.push(c);
                walk(c);
              }
            };
            walk(this);
            return out;
          },
          setBoundingClientRect(r) { rect = r; },
          getBoundingClientRect() { return rect; },
          setPointerCapture() {},
          releasePointerCapture() {},
          getContext() { return ctx; },
        };
        return node;
      },
    };
    const body = doc.createElement("body");
    doc.body = body;
    return { win, doc, body };
  };

  const savedGlobals = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["setTimeout", Object.getOwnPropertyDescriptor(globalThis, "setTimeout")],
    ["clearTimeout", Object.getOwnPropertyDescriptor(globalThis, "clearTimeout")],
    ["setInterval", Object.getOwnPropertyDescriptor(globalThis, "setInterval")],
    ["clearInterval", Object.getOwnPropertyDescriptor(globalThis, "clearInterval")],
    ["AbortController", Object.getOwnPropertyDescriptor(globalThis, "AbortController")],
  ];
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  const installDom = ({ win, doc }) => {
    Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
    Object.defineProperty(globalThis, "window", { value: win, configurable: true });
    Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
    Object.defineProperty(globalThis, "setTimeout", { value: fakeSetTimeout, configurable: true });
    Object.defineProperty(globalThis, "clearTimeout", { value: fakeClearTimeout, configurable: true });
    Object.defineProperty(globalThis, "setInterval", { value: fakeSetInterval, configurable: true });
    Object.defineProperty(globalThis, "clearInterval", { value: fakeClearInterval, configurable: true });
  };
  const restoreAbortController = () => {
    const orig = savedGlobals.find(([k]) => k === "AbortController")[1];
    if (orig) Object.defineProperty(globalThis, "AbortController", orig);
    else delete globalThis.AbortController;
  };
  t.after(() => {
    for (const [k, d] of savedGlobals) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });
  const joustLive = { phase: "in_progress", wave: 1, lives: 3, score: 0 };
  const joustOver = { phase: "lost", wave: 1, lives: 0, score: 100 };
  const joustText = "Top\nP.\nRiders\nInfo";

  // BUG-1a: Re-entrant paint() inside send() reusing <button> in-place for non-repeat "Play again" arms 0 timers & 0 globals
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        touch.paint(surface, joustOver, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Left");
    assert.ok(leftBtn);

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    assert.deepEqual(sent, [["a"]]);
    assert.equal(leftBtn.isConnected, true, "patch() reused the same <button> node in-place");
    assert.equal(timeouts.size, 0, "reused non-repeat <button> must not arm 260ms hold timer");
    assert.equal(intervals.size, 0);
    assert.equal(dom.win.listenerCount(), 0, "reused non-repeat <button> must not attach global window listeners");
    assert.equal(dom.doc.listenerCount(), 0, "reused non-repeat <button> must not attach global document listeners");
    touch.stop();
    surface.remove();
  }

  // BUG-1b: Async paint() during 260ms hold delay reusing <button> for non-repeat releases before starting setInterval
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("joust-flap", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Left");

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    assert.ok(dom.win.listenerCount() > 0);
    // Game ends asynchronously before 260ms initial delay expires
    touch.paint(surface, joustOver, joustText);
    flushTimeouts();
    assert.equal(intervals.size, 0, "260ms callback must not arm setInterval after button became non-repeat");
    assert.equal(dom.win.listenerCount(), 0, "260ms callback must detach window listeners on release");
    assert.equal(dom.doc.listenerCount(), 0, "260ms callback must detach document listeners on release");
    touch.stop();
    surface.remove();
  }

  // BUG-1c: Repeat tick whose send() repaints Game Over reusing <button> releases immediately on that tick
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        if (sent.length >= 2) touch.paint(surface, joustOver, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Left");

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    flushTimeouts();
    assert.equal(intervals.size, 1);
    tickIntervals();
    assert.equal(sent.length, 2);
    assert.equal(intervals.size, 0, "repeat tick must immediately release when button becomes non-repeat");
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);
    touch.stop();
    surface.remove();
  }

  // BUG-2: Valid move during 2200ms .touch-refused window clears .touch-refused immediately (both sync and async paint)
  for (const asyncPaint of [false, true]) {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    let moveNum = 0;
    let touch;
    const nextState = { ...joustLive, score: 42 };
    touch = createTouch("joust-flap", {
      send: () => {
        moveNum += 1;
        if (moveNum === 2 && !asyncPaint) touch.paint(surface, nextState, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const flapBtn = surface.querySelectorAll("button").find(b => b.textContent.includes("Flap") || b.childNodes.some(c => c.textContent.includes("Flap")));
    assert.ok(flapBtn);

    timeouts.clear();
    // Move 1 ignored -> 180ms timer triggers refuse() -> .touch-refused visible + 2200ms timer armed
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.equal(timeouts.size, 1);
    flushTimeouts();
    assert.equal(surface.querySelectorAll(".touch-refused").length, 1, "ignored move displays .touch-refused");
    assert.equal(timeouts.size, 1, "2200ms auto-clear timer armed");

    // Move 2 valid within 2200ms window
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    if (asyncPaint) touch.paint(surface, nextState, joustText);
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0, `valid move (async=${asyncPaint}) must clear .touch-refused immediately`);
    assert.equal(timeouts.size, 0, `valid move (async=${asyncPaint}) must leave zero stale checking/refuse timers`);
    flushTimeouts();
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0, `.touch-refused must stay cleared (async=${asyncPaint})`);
    touch.stop();
    surface.remove();
  }

  // BUG-3a: Throwing AbortController constructor falls back cleanly to holdBag with 0 uncaught errors and 0 leaks
  {
    const dom = makeDom();
    installDom(dom);
    Object.defineProperty(globalThis, "AbortController", {
      value: class BrokenAbortController { constructor() { throw new Error("ac-boom"); } },
      configurable: true,
    });
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("joust-flap", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const rightBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Right");

    timeouts.clear();
    intervals.clear();
    assert.doesNotThrow(() => root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 })));
    flushTimeouts();
    assert.equal(intervals.size, 1, "hold interval arms cleanly via holdBag fallback when AbortController throws");
    tickIntervals();
    assert.equal(sent.length, 2);
    dom.win.dispatchEvent({ type: "blur" });
    assert.equal(intervals.size, 0);
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);
    touch.stop();
    surface.remove();
    restoreAbortController();
  }

  // BUG-3b: Throwing holdAbort.abort() during release() is caught and still removes all holdBag listeners
  {
    const dom = makeDom({ honorSignal: false });
    installDom(dom);
    Object.defineProperty(globalThis, "AbortController", {
      value: class ThrowingAbort {
        constructor() { this.signal = { aborted: false, addEventListener() {} }; }
        abort() { throw new Error("abort-boom"); }
      },
      configurable: true,
    });
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const touch = createTouch("joust-flap", { send() {}, active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const rightBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Right");

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    flushTimeouts();
    assert.equal(intervals.size, 1);
    assert.doesNotThrow(() => dom.win.dispatchEvent({ type: "blur" }));
    assert.equal(intervals.size, 0);
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);
    touch.stop();
    surface.remove();
    restoreAbortController();
  }

  // BUG-3c: Throwing win.addEventListener mid-attach ("pointerup") rolls back partial listeners and does not arm repeat timer
  {
    const dom = makeDom({
      onWinAdd(type) {
        if (type === "pointerup") throw new Error("add-boom");
      },
    });
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        // Repaint valid state so no 180ms checking timer obscures repeat-timer assertions
        touch.paint(surface, { ...joustLive, score: sent.length }, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const rightBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Right");

    timeouts.clear();
    intervals.clear();
    assert.doesNotThrow(() => root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 })));
    assert.equal(timeouts.size, 0, "mid-attach throw must not arm repeat timeout");
    assert.equal(intervals.size, 0, "mid-attach throw must not arm repeat interval");
    assert.equal(dom.win.listenerCount(), 0, "mid-attach throw must roll back already-bound window listeners");
    assert.equal(dom.doc.listenerCount(), 0, "mid-attach throw must leave zero document listeners");
    touch.stop();
    surface.remove();
  }

  // BUG-4: Re-entrant touch.stop() during __togglePadStyle stick reset must NOT resurrect virtual sticks
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("stick");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("twinstick-arena", {
      send: c => {
        sent.push(c);
        if (c.includes("move stop")) touch.stop();
      },
      active: () => true,
    });
    const twinRecords = {
      phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
      enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
    };
    const twinText = "#..................#\n#..@............E..#\n#..................#";
    touch.paint(surface, twinRecords, twinText);
    const root = surface.childNodes[0];
    const sticks = surface.querySelectorAll(".virtual-stick");
    const toggleBtn = surface.querySelectorAll(".touch-pad-toggle")[0];
    assert.equal(sticks.length, 2);
    assert.ok(toggleBtn);

    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    assert.deepEqual(sent, [["move e"]]);

    // Toggle pad style -> resets stick -> sends "move stop" -> re-entrantly calls touch.stop()
    root.dispatchEvent({ type: "click", detail: 0, target: toggleBtn });
    assert.deepEqual(sent, [["move e"], ["move stop"]]);
    assert.equal(surface.querySelectorAll(".virtual-stick").length, 0, "re-entrant stop() during __togglePadStyle must not resurrect virtual sticks");
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);
    surface.remove();
  }

  // BUG-5a: pointerdown on repeat button while doc.hidden === true arms 0 timers/intervals/listeners
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("joust-flap", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const rightBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Right");

    timeouts.clear();
    intervals.clear();
    dom.doc.hidden = true;
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    flushTimeouts();
    assert.equal(sent.length, 0, "hidden doc pointerdown must not emit repeat commands");
    assert.equal(intervals.size, 0, "hidden doc pointerdown must not arm repeat interval");
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);
    touch.stop();
    surface.remove();
  }

  // BUG-5b: mountStick and toggleLoop honor root.ownerDocument.hidden when distinct from global document
  {
    const globalDom = makeDom();
    const otherDom = makeDom();
    globalDom.doc.hidden = false;
    otherDom.doc.hidden = true;
    installDom(globalDom);
    setPadStyle("stick");

    // mountStick (twinstick-arena)
    const surface = globalDom.doc.createElement("div");
    globalDom.body.append(surface);
    const sent = [];
    const touch = createTouch("twinstick-arena", { send: c => sent.push(c), active: () => true });
    const twinRecords = {
      phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
      enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
    };
    const twinText = "#..................#\n#..@............E..#\n#..................#";
    touch.paint(surface, twinRecords, twinText);
    const root = surface.childNodes[0];
    root.ownerDocument = otherDom.doc;
    const sticks = surface.querySelectorAll(".virtual-stick");
    assert.equal(sticks.length, 2);
    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    assert.equal(sent.length, 0, "mountStick must honor root.ownerDocument.hidden even when global document.hidden is false");
    touch.stop();
    surface.remove();

    // toggleLoop (sand-factory Run button)
    const loopSurface = globalDom.doc.createElement("div");
    globalDom.body.append(loopSurface);
    const loopSent = [];
    const loopTouch = createTouch("sand-factory", { send: c => loopSent.push(c), active: () => true });
    loopTouch.paint(loopSurface, { mode: "sandbox", tick: 0, budget_left: 50 }, "#" + ".".repeat(22) + "#");
    const loopRoot = loopSurface.childNodes[0];
    loopRoot.ownerDocument = otherDom.doc;
    const runBtn = loopSurface.querySelectorAll("button").find(b => b.textContent === "Run" || b.childNodes.some(c => c.textContent === "Run"));
    assert.ok(runBtn);

    intervals.clear();
    loopRoot.dispatchEvent({ type: "click", detail: 1, target: runBtn });
    assert.equal(intervals.size, 1);
    tickIntervals();
    assert.equal(loopSent.length, 0, "toggleLoop must honor root.ownerDocument.hidden when global document.hidden is false");
    otherDom.doc.hidden = false;
    tickIntervals();
    assert.equal(loopSent.length, 1, "toggleLoop resumes once root.ownerDocument.hidden becomes false");
    loopTouch.stop();
    loopSurface.remove();
  }
});

test("oracle: touch/view iter3 regression tests — BUG-6/BUG-A reused-button click-through, BUG-7 detach+repaint refused banner, BUG-B orphaned checking timer, BUG-8 stick reset throw isolation, BUG-9 throwing setInterval, BUG-C zero-height bounds", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = () => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextId = 1;
  const timeouts = new Map();
  const intervals = new Map();
  let intervalThrow = null;
  const fakeSetTimeout = (fn, ms) => { const id = nextId++; timeouts.set(id, { fn, ms }); return id; };
  const fakeClearTimeout = id => { timeouts.delete(id); };
  const fakeSetInterval = (fn, ms) => {
    if (intervalThrow) throw intervalThrow;
    const id = nextId++;
    intervals.set(id, { fn, ms });
    return id;
  };
  const fakeClearInterval = id => { intervals.delete(id); };
  const flushTimeouts = () => {
    const batch = [...timeouts.entries()];
    timeouts.clear();
    for (const [, entry] of batch) entry.fn();
  };
  const tickIntervals = () => {
    for (const entry of [...intervals.values()]) entry.fn();
  };

  const makeDom = () => {
    const win = {
      ...makeTarget(),
      setTimeout: fakeSetTimeout,
      clearTimeout: fakeClearTimeout,
      setInterval: fakeSetInterval,
      clearInterval: fakeClearInterval,
    };
    const doc = {
      ...makeTarget(),
      hidden: false,
      defaultView: win,
      createElement(tag) {
        const target = makeTarget();
        const attrs = new Map();
        const classes = new Set();
        let rect = { left: 0, top: 0, width: 100, height: 100 };
        const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
        const node = {
          ...target,
          tagName: tag.toUpperCase(),
          nodeName: tag.toUpperCase(),
          textContent: "",
          dataset: {},
          style: { setProperty() {}, removeProperty() {} },
          childNodes: [],
          parentNode: null,
          ownerDocument: doc,
          width: 360,
          height: 200,
          clientWidth: 360,
          get isConnected() {
            for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
            return false;
          },
          get className() { return [...classes].join(" "); },
          set className(val) {
            classes.clear();
            for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
          },
          classList: {
            toggle(c, force) {
              const on = force === undefined ? !classes.has(c) : Boolean(force);
              if (on) classes.add(c); else classes.delete(c);
              return on;
            },
            contains: c => classes.has(c),
          },
          get lastChild() { return this.childNodes.at(-1) ?? null; },
          setAttribute(k, v) { attrs.set(k, String(v)); },
          getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
          removeAttribute(k) { attrs.delete(k); },
          append(...kids) {
            for (const k of kids) {
              if (k.parentNode) k.remove();
              k.parentNode = this;
              this.childNodes.push(k);
            }
          },
          replaceChildren(...kids) {
            for (const c of [...this.childNodes]) c.parentNode = null;
            this.childNodes.length = 0;
            this.append(...kids);
          },
          replaceWith(fresh) {
            const p = this.parentNode;
            if (!p) return;
            const idx = p.childNodes.indexOf(this);
            if (idx >= 0) {
              this.parentNode = null;
              fresh.parentNode = p;
              p.childNodes[idx] = fresh;
            }
          },
          remove() {
            if (!this.parentNode) return;
            const idx = this.parentNode.childNodes.indexOf(this);
            if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
            this.parentNode = null;
          },
          contains(other) {
            for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
            return false;
          },
          closest(sel) {
            const want = sel.toUpperCase();
            for (let cur = this; cur; cur = cur.parentNode) if (cur.tagName === want) return cur;
            return null;
          },
          querySelectorAll(sel) {
            const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
            const wantTag = !wantClass ? sel.toUpperCase() : null;
            const out = [];
            const walk = n => {
              for (const c of n.childNodes) {
                if ((wantClass && c.classList.contains(wantClass)) || (wantTag && c.tagName === wantTag)) out.push(c);
                walk(c);
              }
            };
            walk(this);
            return out;
          },
          setBoundingClientRect(r) { rect = r; },
          getBoundingClientRect() { return rect; },
          setPointerCapture() {},
          releasePointerCapture() {},
          getContext() { return ctx; },
        };
        return node;
      },
    };
    const body = doc.createElement("body");
    doc.body = body;
    return { win, doc, body };
  };

  const savedGlobals = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["setTimeout", Object.getOwnPropertyDescriptor(globalThis, "setTimeout")],
    ["clearTimeout", Object.getOwnPropertyDescriptor(globalThis, "clearTimeout")],
    ["setInterval", Object.getOwnPropertyDescriptor(globalThis, "setInterval")],
    ["clearInterval", Object.getOwnPropertyDescriptor(globalThis, "clearInterval")],
  ];
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  const installDom = ({ win, doc }) => {
    Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
    Object.defineProperty(globalThis, "window", { value: win, configurable: true });
    Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
    Object.defineProperty(globalThis, "setTimeout", { value: fakeSetTimeout, configurable: true });
    Object.defineProperty(globalThis, "clearTimeout", { value: fakeClearTimeout, configurable: true });
    Object.defineProperty(globalThis, "setInterval", { value: fakeSetInterval, configurable: true });
    Object.defineProperty(globalThis, "clearInterval", { value: fakeClearInterval, configurable: true });
  };
  t.after(() => {
    intervalThrow = null;
    for (const [k, d] of savedGlobals) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });
  const joustLive = { phase: "in_progress", wave: 1, lives: 3, score: 0 };
  const joustOver = { phase: "lost", wave: 1, lives: 0, score: 100 };
  const joustText = "Top\nP.\nRiders\nInfo";

  // BUG-6 / BUG-A (a, d, f): joust-flap sync Game Over click-through suppression + intentional tap + drag-off recovery + keyboard Enter
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        if (c[0] === "a") touch.paint(surface, joustOver, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button")[0];
    assert.equal(leftBtn.getAttribute("aria-label"), "Left");

    timeouts.clear();
    intervals.clear();
    // (a) Sync Game Over on pointerdown -> pointerup -> follow-up click(detail:1) must NOT fire "reset"
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    assert.equal(surface.querySelectorAll("button")[0], leftBtn, "patch() reused button in-place");
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["a"]], "sync Game Over follow-up click must be swallowed");

    // (d) Subsequent intentional tap on "Play again" DOES fire ["reset"]
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 2 }));
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 2 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["a"], ["reset"]], "intentional tap on Play again must fire reset");

    // (d2) Prior press dragged off without firing click -> fresh tap on Play again MUST still fire ["reset"]
    sent.length = 0;
    touch.paint(surface, joustLive, joustText);
    const btnAgain = surface.querySelectorAll("button")[0];
    root.dispatchEvent(ptr("pointerdown", { target: btnAgain, pointerId: 3 }));
    // Drag off: pointerup fires on window, NO click dispatched on btnAgain
    dom.win.dispatchEvent(ptr("pointerup", { pointerId: 3 }));
    assert.deepEqual(sent, [["a"]]);
    // Fresh intentional tap on the reused Play again button
    root.dispatchEvent(ptr("pointerdown", { target: btnAgain, pointerId: 4 }));
    root.dispatchEvent(ptr("pointerup", { target: btnAgain, pointerId: 4 }));
    root.dispatchEvent({ type: "click", detail: 1, target: btnAgain });
    assert.deepEqual(sent, [["a"], ["reset"]], "fresh tap after prior drag-off must not be swallowed");

    // (f) Keyboard Enter/Space click(detail: 0) is never swallowed even if prior press did not fire click
    sent.length = 0;
    touch.paint(surface, joustLive, joustText);
    const btnKb = surface.querySelectorAll("button")[0];
    root.dispatchEvent(ptr("pointerdown", { target: btnKb, pointerId: 5 }));
    root.dispatchEvent({ type: "click", detail: 0, target: btnKb });
    assert.deepEqual(sent, [["a"], ["reset"]], "keyboard click(detail:0) must never be swallowed");

    touch.stop();
    surface.remove();
  }

  // BUG-6 / BUG-A (b, e): joust-flap async Game Over click-through suppression + secondary-finger sibling click
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("joust-flap", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const buttons = surface.querySelectorAll("button");
    const leftBtn = buttons[0];
    const flapBtn = buttons.find(b => b.childNodes.some(c => c.textContent.includes("Flap")));
    assert.ok(leftBtn && flapBtn);

    timeouts.clear();
    intervals.clear();
    // Finger 1 holds Left
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    // (e) Secondary-finger click(detail:1) on sibling Flap button is NOT swallowed
    root.dispatchEvent(ptr("pointerdown", { target: flapBtn, pointerId: 2, isPrimary: false }));
    root.dispatchEvent(ptr("pointerup", { target: flapBtn, pointerId: 2, isPrimary: false }));
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.deepEqual(sent, [["a"], ["f"]], "secondary-finger click on sibling button must not be swallowed");

    // (b) Async Game Over arrives before pointerup -> pointerup -> click(detail:1) on leftBtn must NOT fire "reset"
    touch.paint(surface, joustOver, joustText);
    assert.equal(surface.querySelectorAll("button")[0], leftBtn);
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["a"], ["f"]], "async Game Over follow-up click must be swallowed");
    assert.equal(dom.win.listenerCount(), 0);
    assert.equal(dom.doc.listenerCount(), 0);

    touch.stop();
    surface.remove();
  }

  // BUG-6 / BUG-A (c): pinball-table held "Left" repeat tick triggers Game Over -> pointerup -> click(detail:1) emits [["l"], ["l"]]
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const pinballLive = { phase: "play", score: 10, balls_left: 1, mult: 1, balls: [{ x: 3, y: 3 }], rows: ["####", "#..#"] };
    const pinballOver = { phase: "over", score: 10, balls_left: 0, mult: 1, balls: [], rows: ["####", "#..#"] };
    const sent = [];
    let touch;
    touch = createTouch("pinball-table", {
      send: c => {
        sent.push(c);
        if (sent.length === 2) touch.paint(surface, pinballOver, "");
      },
      active: () => true,
    });
    touch.paint(surface, pinballLive, "");
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button")[0];
    assert.ok(leftBtn);

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    flushTimeouts();
    assert.equal(intervals.size, 1);
    tickIntervals(); // triggers Game Over and reuses leftBtn in-place as "Play again" ("restart")
    assert.equal(surface.querySelectorAll("button")[0], leftBtn);
    assert.equal(intervals.size, 0);
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["l"], ["l"]], "pinball repeat-tick Game Over follow-up click must not fire restart");

    // Subsequent intentional tap on "Play again" DOES fire ["restart"]
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 2 }));
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 2 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["l"], ["l"], ["restart"]]);

    touch.stop();
    surface.remove();
  }

  // BUG-7: .touch-refused visible -> root detached -> act() runs -> root re-attached via paint(sameRecords, sameText) -> 0 .touch-refused & 0 timers
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const touch = createTouch("joust-flap", { send() {}, active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const flapBtn = surface.querySelectorAll("button").find(b => b.childNodes.some(c => c.textContent.includes("Flap")));
    assert.ok(flapBtn);

    timeouts.clear();
    // Ignored move -> 180ms checking timer fires refuse() -> .touch-refused visible + 2200ms timer armed
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    flushTimeouts();
    assert.equal(surface.querySelectorAll(".touch-refused").length, 1);
    assert.equal(timeouts.size, 1);

    // Detach root (e.g. view toggle without stop()) and invoke act()
    root.remove();
    assert.equal(root.isConnected, false);
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.equal(root.querySelectorAll(".touch-refused").length, 0, "act() while detached must immediately remove .touch-refused from root");
    assert.equal(timeouts.size, 0, "act() while detached must cancel pending timers");

    // Re-attach root via paint(sameRecords, sameText)
    touch.paint(surface, joustLive, joustText);
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0, "re-attaching via paint(sameRecords, sameText) must show 0 .touch-refused banners");
    assert.equal(timeouts.size, 0, "zero timers remain after detach + re-attach");

    touch.stop();
    surface.remove();
  }

  // BUG-B: Async act() -> paint(B) cancels 180ms checking timer immediately -> paint(A) -> flush -> 0 .touch-refused
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const vaultA = { phase: "in_progress", vault_name: "A", trace_left: 10, score: 0, cloak_turns: 0, vault_index: 0 };
    const vaultB = { ...vaultA, trace_left: 9 };
    const vaultText = "0 #.........#\nCloak:1(1)";
    const touch = createTouch("vaultbreak", { send() {}, active: () => true });
    touch.paint(surface, vaultA, vaultText);
    const root = surface.childNodes[0];
    const waitBtn = surface.querySelectorAll("button").find(b => b.childNodes.some(c => c.textContent === "Wait"));
    assert.ok(waitBtn);

    timeouts.clear();
    // Async move from state A schedules 180ms checking timer while refused === false
    root.dispatchEvent({ type: "click", detail: 1, target: waitBtn });
    assert.equal(timeouts.size, 1, "async act() schedules 180ms checking timer");

    // State transitions A -> B -> paint() must cancel checking timer unconditionally
    touch.paint(surface, vaultB, vaultText);
    assert.equal(timeouts.size, 0, "paint(B) must immediately cancel pending 180ms checking timer even when refused === false");

    // State transitions B -> A within 180ms
    touch.paint(surface, vaultA, vaultText);
    flushTimeouts();
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0, "A -> B -> A transition must never falsely display .touch-refused");
    assert.equal(timeouts.size, 0);

    touch.stop();
    surface.remove();
  }

  // BUG-8: __togglePadStyle on twinstick-arena when BOTH Move & Fire sticks are held and stick 0 reset() throws -> stick 1 still resets cleanly with 0 leaked listeners
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("stick");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const twinRecords = {
      phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
      enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
    };
    const twinText = "#..................#\n#..@............E..#\n#..................#";
    const touch = createTouch("twinstick-arena", {
      send: c => {
        sent.push(c);
        if (c.includes("move stop")) throw new Error("move-stop-boom");
      },
      active: () => true,
    });
    touch.paint(surface, twinRecords, twinText);
    const root = surface.childNodes[0];
    const sticks = surface.querySelectorAll(".virtual-stick");
    const toggleBtn = surface.querySelectorAll(".touch-pad-toggle")[0];
    assert.equal(sticks.length, 2);
    assert.ok(toggleBtn);

    sticks[0].setBoundingClientRect({ left: 0, top: 0, width: 100, height: 100 });
    sticks[1].setBoundingClientRect({ left: 200, top: 0, width: 100, height: 100 });
    sticks[0].dispatchEvent(ptr("pointerdown", { pointerId: 1, clientX: 90, clientY: 50 }));
    sticks[1].dispatchEvent(ptr("pointerdown", { pointerId: 2, clientX: 290, clientY: 50 }));
    assert.deepEqual(sent, [["move e"], ["fire e"]]);
    assert.ok(dom.win.listenerCount() > 0 && dom.doc.listenerCount() > 0);

    assert.doesNotThrow(() => root.dispatchEvent({ type: "click", detail: 0, target: toggleBtn }));
    assert.deepEqual(sent, [["move e"], ["fire e"], ["move stop"], ["fire stop"]], "stick 1 must still reset after stick 0 reset() throws");
    assert.equal(root.dataset.padStyle, "dpad", "padStyle toggle completes cleanly");
    assert.equal(dom.win.listenerCount(), 0, "zero leaked window listeners after stick 0 reset throw");
    assert.equal(dom.doc.listenerCount(), 0, "zero leaked document listeners after stick 0 reset throw");

    touch.stop();
    surface.remove();
  }

  // BUG-9: Throwing setInterval inside 260ms hold callback -> no uncaught error, 0 timers, 0 leaked win/doc listeners
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        touch.paint(surface, { ...joustLive, score: sent.length }, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const rightBtn = surface.querySelectorAll("button").find(b => b.getAttribute("aria-label") === "Right");
    assert.ok(rightBtn);

    timeouts.clear();
    intervals.clear();
    root.dispatchEvent(ptr("pointerdown", { target: rightBtn, pointerId: 1 }));
    assert.equal(timeouts.size, 1);
    assert.ok(dom.win.listenerCount() > 0);
    assert.ok(dom.doc.listenerCount() > 0);

    intervalThrow = new Error("interval-boom");
    assert.doesNotThrow(() => flushTimeouts(), "throwing setInterval in 260ms hold callback must be caught");
    intervalThrow = null;
    assert.equal(timeouts.size, 0, "zero pending timeouts after setInterval throw");
    assert.equal(intervals.size, 0, "zero pending intervals after setInterval throw");
    assert.equal(dom.win.listenerCount(), 0, "zero leaked window listeners after setInterval throw");
    assert.equal(dom.doc.listenerCount(), 0, "zero leaked document listeners after setInterval throw");

    touch.stop();
    surface.remove();
  }

  // BUG-C: edgeAt(), tileAt(), and touchBoard() guard against zero height / zero width / non-finite coordinates
  {
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 0 }, 50, 10), null);
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 0, height: 100 }, 50, 10), null);
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 100 }, NaN, 10), null);
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 100 }, 50, Infinity), null);
    assert.equal(edgeAt(0, { left: 0, top: 0, width: 100, height: 100 }, 50, 50), null);
    assert.equal(tileAt({ rows: [".."] }, { left: 0, top: 0, width: 100, height: 0 }, 50, 10), null);
    assert.equal(tileAt({ rows: [".."] }, { left: 0, top: 0, width: 0, height: 100 }, 50, 10), null);
    assert.equal(tileAt({ rows: [".."] }, { left: 0, top: 0, width: 100, height: 100 }, NaN, 10), null);

    // touchBoard on zero-height Slitherlink canvas emits 0 commands
    const dom = makeDom();
    installDom(dom);
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    const touch = createTouch("slitherlink", { send: c => sent.push(c), active: () => true });
    touch.paint(surface, { size: 4, clues: ["....", "....", "....", "...."], h_edges: ["....", "....", "....", "....", "...."], v_edges: [".....", ".....", ".....", "....."], won: false, moves: 0 }, "");
    const canvas = surface.querySelectorAll("canvas")[0];
    assert.ok(canvas);
    canvas.setBoundingClientRect({ left: 0, top: 0, width: 100, height: 0 });
    canvas.dispatchEvent(ptr("pointerdown", { clientX: 50, clientY: 10 }));
    canvas.dispatchEvent(ptr("pointerup", { clientX: 50, clientY: 10 }));
    assert.deepEqual(sent, [], "touchBoard on zero-height loop canvas must emit 0 commands");

    touch.stop();
    surface.remove();
  }
});

test("oracle: touch/view iter4 regression tests — BUG-7 180ms detach cleanup, BUG-10 repeat-button focus restoration, BUG-11 right-click/hidden swallowedNodes guard, and edgeAt out-of-box/overflow bounds", async t => {
  const { setPadStyle } = await import("../player/virtual-stick.mjs");

  const makeTarget = () => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount() {
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  let nextId = 1;
  const timeouts = new Map();
  const intervals = new Map();
  const fakeSetTimeout = (fn, ms) => { const id = nextId++; timeouts.set(id, { fn, ms }); return id; };
  const fakeClearTimeout = id => { timeouts.delete(id); };
  const fakeSetInterval = (fn, ms) => { const id = nextId++; intervals.set(id, { fn, ms }); return id; };
  const fakeClearInterval = id => { intervals.delete(id); };
  const flushTimeouts = () => {
    const batch = [...timeouts.entries()];
    timeouts.clear();
    for (const [, entry] of batch) entry.fn();
  };

  const makeDom = () => {
    const win = {
      ...makeTarget(),
      setTimeout: fakeSetTimeout,
      clearTimeout: fakeClearTimeout,
      setInterval: fakeSetInterval,
      clearInterval: fakeClearInterval,
    };
    const doc = {
      ...makeTarget(),
      hidden: false,
      defaultView: win,
      createElement(tag) {
        const target = makeTarget();
        const attrs = new Map();
        const classes = new Set();
        let rect = { left: 0, top: 0, width: 100, height: 100 };
        const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
        const node = {
          ...target,
          tagName: tag.toUpperCase(),
          nodeName: tag.toUpperCase(),
          textContent: "",
          dataset: {},
          style: { setProperty() {}, removeProperty() {} },
          childNodes: [],
          parentNode: null,
          ownerDocument: doc,
          width: 360,
          height: 200,
          clientWidth: 360,
          get isConnected() {
            for (let cur = this; cur; cur = cur.parentNode) if (cur === body) return true;
            return false;
          },
          get className() { return [...classes].join(" "); },
          set className(val) {
            classes.clear();
            for (const part of String(val ?? "").split(/\s+/).filter(Boolean)) classes.add(part);
          },
          classList: {
            toggle(c, force) {
              const on = force === undefined ? !classes.has(c) : Boolean(force);
              if (on) classes.add(c); else classes.delete(c);
              return on;
            },
            contains: c => classes.has(c),
          },
          get lastChild() { return this.childNodes.at(-1) ?? null; },
          setAttribute(k, v) { attrs.set(k, String(v)); },
          getAttribute(k) { return attrs.has(k) ? attrs.get(k) : null; },
          removeAttribute(k) { attrs.delete(k); },
          append(...kids) {
            for (const k of kids) {
              if (k.parentNode) k.remove();
              k.parentNode = this;
              this.childNodes.push(k);
            }
          },
          replaceChildren(...kids) {
            for (const c of [...this.childNodes]) c.parentNode = null;
            this.childNodes.length = 0;
            this.append(...kids);
          },
          replaceWith(fresh) {
            const p = this.parentNode;
            if (!p) return;
            const idx = p.childNodes.indexOf(this);
            if (idx >= 0) {
              this.parentNode = null;
              fresh.parentNode = p;
              p.childNodes[idx] = fresh;
            }
          },
          remove() {
            if (!this.parentNode) return;
            const idx = this.parentNode.childNodes.indexOf(this);
            if (idx >= 0) this.parentNode.childNodes.splice(idx, 1);
            this.parentNode = null;
          },
          contains(other) {
            for (let cur = other; cur; cur = cur.parentNode) if (cur === this) return true;
            return false;
          },
          closest(sel) {
            const want = sel.toUpperCase();
            for (let cur = this; cur; cur = cur.parentNode) if (cur.tagName === want) return cur;
            return null;
          },
          querySelectorAll(sel) {
            const wantClass = sel.startsWith(".") ? sel.slice(1) : null;
            const wantTag = !wantClass ? sel.toUpperCase() : null;
            const out = [];
            const walk = n => {
              for (const c of n.childNodes) {
                if ((wantClass && c.classList.contains(wantClass)) || (wantTag && c.tagName === wantTag)) out.push(c);
                walk(c);
              }
            };
            walk(this);
            return out;
          },
          setBoundingClientRect(r) { rect = r; },
          getBoundingClientRect() { return rect; },
          setPointerCapture() {},
          releasePointerCapture() {},
          getContext() { return ctx; },
        };
        return node;
      },
    };
    const body = doc.createElement("body");
    doc.body = body;
    return { win, doc, body };
  };

  const savedGlobals = [
    ["document", Object.getOwnPropertyDescriptor(globalThis, "document")],
    ["window", Object.getOwnPropertyDescriptor(globalThis, "window")],
    ["localStorage", Object.getOwnPropertyDescriptor(globalThis, "localStorage")],
    ["setTimeout", Object.getOwnPropertyDescriptor(globalThis, "setTimeout")],
    ["clearTimeout", Object.getOwnPropertyDescriptor(globalThis, "clearTimeout")],
    ["setInterval", Object.getOwnPropertyDescriptor(globalThis, "setInterval")],
    ["clearInterval", Object.getOwnPropertyDescriptor(globalThis, "clearInterval")],
  ];
  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  const installDom = ({ win, doc }) => {
    Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
    Object.defineProperty(globalThis, "window", { value: win, configurable: true });
    Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
    Object.defineProperty(globalThis, "setTimeout", { value: fakeSetTimeout, configurable: true });
    Object.defineProperty(globalThis, "clearTimeout", { value: fakeClearTimeout, configurable: true });
    Object.defineProperty(globalThis, "setInterval", { value: fakeSetInterval, configurable: true });
    Object.defineProperty(globalThis, "clearInterval", { value: fakeClearInterval, configurable: true });
  };
  t.after(() => {
    for (const [k, d] of savedGlobals) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });

  const ptr = (type, extra) => ({ type, button: 0, isPrimary: true, preventDefault() {}, ...extra });
  const joustLive = { phase: "in_progress", wave: 1, lives: 3, score: 0 };
  const joustOver = { phase: "lost", wave: 1, lives: 0, score: 100 };
  const joustText = "Top\nP.\nRiders\nInfo";

  // Fix 1 (BUG-7 180ms detach window): double refused tap -> detach within 180ms -> flush 180ms -> re-attach paint(same) -> 0 .touch-refused & 0 timers
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const touch = createTouch("joust-flap", { send() {}, active: () => true });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const flapBtn = surface.querySelectorAll("button").find(b => b.childNodes.some(c => c.textContent.includes("Flap")));
    assert.ok(flapBtn);

    timeouts.clear();
    // Invalid tap #1 -> 180ms -> .touch-refused visible & 2200ms timer armed
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    flushTimeouts();
    assert.equal(surface.querySelectorAll(".touch-refused").length, 1);
    assert.equal(timeouts.size, 1);

    // Invalid tap #2 while connected -> cancels 2200ms timer, leaves .touch-refused visible, arms 180ms timer
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.equal(surface.querySelectorAll(".touch-refused").length, 1);
    assert.equal(timeouts.size, 1);

    // Detach root within the 180ms window (e.g. toggling to Text view without stop())
    root.remove();
    assert.equal(root.isConnected, false);

    // Flush 180ms timer -> refuse() must execute detach-cleanup, clearing .touch-refused and painted
    flushTimeouts();
    assert.equal(root.querySelectorAll(".touch-refused").length, 0, "180ms callback while detached must clear stale .touch-refused");
    assert.equal(timeouts.size, 0, "180ms callback while detached must leave 0 timers");

    // Re-attach via paint(surface, sameRecords, sameText) -> 0 .touch-refused & 0 timers
    touch.paint(surface, joustLive, joustText);
    assert.equal(surface.querySelectorAll(".touch-refused").length, 0, "re-attaching same frame must show 0 .touch-refused banners");
    assert.equal(timeouts.size, 0, "zero timers remain after re-attach");

    touch.stop();
    surface.remove();
  }

  // Fix 2 (BUG-10): repeat-button pointer click restores keyboard focus to root.parentNode on BOTH normal repeat clicks AND swallowed Game Over clicks, while keyboard click(detail: 0) does NOT call focus
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    const focusCalls = [];
    surface.focus = opts => focusCalls.push(opts);
    dom.body.append(surface);
    const sent = [];
    let endOnNextLeft = false;
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        if (endOnNextLeft && c[0] === "a") {
          endOnNextLeft = false;
          touch.paint(surface, joustOver, joustText);
        }
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const buttons = surface.querySelectorAll("button");
    const leftBtn = buttons[0];
    const flapBtn = buttons.find(b => b.childNodes.some(c => c.textContent.includes("Flap")));
    assert.equal(leftBtn.getAttribute("aria-label"), "Left");
    assert.ok(flapBtn);

    timeouts.clear();
    intervals.clear();
    // 1) Non-repeat button pointer click restores focus
    root.dispatchEvent({ type: "click", detail: 1, target: flapBtn });
    assert.deepEqual(sent, [["f"]]);
    assert.deepEqual(focusCalls, [{ preventScroll: true }], "non-repeat pointer click restores focus to surface");

    // 2) Normal repeat button pointer click swallows duplicate act() AND still restores focus
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1 }));
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["f"], ["a"]], "repeat button pointer click must not fire act() twice");
    assert.deepEqual(focusCalls, [{ preventScroll: true }, { preventScroll: true }], "normal repeat button pointer click must restore focus to surface");

    // 3) Keyboard click(detail: 0) on repeat button fires act() and does NOT call focus
    root.dispatchEvent({ type: "click", detail: 0, target: leftBtn });
    assert.deepEqual(sent, [["f"], ["a"], ["a"]], "keyboard click(detail: 0) on repeat button fires act()");
    assert.equal(focusCalls.length, 2, "keyboard click(detail: 0) must NOT call surface.focus()");

    // 4) Swallowed Game Over reused-button pointer click suppresses ["reset"] AND still restores focus
    endOnNextLeft = true;
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 2 }));
    assert.equal(surface.querySelectorAll("button")[0], leftBtn, "patch() reused button in-place as Play again");
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 2 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["f"], ["a"], ["a"], ["a"]], "swallowed Game Over click must NOT fire reset");
    assert.deepEqual(
      focusCalls,
      [{ preventScroll: true }, { preventScroll: true }, { preventScroll: true }],
      "swallowed Game Over reused-button pointer click must still restore focus to surface",
    );

    // 5) Keyboard click(detail: 0) on Play again fires ["reset"] and does NOT call focus
    root.dispatchEvent({ type: "click", detail: 0, target: leftBtn });
    assert.deepEqual(sent, [["f"], ["a"], ["a"], ["a"], ["reset"]]);
    assert.equal(focusCalls.length, 3, "keyboard click(detail: 0) on Play again must NOT call surface.focus()");

    touch.stop();
    surface.remove();
  }

  // Fix 3 (BUG-11): right-click chord (button: 2) or hidden-tab pointerdown during primary repeat->Game Over press does NOT clear swallowedNodes
  {
    const dom = makeDom();
    installDom(dom);
    setPadStyle("dpad");
    const surface = dom.doc.createElement("div");
    dom.body.append(surface);
    const sent = [];
    let touch;
    touch = createTouch("joust-flap", {
      send: c => {
        sent.push(c);
        if (c[0] === "a") touch.paint(surface, joustOver, joustText);
      },
      active: () => true,
    });
    touch.paint(surface, joustLive, joustText);
    const root = surface.childNodes[0];
    const leftBtn = surface.querySelectorAll("button")[0];
    assert.equal(leftBtn.getAttribute("aria-label"), "Left");

    timeouts.clear();
    intervals.clear();
    // Primary pointerdown triggers sync Game Over (reusing leftBtn as Play again)
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 1, button: 0 }));
    assert.equal(surface.querySelectorAll("button")[0], leftBtn);
    assert.deepEqual(sent, [["a"]]);

    // Right-click chord (button: 2) before primary pointerup + click(detail: 1) must NOT clear swallowedNodes
    root.dispatchEvent(ptr("pointerdown", { target: leftBtn, pointerId: 2, button: 2, isPrimary: false }));
    root.dispatchEvent(ptr("pointerup", { target: leftBtn, pointerId: 1, button: 0 }));
    root.dispatchEvent({ type: "click", detail: 1, target: leftBtn });
    assert.deepEqual(sent, [["a"]], "right-click chord must not defeat primary click-through suppression");

    // Hidden-tab pointerdown also must NOT clear swallowedNodes
    sent.length = 0;
    touch.paint(surface, joustLive, joustText);
    const btn2 = surface.querySelectorAll("button")[0];
    root.dispatchEvent(ptr("pointerdown", { target: btn2, pointerId: 3, button: 0 }));
    dom.doc.hidden = true;
    root.dispatchEvent(ptr("pointerdown", { target: btn2, pointerId: 4, button: 0 }));
    dom.doc.hidden = false;
    root.dispatchEvent(ptr("pointerup", { target: btn2, pointerId: 3, button: 0 }));
    root.dispatchEvent({ type: "click", detail: 1, target: btn2 });
    assert.deepEqual(sent, [["a"]], "hidden-document pointerdown must not clear swallowedNodes");

    // Fresh intentional primary tap DOES fire ["reset"]
    root.dispatchEvent(ptr("pointerdown", { target: btn2, pointerId: 5, button: 0 }));
    root.dispatchEvent(ptr("pointerup", { target: btn2, pointerId: 5, button: 0 }));
    root.dispatchEvent({ type: "click", detail: 1, target: btn2 });
    assert.deepEqual(sent, [["a"], ["reset"]], "fresh primary tap after swallowed click fires reset");

    touch.stop();
    surface.remove();
  }

  // Fix 4 (Finding 2): edgeAt rejects out-of-box & finite-overflow coordinates while preserving valid outer-border margin taps
  {
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 100 }, 50, 5000), null, "far below canvas returns null");
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 100 }, -500, 50), null, "far left of canvas returns null");
    assert.equal(edgeAt(4, { left: 0, top: 0, width: 100, height: 1e-308 }, 50, 100), null, "subnormal height overflow to Infinity returns null");
    assert.equal(edgeAt(4, { left: 0, top: -1e308, width: 100, height: 100 }, 50, 1e308), null, "y - box.top overflow to Infinity returns null");
    assert.equal(edgeAt(4, { left: -1e308, top: 0, width: 100, height: 100 }, 1e308, 50), null, "x - box.left overflow to Infinity returns null");

    // Outer-border margin taps inside [-pad, n + pad] remain preserved
    const square = { left: 0, top: 0, width: 570, height: 570 };
    assert.deepEqual(edgeAt(5, square, 35 + 250, 10), ["h", 0, 2], "top outer-border margin tap (v = -0.25) preserved");
    assert.deepEqual(edgeAt(5, square, 10, 35 + 250), ["v", 2, 0], "left outer-border margin tap (u = -0.25) preserved");
    assert.deepEqual(edgeAt(5, square, 560, 35 + 250), ["v", 2, 5], "right outer-border margin tap (u = 5.25) preserved");
    assert.deepEqual(edgeAt(5, square, 35 + 250, 560), ["h", 5, 2], "bottom outer-border margin tap (v = 5.25) preserved");
  }
});

test("oracle: touch/view watch(canvas) isolates pointerId, cleans up on off-canvas pointerup/blur/lostpointercapture/stop(), and guards negative DPR in drawLoop/drawTiles", async t => {
  const makeTarget = () => {
    const listeners = new Map();
    return {
      addEventListener(type, fn, opts) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        const set = listeners.get(type);
        const entry = { fn };
        set.add(entry);
        if (opts?.signal) {
          if (opts.signal.aborted) set.delete(entry);
          else opts.signal.addEventListener("abort", () => set.delete(entry), { once: true });
        }
      },
      removeEventListener(type, fn) {
        const set = listeners.get(type);
        if (!set) return;
        for (const entry of [...set]) if (entry.fn === fn) set.delete(entry);
      },
      dispatchEvent(ev) {
        const set = listeners.get(ev.type);
        if (set) for (const entry of [...set]) entry.fn(ev);
        return true;
      },
      listenerCount(type) {
        if (type) return listeners.get(type)?.size ?? 0;
        let n = 0;
        for (const set of listeners.values()) n += set.size;
        return n;
      },
    };
  };

  const win = { ...makeTarget(), setTimeout: () => 1, clearTimeout() {}, setInterval: () => 1, clearInterval() {} };
  const doc = {
    ...makeTarget(),
    hidden: false,
    defaultView: win,
    createElement(tag) {
      const target = makeTarget();
      const attrs = new Map();
      const classes = new Set();
      let rect = { left: 0, top: 0, width: 200, height: 200 };
      const ctx = new Proxy({}, { get: (o, k) => o[k] ?? (() => {}) });
      const node = {
        ...target,
        tagName: tag.toUpperCase(),
        nodeName: tag.toUpperCase(),
        textContent: "",
        width: 0,
        height: 0,
        clientWidth: 360,
        _throwOnCapture: false,
        dataset: {},
        style: { setProperty() {}, removeProperty() {} },
        classList: {
          add(...xs) { for (const x of xs) if (x) classes.add(x); },
          remove(...xs) { for (const x of xs) classes.delete(x); },
          toggle(x, f) { const on = f === undefined ? !classes.has(x) : Boolean(f); if (on) classes.add(x); else classes.delete(x); return on; },
          contains: x => classes.has(x),
        },
        get className() { return [...classes].join(" "); },
        set className(v) { classes.clear(); for (const c of String(v).split(/\s+/)) if (c) classes.add(c); },
        childNodes: [],
        parentNode: null,
        ownerDocument: doc,
        isConnected: true,
        setAttribute(k, v) { attrs.set(k, String(v)); },
        getAttribute(k) { return attrs.get(k) ?? null; },
        removeAttribute(k) { attrs.delete(k); },
        append(...kids) { for (const c of kids) if (c) { c.parentNode = node; node.childNodes.push(c); } },
        replaceChildren(...kids) { for (const c of node.childNodes) c.parentNode = null; node.childNodes = []; node.append(...kids); },
        remove() { if (node.parentNode) { node.parentNode.childNodes = node.parentNode.childNodes.filter(c => c !== node); node.parentNode = null; } },
        setPointerCapture() { if (node._throwOnCapture) throw new Error("capture denied"); },
        getBoundingClientRect: () => rect,
        setBoundingClientRect(r) { rect = r; },
        getContext: () => ctx,
        closest: () => null,
        querySelector(sel) {
          const stack = [...node.childNodes];
          while (stack.length) {
            const cur = stack.shift();
            if (sel === "canvas" && cur.tagName === "CANVAS") return cur;
            stack.push(...(cur.childNodes ?? []));
          }
          return null;
        },
      };
      return node;
    },
  };

  const oldDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  const oldWin = Object.getOwnPropertyDescriptor(globalThis, "window");
  const oldDpr = Object.getOwnPropertyDescriptor(globalThis, "devicePixelRatio");
  Object.defineProperty(globalThis, "document", { value: doc, configurable: true });
  Object.defineProperty(globalThis, "window", { value: win, configurable: true });
  t.after(() => {
    if (oldDoc) Object.defineProperty(globalThis, "document", oldDoc);
    else delete globalThis.document;
    if (oldWin) Object.defineProperty(globalThis, "window", oldWin);
    else delete globalThis.window;
    if (oldDpr) Object.defineProperty(globalThis, "devicePixelRatio", oldDpr);
    else delete globalThis.devicePixelRatio;
  });

  // 1. Drag board (falling-sand-lab): capture throws + off-canvas window pointerup/blur/lostpointercapture + multi-touch + stop()
  {
    const sent = [];
    const surface = doc.createElement("div");
    const touch = createTouch("falling-sand-lab", { send: cmds => sent.push(cmds), active: () => true });
    const rows = Array.from({ length: 10 }, () => "          ");
    touch.paint(surface, { element: "sand", brush: 1, rows, seed: 1 }, "sand");
    const canvas = surface.querySelector("canvas");
    assert.ok(canvas);
    canvas._throwOnCapture = true;
    canvas.setBoundingClientRect({ left: 0, top: 0, width: 200, height: 200 });

    // Down(1) -> off-canvas window pointerup(1) -> move(2, buttons:1) must emit 0 paints
    canvas.dispatchEvent({ type: "pointerdown", button: 0, pointerId: 1, clientX: 25, clientY: 25, view: win });
    assert.equal(sent.length, 1);
    win.dispatchEvent({ type: "pointerup", pointerId: 1, clientX: 600, clientY: 600 });
    assert.equal(win.listenerCount(), 0, "window board listeners detached after off-canvas pointerup");
    canvas.dispatchEvent({ type: "pointermove", pointerId: 2, buttons: 1, clientX: 110, clientY: 110 });
    assert.equal(sent.length, 1, "no spurious paint after off-canvas pointerup");

    // Multi-touch: finger 1 (id=10) holds & drags while foreign finger 2 (id=11) lifts -> finger 1 keeps painting
    canvas.dispatchEvent({ type: "pointerdown", button: 0, pointerId: 10, clientX: 10, clientY: 10, view: win });
    const afterDown10 = sent.length;
    canvas.dispatchEvent({ type: "pointerdown", button: 0, pointerId: 11, clientX: 150, clientY: 150, view: win });
    canvas.dispatchEvent({ type: "pointerup", pointerId: 11, clientX: 150, clientY: 150 });
    win.dispatchEvent({ type: "pointerup", pointerId: 11, clientX: 600, clientY: 600 });
    canvas.dispatchEvent({ type: "pointermove", pointerId: 10, buttons: 1, clientX: 70, clientY: 70 });
    assert.equal(sent.length, afterDown10 + 1, "finger 1 continues painting after foreign finger 2 lifts");

    // stop() clears active boardPress & detaches window listeners so subsequent move paints nothing
    touch.stop();
    assert.equal(win.listenerCount(), 0, "stop() detaches active board window listeners");
    canvas.dispatchEvent({ type: "pointermove", pointerId: 10, buttons: 1, clientX: 130, clientY: 130 });
    assert.equal(sent.length, afterDown10 + 1, "stop() clears boardPress/brush");
  }

  // 2. Tap board (missile-command): off-canvas window pointerup clears start so later outside-originated pointerup(2) emits 0 commands
  {
    const sent = [];
    const surface = doc.createElement("div");
    const touch = createTouch("missile-command", { send: cmds => sent.push(cmds), active: () => true });
    touch.paint(surface, {
      phase: "in_progress",
      wave: 1,
      score: 150,
      cities: [true, true, true, true, true, true],
      silos: [true, true, true],
      ammo: [10, 10, 10],
      board: [
        "....v.......V....",
        ".................",
        "........+........",
        ".....^.....*.....",
        ".................",
        "A..C..C.A.C..C..A",
        "=================",
      ],
    }, "MISSILE COMMAND");
    const canvas = surface.querySelector("canvas");
    assert.ok(canvas);
    canvas.setBoundingClientRect({ left: 0, top: 0, width: 200, height: 200 });
    canvas.dispatchEvent({ type: "pointerdown", button: 0, pointerId: 1, clientX: 100, clientY: 100, view: win });
    win.dispatchEvent({ type: "pointerup", pointerId: 1, clientX: 600, clientY: 600 });
    canvas.dispatchEvent({ type: "pointerup", pointerId: 2, clientX: 101, clientY: 100 });
    assert.deepEqual(sent, [], "outside-originated pointerup after off-canvas lift must emit 0 commands");
    touch.stop();
  }

  // 3. Negative / NaN devicePixelRatio in drawLoop (slitherlink) & drawTiles (falling-sand-lab) produces positive finite canvas dims
  for (const badDpr of [-2, 0, NaN, Infinity]) {
    Object.defineProperty(globalThis, "devicePixelRatio", { value: badDpr, configurable: true });
    const surface = doc.createElement("div");
    const sl = createTouch("slitherlink", { send: () => {}, active: () => true });
    sl.paint(surface, {
      size: 4,
      clues: ["....", "....", "....", "...."],
      h_edges: ["....", "....", "....", "....", "...."],
      v_edges: [".....", ".....", ".....", "....."],
      moves: 0,
      won: false,
      seed: 1,
    }, "sl");
    const loopCanvas = surface.querySelector("canvas");
    assert.ok(loopCanvas && Number.isFinite(loopCanvas.width) && loopCanvas.width > 0 && loopCanvas.height > 0, `drawLoop dpr=${badDpr}`);
    sl.stop();

    const fs = createTouch("falling-sand-lab", { send: () => {}, active: () => true });
    fs.paint(surface, { element: "sand", brush: 1, rows: ["    ", "    ", "    ", "    "], seed: 1 }, "fs");
    const tileCanvas = surface.querySelector("canvas");
    assert.ok(tileCanvas && Number.isFinite(tileCanvas.width) && tileCanvas.width > 0 && tileCanvas.height > 0, `drawTiles dpr=${badDpr}`);
    fs.stop();
  }
});


test("Canopy Courier names canonical swing, steer and terminal actions", () => {
  const r={pod:0,ticks:0,score:0,app_result:{outcome:"in_progress"}};
  const text="CANOPY COURIER\nVine A3 E2\n|. @ .|\nQueued: none\nBeats: 0/48\nPump W";
  const live=touchScreen("canopy-courier",r,text);
  const commands=s=>Object.fromEntries(touchItems(s).map(i=>[i.t,itemCommands(i)]));
  assert.deepEqual(commands(live),{Pump:["w"],Brake:["s"],Release:["x"],Left:["a"],Right:["d"],Help:["help"],Reset:["reset"]});
  assert.deepEqual(touchBoards(live)[0].rows,[".@."]);
  assert.deepEqual(commands(touchScreen("canopy-courier",{...r,app_result:{outcome:"fell"}},text)),{Next:["next"],Help:["help"],Reset:["reset"]});
});

test("Dragon Inn Door offers only the guest's end-of-run actions on touch screens", () => {
  const id = "dragon-inn-door";
  const end = { day: 31, score: 420, grade: "C", phase: "lost", buttons: ["next", "reset", "hint", "help", "undo"] };
  const lost = touchScreen(id, end, "Day 31 | Inn | Game over");
  assert.match(lost.status, /Game over.*31.*420.*Grade C/);
  const choices = touchItems(lost);
  assert.equal(choices[0].t, "Try again");
  assert.deepEqual(choices.flatMap(itemCommands), ["next", "undo", "reset", "hint", "help"]);
  for (const item of choices.filter(x => ["undo", "hint"].includes(x.do))) assert.match(item.sub, /25 points/);
  const won = touchScreen(id, { ...end, phase: "won", buttons: ["next", "reset", "help"] }, "Actions: attack");
  assert.match(won.status, /Victory/);
  assert.equal(touchItems(won)[0].t, "Harder rematch");
  assert.deepEqual(touchItems(won).flatMap(itemCommands), ["next", "reset", "help"]);
  const help = touchScreen(id, end, "--- COMMANDS ---\n  next | rematch");
  assert.match(help.shown, /rematch/);
  const resumed = touchScreen(id, { phase: "in_progress", day: 1 }, "Day 1 | Inn |");
  const actions = touchItems(resumed).flatMap(itemCommands);
  assert.ok(actions.includes("talk") && actions.includes("nextday") && !actions.includes("next"));
});

test("Sundial Sprint replaces steering and dash with Next after either result", () => {
  const commands = outcome => {
    const r = { ticks: 0, heat: 0, score: 0, app_result: { outcome } };
    const screen = touchScreen("sundial-sprint", r, "Dial\nQueued: -\nButtons: [CW]");
    assert.equal(screen.shown, "Dial\nQueued: -");
    return Object.fromEntries(touchItems(screen).map(item => [item.t, itemCommands(item)]));
  };
  assert.deepEqual(commands("in_progress"), {
    CCW: ["a"], Hold: ["s"], CW: ["d"], Dash: ["x"], Help: ["help"], Reset: ["reset"],
  });
  for (const outcome of ["finished", "scorched"]) {
    assert.deepEqual(commands(outcome), { Next: ["next"], Help: ["help"], Reset: ["reset"] });
  }
});

test("oracle: M2 F5 resolveTouchStickRepeat defaults directional sticks to non-zero repeat while honoring explicit 0 and stickRelease", async () => {
  const { resolveTouchStickRepeat, DEFAULT_TOUCH_STICK_REPEAT_MS } = await import("../player/touch/view.mjs");
  assert.equal(resolveTouchStickRepeat({ stick: "4way" }), DEFAULT_TOUCH_STICK_REPEAT_MS);
  assert.ok(DEFAULT_TOUCH_STICK_REPEAT_MS > 0);
  assert.equal(resolveTouchStickRepeat({ stick: "4way", repeat: 180 }), 180);
  assert.equal(resolveTouchStickRepeat({ stick: "4way", repeat: 0 }), 0);
  assert.equal(resolveTouchStickRepeat({ stick: "8way", stickRelease: true }), 0);
  assert.equal(resolveTouchStickRepeat({ stick: "8way", stickRelease: true, repeat: 150 }), 0);
});

test("oracle: M2 F8 touch/view exposes Cmd toggle and submits custom commands when screen has no field", async () => {
  const { createTouch } = await import("../player/touch/view.mjs");
  const { touchScreen } = await import("../player/touch/view.mjs");
  assert.ok(touchScreen("sundial-sprint", { ticks: 0, heat: 0, score: 0, app_result: { outcome: "in_progress" } }, "Dial\nQueued: -"));
  const sent = [];
  const makeEl = (tag) => {
    const attrs = new Map();
    const listeners = new Map();
    const el = {
      tagName: tag.toUpperCase(),
      nodeName: tag.toUpperCase(),
      localName: tag.toLowerCase(),
      className: "",
      textContent: "",
      value: "",
      attributes: [],
      childNodes: [],
      children: [],
      parentNode: null,
      isConnected: true,
      dataset: {},
      style: { setProperty() {} },
      replaceWith(next) {
        if (!el.parentNode) return;
        const idx = el.parentNode.childNodes.indexOf(el);
        if (idx >= 0) {
          next.parentNode = el.parentNode;
          el.parentNode.childNodes[idx] = next;
          el.parentNode.children[idx] = next;
        }
        el.parentNode = null;
      },
      remove() {
        if (!el.parentNode) return;
        el.parentNode.childNodes = el.parentNode.childNodes.filter(c => c !== el);
        el.parentNode.children = el.parentNode.children.filter(c => c !== el);
        el.parentNode = null;
      },
      classList: {
        _set: new Set(),
        add(c) { this._set.add(c); },
        remove(c) { this._set.delete(c); },
        toggle(c, on) { const next = on === undefined ? !this._set.has(c) : Boolean(on); if (next) this._set.add(c); else this._set.delete(c); return next; },
        contains(c) { return this._set.has(c) || el.className.split(/\s+/).includes(c); },
      },
      setAttribute(k, v) { attrs.set(k, String(v)); },
      getAttribute(k) { return attrs.get(k) ?? null; },
      removeAttribute(k) { attrs.delete(k); },
      append(...nodes) { for (const n of nodes) { if (n) { n.parentNode = el; el.childNodes.push(n); el.children.push(n); } } },
      replaceChildren(...nodes) { el.childNodes = []; el.children = []; el.append(...nodes); },
      addEventListener(t, fn) { if (!listeners.has(t)) listeners.set(t, []); listeners.get(t).push(fn); },
      removeEventListener() {},
      contains(target) {
        if (target === el) return true;
        return el.childNodes.some(c => c?.contains?.(target));
      },
      dispatch(t, ev = {}) { for (const fn of listeners.get(t) ?? []) fn({ target: el, preventDefault() {}, ...ev }); },
      closest(sel) {
        if (sel === "button" && el.tagName === "BUTTON") return el;
        return el.parentNode?.closest?.(sel) ?? null;
      },
      querySelector(sel) {
        const match = (n) => {
          if (sel === "input" && n.tagName === "INPUT") return n;
          if (sel.startsWith(".") && n.className?.split(/\s+/).includes(sel.slice(1))) return n;
          if (sel.includes(" ")) {
            const [a, b] = sel.split(" ");
            const found = match(n);
            if (found && n.className?.split(/\s+/).includes(a.replace(/^\./, ""))) return n.querySelector(b);
          }
          for (const c of n.childNodes ?? []) {
            const r = c.querySelector?.(sel);
            if (r) return r;
          }
          return null;
        };
        if (sel === ".touch-cmd-field input") {
          const form = el.querySelector(".touch-cmd-field");
          return form?.querySelector("input") ?? null;
        }
        return match(el);
      },
      focus() {},
    };
    return el;
  };
  const doc = { createElement: makeEl, hidden: false, defaultView: { setTimeout, clearTimeout, addEventListener() {}, removeEventListener() {} } };
  const surface = makeEl("div");
  surface.ownerDocument = doc;
  const prevDoc = globalThis.document;
  globalThis.document = doc;
  try {
    const view = createTouch("sundial-sprint", { send: cmds => sent.push(...cmds), active: () => true });
    view.paint(surface, { ticks: 0, heat: 0, score: 0, app_result: { outcome: "in_progress" } }, "Dial\nQueued: -");
    const root = surface.childNodes[0];
    const toggleBtn = root.querySelector(".touch-cmd-toggle");
    assert.ok(toggleBtn, "Cmd toggle button must render when screen has no field");
    assert.equal(toggleBtn.textContent, "Cmd");
    assert.equal(root.querySelector(".touch-cmd-field"), null, "collapsed by default");

    // Click Cmd toggle -> opens form
    root.dispatch("click", { target: toggleBtn, detail: 1 });
    const form = root.querySelector(".touch-cmd-field");
    assert.ok(form, "Cmd form opens after clicking toggle");
    const input = form.querySelector("input");
    assert.ok(input);
    input.value = "custom word";
    root.dispatch("submit", { target: form });
    assert.deepEqual(sent, ["custom word"]);
    assert.equal(input.value, "");
    view.stop();
  } finally {
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
  }
});

test("oracle: M5 new game touch screens expose real commands and field inputs", () => {
  const mini = touchScreen("mini-crossword", {
    puzzle_index: 1, puzzle_count: 16, filled: 4, open: 17,
    strikes: 0, strike_limit: 12, reveals: 0, reveal_cap: 5,
    hints: 0, hint_cap: 3, round: 1, streak: 0, score: 0, solved: false, failed: false,
  }, "Grid\nButtons: [Hint] [Check]", {});
  assert.ok(mini.field, "mini-crossword exposes a text input field");
  const miniCmds = touchItems(mini).flatMap(itemCommands);
  assert.ok(miniCmds.includes("hint") && miniCmds.includes("check") && miniCmds.includes("turn"));

  const sky = touchScreen("sky-courier", {
    port: 0, pet: 0, voyage: 1, flights: 0, credits: 20, goal: 100, capacity: 4,
    cargo: [0, 0, 0], delivered: [0, 0, 0], required: [2, 2, 2], prices: [5, 10, 20],
    hints: 0, won: false, grade: "-", app_result: { outcome: "in_progress" },
  }, "Sky Courier\nButtons: [buy food]", {});
  const skyCmds = touchItems(sky).flatMap(itemCommands);
  assert.ok(skyCmds.includes("buy food") && skyCmds.includes("fly ember") && skyCmds.includes("pet 1"));

  const q4 = touchScreen("quarry-four", {
    p1: 0, p2: 0, p3: 0, p4: 0, turns: 0, moves_left: 49, outcome: "in_progress",
    seat: 1, cpu: false, humans: 1, difficulty: 1, threat: false,
  }, "Quarry Four", {});
  const q4Cmds = touchItems(q4).flatMap(itemCommands);
  assert.ok(q4Cmds.includes("a") && q4Cmds.includes("x") && q4Cmds.includes("d") && q4Cmds.includes("h"));

  const drift = touchScreen("drift-salvage", {
    fuel: 24, ticks: 0, cargo: 0, sector: 1, hints: 0, grade: "-",
    app_result: { outcome: "in_progress" },
  }, "Drift Salvage", {});
  assert.ok(drift.groups.some(g => g.kind === "pad" && g.stick === "4way" && g.stickRelease === true));
  const driftCmds = touchItems(drift).flatMap(itemCommands);
  assert.ok(driftCmds.includes("coast") && driftCmds.includes("tick") && driftCmds.includes("hint"));

  const eq = touchScreen("eight-queens", {
    queens: 2, conflicts: 0, found: 0, moves: 2, hints: 0, score: 980, round: 1, banked: 0,
    app_result: { outcome: "in_progress" },
  }, "Eight Queens", {});
  const eqCmds = touchItems(eq).flatMap(itemCommands);
  assert.ok(eqCmds.includes("h") && eqCmds.includes("undo") && eqCmds.includes("restart"));

  const tb = touchScreen("twelve-bridges", {
    turns: 0, draws: 0, bridges: 12, score_a: 0, score_b: 0, streak: 0, grade: "-", cpu: false,
    app_result: { outcome: "in_progress" },
  }, "Twelve Bridges", {});
  const tbCmds = touchItems(tb).flatMap(itemCommands);
  assert.ok(tbCmds.includes("a") && tbCmds.includes("x") && tbCmds.includes("d") && tbCmds.includes("cpu"));

  const wsRec = {
    board: "A".repeat(100), words: ["ROCKET"], found: [], selected: [], won: false,
    score: 0, mistakes: 0, hints: 0,
  };
  const ws = touchScreen("word-search", wsRec, "Word Search", { start: 0 });
  assert.ok(ws.field, "word-search exposes select text input");
  assert.equal(ws.cells.items.length, 100);
  assert.equal(ws.cells.items[5].do, "select 0 5");

  const chomper = touchScreen("chomper-maze", {
    stage: 1, stage_count: 5, stage_name: "Pebble Hall", score: 10, best_score: 100,
    lives: 3, power: 0, pellets_left: 16, turns: 1, phase: "in_progress", grade: "D",
  }, "Chomper Maze", {});
  assert.ok(chomper.groups.some(g => g.kind === "pad" && g.stick === "4way" && g.repeat === 160));
  assert.ok(touchItems(chomper).flatMap(itemCommands).includes("trace"));

  const td = touchScreen("tunnel-digger", {
    tick: 1, level: 1, score: 0, lives: 3, phase: "in_progress", hints: 0, undos: 0,
  }, "Tunnel Digger", {});
  assert.ok(td.groups.some(g => g.kind === "pad" && g.stick === "4way" && g.repeat === 160));
  assert.ok(touchItems(td).flatMap(itemCommands).includes("pump"));

  const rc = touchScreen("river-crossing", {
    phase: "in_progress", level: 1, difficulty: 1, score: 0,
    fields: [{ name: "homes", value: 0 }, { name: "lives", value: 3 }, { name: "beats", value: 0 }],
  }, "River Crossing", {});
  assert.ok(rc.groups.some(g => g.kind === "pad" && g.stick === "4way" && g.repeat === 180));
  assert.ok(touchItems(rc).flatMap(itemCommands).includes("wait"));
});


