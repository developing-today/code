import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { buildIndex, createSearchCombobox, suggest } from "../store/search.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");
const STORE_DIR = resolve(PKG_DIR, "store");

// Minimal deterministic DOM mock for exercising createSearchCombobox in Node without a browser.
function createMockDom() {
  const docListeners = new Map();
  const doc = {
    activeElement: null,
    createElement(tag) {
      return makeElement(tag, doc);
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = docListeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatchPointerdown(target) {
      for (const fn of [...(docListeners.get("pointerdown") ?? [])]) fn({ target });
    },
  };
  return doc;
}

function makeElement(tag, ownerDocument) {
  const attrs = new Map();
  const listeners = new Map();
  const classes = new Set();
  const node = {
    tagName: tag.toUpperCase(),
    ownerDocument,
    id: "",
    value: "",
    hidden: false,
    textContent: "",
    dataset: {},
    children: [],
    parentNode: null,
    get className() {
      return [...classes].join(" ");
    },
    set className(v) {
      classes.clear();
      for (const c of String(v || "").split(/\s+/).filter(Boolean)) classes.add(c);
    },
    classList: {
      add(c) { classes.add(c); },
      remove(c) { classes.delete(c); },
      contains(c) { return classes.has(c); },
    },
    setAttribute(name, value) {
      attrs.set(name, String(value));
      if (name === "id") node.id = String(value);
    },
    getAttribute(name) {
      return attrs.has(name) ? attrs.get(name) : null;
    },
    append(...kids) {
      for (const k of kids) {
        if (!k) continue;
        k.parentNode = node;
        node.children.push(k);
      }
    },
    replaceChildren(...kids) {
      for (const old of node.children) old.parentNode = null;
      node.children = [];
      node.append(...kids);
    },
    contains(target) {
      if (target === node) return true;
      return node.children.some((c) => c.contains?.(target));
    },
    closest(selector) {
      let cur = node;
      while (cur) {
        if (selector === '[role="option"]' && cur.getAttribute("role") === "option") return cur;
        cur = cur.parentNode;
      }
      return null;
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatch(type, extra = {}) {
      let prevented = false;
      let stopped = false;
      const event = {
        type,
        target: node,
        isComposing: false,
        altKey: false,
        ctrlKey: false,
        metaKey: false,
        preventDefault() { prevented = true; },
        stopPropagation() { stopped = true; },
        ...extra,
      };
      for (const fn of [...(listeners.get(type) ?? [])]) fn(event);
      return { prevented, stopped };
    },
  };
  return node;
}

function collectText(node) {
  if (!node) return "";
  return [node.textContent || "", ...(node.children ?? []).map(collectText)].join(" ").trim();
}

function findAllByRole(node, role, out = []) {
  if (!node) return out;
  if (node.getAttribute?.("role") === role) out.push(node);
  for (const child of node.children ?? []) findAllByRole(child, role, out);
  return out;
}

const CATALOG = [
  {
    id: "irc",
    namespace: "id",
    title: "Chat",
    description: "Public room chat channels",
    category: "Social",
    primaryGenre: "social",
    genres: ["social"],
    tags: ["chat"],
    cabinetIcon: "/try/store/cabinet-icons/irc.svg",
  },
  {
    id: "rune-caverns",
    namespace: "id",
    title: "Rune Caverns",
    description: "Turn-based roguelike dungeon crawler",
    category: "Games",
    primaryGenre: "roguelike",
    genres: ["roguelike", "rpg"],
    tags: ["dungeon", "retro"],
    topics: ["fantasy"],
    cabinetIcon: "/try/store/cabinet-icons/rune-caverns.svg",
  },
];

test("oracle: store/index.html, store/store.mjs, and store/store.css implement accessible WAI-ARIA 1.2 comboboxes", () => {
  const html = readFileSync(resolve(STORE_DIR, "index.html"), "utf8");
  const js = readFileSync(resolve(STORE_DIR, "store.mjs"), "utf8");
  const css = readFileSync(resolve(STORE_DIR, "store.css"), "utf8");

  // Both #search and #directory-search preserve IDs and carry WAI-ARIA 1.2 combobox attributes.
  assert.match(html, /id="search"[\s\S]{0,220}role="combobox"/);
  assert.match(html, /id="search"[\s\S]{0,220}aria-autocomplete="list"/);
  assert.match(html, /id="search"[\s\S]{0,220}aria-controls="search-listbox"/);
  assert.match(html, /id="search-listbox"[\s\S]{0,120}role="listbox"/);
  assert.match(html, /id="search-status"[\s\S]{0,120}aria-live="polite"/);

  assert.match(html, /id="directory-search"[\s\S]{0,220}role="combobox"/);
  assert.match(html, /id="directory-search"[\s\S]{0,220}aria-controls="directory-search-listbox"/);
  assert.match(html, /id="directory-search-listbox"[\s\S]{0,120}role="listbox"/);
  assert.match(html, /id="directory-search-status"[\s\S]{0,120}aria-live="polite"/);

  // store.mjs wires both surfaces through store/search.mjs and createSearchCombobox.
  assert.ok(js.includes('from "./search.mjs"'), "store.mjs must import ./search.mjs");
  assert.ok(js.includes("input: $(\"#search\")"), "header #search must use createSearchCombobox");
  assert.ok(js.includes("input: $(\"#directory-search\")"), "directory #directory-search must use createSearchCombobox");
  assert.ok(js.includes("/try/store/api/semantic"), "store.mjs must fetch /try/store/api/semantic");
  assert.ok(js.includes("/try/store/api/atlas"), "store.mjs must fetch /try/store/api/atlas");

  // CSS defines listbox, active option, focus-visible, and forced-colors styles.
  assert.ok(css.includes(".search-listbox"));
  assert.ok(css.includes('.search-option[aria-selected="true"]'));
  assert.ok(css.includes("#search:focus-visible"));
  assert.ok(css.includes("#directory-search:focus-visible"));
});

test("oracle: createSearchCombobox supports keyboard navigation, id: shortcut, filter selection, and never leaks internal IDs", () => {
  const doc = createMockDom();
  const input = doc.createElement("input");
  input.id = "search";
  const listbox = doc.createElement("div");
  listbox.id = "search-listbox";
  const status = doc.createElement("span");
  const idx = buildIndex(CATALOG, { keywords: new Map([["irc", "irc chat messaging"]]) });

  const selectedApps = [];
  const selectedFilters = [];
  const idShortcuts = [];
  const fallbacks = [];

  const combo = createSearchCombobox({
    input,
    listbox,
    status,
    idPrefix: "test-opt",
    getSuggestions: (q) => suggest(idx, q, { appLimit: 5, filterLimit: 5 }),
    onSelectApp: (item) => selectedApps.push(item.id),
    onSelectFilter: (f) => selectedFilters.push(f),
    onIdShortcut: (raw) => idShortcuts.push(raw),
    onFallbackKey: (e) => fallbacks.push(e.key),
    isSignedIn: () => false,
  });

  // 1. Typing "rogue" opens dropdown with Apps and Filters groups in order.
  input.value = "rogue";
  input.dispatch("input");
  assert.equal(combo.isOpen(), true);
  assert.equal(input.getAttribute("aria-expanded"), "true");
  assert.equal(listbox.hidden, false);

  const groups = findAllByRole(listbox, "group");
  assert.equal(groups.length, 2, "unauthenticated must show only Apps and Filters, never Atlas");
  assert.equal(groups[0].children[0].textContent, "Apps");
  assert.equal(groups[1].children[0].textContent, "Filters");
  assert.match(status.textContent, /suggestions? available/);

  // 2. Bare Enter without ArrowDown invokes fallback (preserving #launch focus) and closes dropdown.
  input.dispatch("keydown", { key: "Enter" });
  assert.equal(combo.isOpen(), false);
  assert.deepEqual(fallbacks, ["Enter"]);

  // 3. Re-open via typing, navigate with ArrowDown/ArrowUp, select app via Enter.
  input.value = "rogue";
  input.dispatch("input");
  const down1 = input.dispatch("keydown", { key: "ArrowDown" });
  assert.equal(down1.prevented, true);
  assert.equal(combo.getActiveIndex(), 0);
  assert.equal(input.getAttribute("aria-activedescendant"), "test-opt-0");

  // Move down to Filter option ("Genre: Roguelike (1)") and activate with Enter.
  input.dispatch("keydown", { key: "ArrowDown" });
  assert.equal(combo.getActiveIndex(), 1);
  assert.equal(input.getAttribute("aria-activedescendant"), "test-opt-1");
  input.dispatch("keydown", { key: "Enter" });
  assert.equal(selectedFilters.length, 1);
  assert.equal(selectedFilters[0].kind, "genre");
  assert.equal(selectedFilters[0].value, "roguelike");
  assert.equal(combo.isOpen(), false);

  // 4. ArrowUp wraps to last option, Escape closes & stops propagation.
  input.value = "rogue";
  input.dispatch("input");
  input.dispatch("keydown", { key: "ArrowUp" });
  assert.equal(combo.getActiveIndex(), combo.getOptions().length - 1);
  const esc = input.dispatch("keydown", { key: "Escape" });
  assert.equal(esc.prevented, true);
  assert.equal(esc.stopped, true);
  assert.equal(combo.isOpen(), false);
  assert.equal(input.getAttribute("aria-activedescendant"), "");

  // 5. Clicking an app option via mousedown activates onSelectApp.
  input.value = "chat";
  input.dispatch("input");
  // Visible option text must never leak internal id "irc" (matching store-browser oracle).
  assert.doesNotMatch(collectText(listbox), /\birc\b/i);
  const opts = findAllByRole(listbox, "option");
  assert.ok(opts.length >= 1);
  listbox.dispatch("mousedown", { target: opts[0] });
  assert.deepEqual(selectedApps, ["irc"]);

  // 6. id: shortcut keeps dropdown closed and triggers onIdShortcut on Enter.
  input.value = "id:app:rune-caverns";
  input.dispatch("input");
  assert.equal(combo.isOpen(), false);
  const idEnter = input.dispatch("keydown", { key: "Enter" });
  assert.equal(idEnter.prevented, true);
  assert.deepEqual(idShortcuts, ["id:app:rune-caverns"]);

  combo.destroy();
});

test("oracle: Atlas dropdown section stays hidden when signed out and loads lazily when signed in", async () => {
  const doc = createMockDom();
  const input = doc.createElement("input");
  input.id = "search";
  const listbox = doc.createElement("div");
  listbox.id = "search-listbox";
  const idx = buildIndex(CATALOG);

  let signedIn = false;
  const atlasCalls = [];
  const selectedAtlas = [];

  const combo = createSearchCombobox({
    input,
    listbox,
    idPrefix: "atlas-opt",
    getSuggestions: (q) => suggest(idx, q),
    onSelectAtlas: (item) => selectedAtlas.push(item),
    isSignedIn: () => signedIn,
    atlasDebounceMs: 15,
    fetchAtlas: async (q) => {
      atlasCalls.push(q);
      return {
        results: [{ title: "Personal Atlas Note", snippet: "Matched in Atlas", url: "/try/store/?id=obsidian" }],
      };
    },
  });

  // Signed out: never fetches Atlas, never renders Atlas group.
  input.value = "dungeon";
  input.dispatch("input");
  await new Promise((r) => setTimeout(r, 40));
  assert.equal(atlasCalls.length, 0);
  assert.equal(
    findAllByRole(listbox, "group").some((g) => g.children[0].textContent === "Atlas"),
    false,
  );

  // Signed in with >= 3 chars: shows Atlas loading, then renders Atlas group results after debounce.
  signedIn = true;
  input.value = "dungeon";
  input.dispatch("input");
  assert.ok(
    findAllByRole(listbox, "group").some((g) => g.children[0].textContent === "Atlas"),
    "signed-in user should see Atlas section while loading",
  );
  await new Promise((r) => setTimeout(r, 45));
  assert.deepEqual(atlasCalls, ["dungeon"]);
  const atlasGroup = findAllByRole(listbox, "group").find((g) => g.children[0].textContent === "Atlas");
  assert.ok(atlasGroup, "Atlas group should remain visible once results arrive");
  const atlasOpts = findAllByRole(atlasGroup, "option");
  assert.equal(atlasOpts.length, 1);
  assert.match(collectText(atlasOpts[0]), /Personal Atlas Note/);

  // Selecting Atlas option invokes onSelectAtlas.
  listbox.dispatch("mousedown", { target: atlasOpts[0] });
  assert.equal(selectedAtlas.length, 1);
  assert.equal(selectedAtlas[0].title, "Personal Atlas Note");

  combo.destroy();
});
