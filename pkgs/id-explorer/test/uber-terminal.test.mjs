import assert from "node:assert/strict";
import test from "node:test";
import {
  applyDirectTerminalResultMessage,
  createTerminal,
  isTerminalHotkey,
  STICK_REPEAT_KEY,
  TERMINAL_HEIGHT_KEY,
  TERMINAL_POSITION_KEY,
  UBER_NAV_ITEMS,
  UBER_TERMINAL_TABS,
} from "../player/default-controls.mjs";

function makeFakeDom() {
  const storageMap = new Map();
  const makeEl = (tag) => {
    const listeners = new Map();
    const attrs = new Map();
    const classes = new Set();
    const el = {
      tagName: tag.toUpperCase(),
      type: "",
      value: "",
      placeholder: "",
      href: "",
      hidden: false,
      disabled: false,
      isConnected: true,
      children: [],
      dataset: {},
      style: {},
      offsetWidth: 420,
      offsetHeight: 340,
      _text: "",
      get textContent() { return this._text; },
      set textContent(v) {
        this._text = String(v ?? "");
        if (this._text === "") this.children = [];
      },
      get className() { return [...classes].join(" "); },
      set className(v) {
        classes.clear();
        for (const c of String(v || "").split(/\s+/).filter(Boolean)) classes.add(c);
      },
      classList: {
        add: (...cs) => cs.forEach((c) => classes.add(c)),
        remove: (...cs) => cs.forEach((c) => classes.delete(c)),
        contains: (c) => classes.has(c),
        toggle: (c, force) => {
          const on = force === undefined ? !classes.has(c) : Boolean(force);
          if (on) classes.add(c); else classes.delete(c);
          return on;
        },
      },
      setAttribute(k, v) { attrs.set(k, String(v)); },
      getAttribute(k) { return attrs.get(k) ?? null; },
      append(...nodes) {
        for (const n of nodes) {
          if (n && typeof n === "object") {
            n.parentNode = this;
            this.children.push(n);
          }
        }
      },
      remove() {
        this.isConnected = false;
        if (this.parentNode) {
          this.parentNode.children = this.parentNode.children.filter((c) => c !== this);
        }
      },
      contains(target) {
        if (target === this) return true;
        return this.children.some((c) => c.contains?.(target));
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener(type, fn) {
        if (!listeners.has(type)) return;
        listeners.set(type, listeners.get(type).filter((f) => f !== fn));
      },
      dispatch(type, event = {}) {
        const e = { type, target: this, preventDefault() { this.defaultPrevented = true; }, stopPropagation() {}, ...event };
        for (const fn of [...(listeners.get(type) || [])]) fn(e);
        if (type === "click" && typeof this.onclick === "function") this.onclick(e);
        return e;
      },
      focus() { doc.activeElement = this; },
      getBoundingClientRect() { return { left: 10, top: 10, width: this.offsetWidth, height: this.offsetHeight }; },
      querySelector(sel) {
        const match = (node) => {
          if (sel.startsWith(".") && node.classList.contains(sel.slice(1))) return true;
          if (sel.startsWith("[") && sel.endsWith("]")) {
            const [k, v] = sel.slice(1, -1).split("=");
            const actual = node.getAttribute(k);
            return v ? actual === v.replace(/^"|"$/g, "") : actual !== null;
          }
          return node.tagName.toLowerCase() === sel.toLowerCase();
        };
        const stack = [...this.children];
        while (stack.length) {
          const cur = stack.shift();
          if (match(cur)) return cur;
          stack.push(...cur.children);
        }
        return null;
      },
      querySelectorAll(sel) {
        const out = [];
        const match = (node) => {
          if (sel.startsWith(".")) return node.classList.contains(sel.slice(1));
          return node.tagName.toLowerCase() === sel.toLowerCase();
        };
        const walk = (node) => {
          for (const c of node.children) {
            if (match(c)) out.push(c);
            walk(c);
          }
        };
        walk(this);
        return out;
      },
    };
    return el;
  };

  const docListeners = new Map();
  const body = makeFakeDomBody(makeEl);
  const win = {
    innerWidth: 1280,
    innerHeight: 800,
    addEventListener() {},
    removeEventListener() {},
    location: { href: "" },
  };
  const doc = {
    body,
    activeElement: body,
    defaultView: win,
    createElement: makeEl,
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      if (!docListeners.has(type)) return;
      docListeners.set(type, docListeners.get(type).filter((f) => f !== fn));
    },
  };
  const localStorage = {
    getItem: (k) => (storageMap.has(k) ? storageMap.get(k) : null),
    setItem: (k, v) => storageMap.set(k, String(v)),
    removeItem: (k) => storageMap.delete(k),
    get length() { return storageMap.size; },
    key: (i) => [...storageMap.keys()][i] ?? null,
  };
  return { doc, win, localStorage, storageMap };
}

function makeFakeDomBody(makeEl) {
  return makeEl("body");
}

test("UBER_TERMINAL_TABS defines all 8 required Universal Cmd modes and nav includes atlas-notes & meeting-planner", () => {
  assert.deepEqual(
    UBER_TERMINAL_TABS.map((t) => t.id),
    ["commands", "apps", "chat", "forums", "notifications", "activity", "graph", "settings"],
  );
  const hrefs = UBER_NAV_ITEMS.map((i) => i.href);
  assert.ok(hrefs.some((h) => h.includes("atlas-notes")), "Apps nav must include atlas-notes");
  assert.ok(hrefs.some((h) => h.includes("meeting-planner")), "Apps nav must include meeting-planner");
});

test("isTerminalHotkey handles Ctrl+K/Cmd+K everywhere and ignores backtick inside editable elements", () => {
  const inputTarget = { tagName: "INPUT", isContentEditable: false };
  const textareaTarget = { tagName: "TEXTAREA", isContentEditable: false };
  const editableTarget = { tagName: "DIV", isContentEditable: true };
  const bodyTarget = { tagName: "BODY", isContentEditable: false };

  assert.equal(isTerminalHotkey({ key: "k", ctrlKey: true, target: inputTarget }), true);
  assert.equal(isTerminalHotkey({ key: "K", metaKey: true, target: textareaTarget }), true);
  assert.equal(isTerminalHotkey({ key: "`", target: bodyTarget }), true);
  assert.equal(isTerminalHotkey({ key: "`", target: inputTarget }), false);
  assert.equal(isTerminalHotkey({ key: "`", target: textareaTarget }), false);
  assert.equal(isTerminalHotkey({ key: "`", target: editableTarget }), false);
  assert.equal(isTerminalHotkey({ key: "a", target: bodyTarget }), false);
});

test("createTerminal supports all 7 tabs, search, activity, graph/atlas, discussion, and persisted settings", async () => {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevStorage = globalThis.localStorage;
  const { doc, win, localStorage, storageMap } = makeFakeDom();
  globalThis.document = doc;
  globalThis.window = win;
  globalThis.localStorage = localStorage;

  const sent = [];
  let graphOpened = 0;
  let discussionMounted = null;
  let muted = false;
  let musicEnabled = false;

  try {
    const term = createTerminal({
      send: (cmd) => sent.push(cmd),
      view: () => "ready",
      title: "Cmd",
      appId: "vault",
      loadCatalog: async () => [{ id: "custom-app", title: "Custom Synth", kind: "app" }],
      getRecents: () => [{ path: "/try/player/?app=notebook" }],
      fetchActivity: async () => ({
        offline: false,
        entries: [{ app: "vault", ref_id: "note:1", summary: "Edited architecture note" }],
      }),
      fetchGraph: async ({ q }) => ({
        offline: false,
        nodes: [{ id: "n1", ref: "note:1", label: `Note matching ${q}`, app: "vault" }],
      }),
      fetchAtlas: async () => ({ available: false, hits: [] }),
      onOpenGraph: () => { graphOpened += 1; },
      onOpenDiscussion: (_mount, room) => { discussionMounted = room; return () => {}; },
      getAudio: () => ({
        get muted() { return muted; },
        get musicEnabled() { return musicEnabled; },
        setMuted: (v) => { muted = v; },
        setMusicEnabled: (v) => { musicEnabled = v; },
        play: () => {},
      }),
    });

    assert.equal(term.open, false);
    assert.equal(term.toggle(true), true);
    assert.equal(term.open, true);
    assert.equal(term.activeTab, "commands");

    // Commands tab submit
    const form = term.panel.querySelector(".quake-form");
    const cmdInput = form.querySelector("input");
    cmdInput.value = "look around";
    form.dispatch("submit");
    assert.deepEqual(sent, ["look around"]);

    // Apps tab includes atlas-notes, meeting-planner, recents, and loaded catalog
    term.setTab("apps");
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(term.activeTab, "apps");
    const appsText = term.panel.querySelector(".uber-pane-apps").querySelectorAll("a").map((a) => a.href);
    assert.ok(appsText.some((h) => h.includes("atlas-notes")));
    assert.ok(appsText.some((h) => h.includes("meeting-planner")));
    assert.ok(appsText.some((h) => h.includes("custom-app")));
    assert.ok(appsText.some((h) => h.includes("notebook")));

    // Chat / DM tab mounts discussion
    term.setTab("chat");
    const dockBtn = term.panel.querySelector(".uber-pane-chat").querySelector("button");
    dockBtn.dispatch("click");
    assert.equal(discussionMounted, "vault");

    // Forums tab links to forums & link discussions
    term.setTab("forums");
    const forumLinks = term.panel.querySelector(".uber-pane-forums").querySelectorAll("a").map((a) => a.href);
    assert.ok(forumLinks.some((h) => h.includes("forums")));
    assert.ok(forumLinks.some((h) => h.includes("room=links")));

    // Activity tab fetches and renders entries
    term.setTab("activity");
    const entries = await term.refreshActivity();
    assert.equal(entries.length, 1);
    assert.match(term.panel.querySelector(".uber-pane-activity").querySelector(".uber-item-title").textContent, /Edited architecture note/);

    // Graph / Atlas tab triggers graph explorer and reports honest atlas offline status
    term.setTab("graph");
    const graphPane = term.panel.querySelector(".uber-pane-graph");
    const graphBtns = graphPane.querySelectorAll("button");
    const graphInput = graphPane.querySelector("input");
    graphInput.value = "arch";
    graphBtns[0].dispatch("click");
    await new Promise((r) => setTimeout(r, 10));
    assert.match(graphPane.querySelector(".uber-badge").textContent, /Atlas offline/);
    graphBtns[1].dispatch("click");
    assert.equal(graphOpened, 1);

    // Settings tab persists height, stick repeat prefs, audio toggles, and resets position
    term.setTab("settings");
    term.setHeight(480);
    assert.equal(storageMap.get(TERMINAL_HEIGHT_KEY), "480");
    const settingsPane = term.panel.querySelector(".uber-pane-settings");
    const sBtns = settingsPane.querySelectorAll("button");
    sBtns[0].dispatch("click"); // mute toggle
    assert.equal(muted, true);
    sBtns[1].dispatch("click"); // music toggle
    assert.equal(musicEnabled, true);
    sBtns[3].dispatch("click"); // edge boost toggle
    assert.ok(storageMap.has(STICK_REPEAT_KEY));
    const savedStick = JSON.parse(storageMap.get(STICK_REPEAT_KEY));
    assert.equal(savedStick.edgeBoost, false);
    term.resetPosition();
    assert.equal(storageMap.get(TERMINAL_POSITION_KEY), "");

    term.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.localStorage = prevStorage;
  }
});

test("regression: applyDirectTerminalResultMessage rejects cross-origin/wrong-source and enforces lifetime === 'once' revocation on close", () => {
  const parentWin = { id: "parent" };
  const attackerWin = { id: "attacker" };
  let grants = [];
  let denies = 0;

  // Cross-origin rejected
  const r1 = applyDirectTerminalResultMessage(
    { origin: "https://evil.example", source: parentWin, data: { type: "id-terminal-direct-result", status: "grant", lifetime: "session" } },
    { expectedOrigin: "https://id.test", expectedSource: parentWin, onGrant: (l) => grants.push(l), onDeny: () => denies++ },
  );
  assert.equal(r1.accepted, false);

  // Null origin rejected
  const r2 = applyDirectTerminalResultMessage(
    { origin: "null", source: parentWin, data: { type: "id-terminal-direct-result", status: "grant", lifetime: "session" } },
    { expectedOrigin: "https://id.test", expectedSource: parentWin, onGrant: (l) => grants.push(l), onDeny: () => denies++ },
  );
  assert.equal(r2.accepted, false);

  // Wrong event.source (same origin but not window.parent) rejected
  const r3 = applyDirectTerminalResultMessage(
    { origin: "https://id.test", source: attackerWin, data: { type: "id-terminal-direct-result", status: "grant", lifetime: "session" } },
    { expectedOrigin: "https://id.test", expectedSource: parentWin, onGrant: (l) => grants.push(l), onDeny: () => denies++ },
  );
  assert.equal(r3.accepted, false);
  assert.equal(grants.length, 0);
  assert.equal(denies, 0);

  // Valid parent message with lifetime === "once" unlocks and auto-revokes on terminal close
  const { doc, win, localStorage } = makeFakeDom();
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevStorage = globalThis.localStorage;
  globalThis.document = doc;
  globalThis.window = win;
  globalThis.localStorage = localStorage;
  try {
    let lifetime = null;
    const term = createTerminal({
      sandboxed: true,
      onClose: () => {
        if (lifetime === "once") {
          lifetime = null;
          term.setSandboxed(true);
        }
      },
    });
    assert.equal(term.sandboxed, true);

    const grantedOnce = applyDirectTerminalResultMessage(
      { origin: "https://id.test", source: parentWin, data: { type: "id-terminal-direct-result", status: "grant", lifetime: "once" } },
      {
        expectedOrigin: "https://id.test",
        expectedSource: parentWin,
        onGrant: (l) => { lifetime = l; term.setSandboxed(false); },
        onDeny: () => { lifetime = null; term.setSandboxed(true); },
      },
    );
    assert.equal(grantedOnce.accepted, true);
    assert.equal(grantedOnce.lifetime, "once");
    assert.equal(term.sandboxed, false);

    // Open and close terminal -> once grant must revoke back to sandboxed
    term.toggle(true);
    assert.equal(term.sandboxed, false);
    term.toggle(false);
    assert.equal(term.sandboxed, true, "lifetime === 'once' must re-sandbox when terminal closes");

    // Session grant stays unlocked after close
    const grantedSession = applyDirectTerminalResultMessage(
      { origin: "https://id.test", source: parentWin, data: { type: "id-terminal-direct-result", status: "grant", lifetime: "session" } },
      {
        expectedOrigin: "https://id.test",
        expectedSource: parentWin,
        onGrant: (l) => { lifetime = l; term.setSandboxed(false); },
      },
    );
    assert.equal(grantedSession.lifetime, "session");
    term.toggle(true);
    term.toggle(false);
    assert.equal(term.sandboxed, false, "lifetime === 'session' remains unlocked after close");
    term.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.localStorage = prevStorage;
  }
});

test("regression: setTab('settings') syncs Direct Terminal opt-in button label and aria-pressed from live localStorage", () => {
  // Oracle: switching to the Settings tab while the terminal is open must reflect external writes to id.terminal.direct-optin.v1.
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevStorage = globalThis.localStorage;
  const { doc, win, localStorage } = makeFakeDom();
  globalThis.document = doc;
  globalThis.window = win;
  globalThis.localStorage = localStorage;

  try {
    const term = createTerminal({ title: "Cmd", appId: "super" });
    term.toggle(true);
    assert.equal(term.activeTab, "commands");

    const settingsPane = term.panel.querySelector(".uber-pane-settings");
    const findDirectBtn = () =>
      settingsPane.querySelectorAll("button").find((b) => b.textContent.startsWith("Direct Terminal:"));

    const directBtn = findDirectBtn();
    assert.ok(directBtn, "expected Direct Terminal opt-in button in settings pane");
    assert.equal(directBtn.textContent, "Direct Terminal: Off");
    assert.equal(directBtn.getAttribute("aria-pressed"), "false");

    // External writer (e.g. Super Settings) enables direct opt-in while terminal is on Commands tab
    localStorage.setItem("id.terminal.direct-optin.v1", "1");
    term.setTab("settings");
    assert.equal(directBtn.textContent, "Direct Terminal: Allowed");
    assert.equal(directBtn.getAttribute("aria-pressed"), "true");

    // External writer disables direct opt-in while terminal is on another tab
    term.setTab("commands");
    localStorage.setItem("id.terminal.direct-optin.v1", "0");
    term.setTab("settings");
    assert.equal(directBtn.textContent, "Direct Terminal: Off");
    assert.equal(directBtn.getAttribute("aria-pressed"), "false");

    term.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.localStorage = prevStorage;
  }
});
