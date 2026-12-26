import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { buildIndex, createSearchCombobox, fuse, isSafeResultUrl, search, suggest } from "../store/search.mjs";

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

test("oracle: backslash/control-char Atlas URLs, prototype filter kinds, null listings, close() Atlas abort, and touch pointerdown dedup are handled safely", async () => {
  // 1. isSafeResultUrl rejects backslash protocol-relative bypass and control characters
  assert.equal(isSafeResultUrl("/\\evil.com/phish"), false);
  assert.equal(isSafeResultUrl("/try/store\\evil"), false);
  assert.equal(isSafeResultUrl("//evil.com/phish"), false);
  assert.equal(isSafeResultUrl("/try/store\n/evil"), false);
  assert.equal(isSafeResultUrl("https://example.com/\x00bad"), false);
  assert.equal(isSafeResultUrl("javascript:alert(1)"), false);
  assert.equal(isSafeResultUrl("/try/store/?id=obsidian"), true);
  assert.equal(isSafeResultUrl("https://example.com/docs"), true);

  // 2. Prototype key filter.kind='toString' never leaks Object.prototype.toString
  const doc = createMockDom();
  const input = doc.createElement("input");
  input.id = "search";
  const listbox = doc.createElement("div");
  listbox.id = "search-listbox";
  const status = doc.createElement("span");

  const comboProto = createSearchCombobox({
    input,
    listbox,
    status,
    idPrefix: "proto-opt",
    getSuggestions: () => ({
      apps: [],
      filters: [{ kind: "toString", value: "x", label: "X", count: 1 }],
    }),
  });
  input.value = "x";
  input.dispatch("input");
  const filterText = collectText(listbox);
  assert.ok(filterText.includes("toString: X"));
  assert.equal(filterText.includes("native code"), false);
  assert.equal(filterText.includes("function"), false);
  comboProto.destroy();

  // 3. Apps with null listing do NOT open dropdown or render an empty Apps group
  const comboNull = createSearchCombobox({
    input,
    listbox,
    status,
    idPrefix: "null-opt",
    getSuggestions: () => ({
      apps: [{ id: "ghost", score: 0.5, listing: null }],
      filters: [],
    }),
  });
  input.value = "ghost";
  input.dispatch("input");
  assert.equal(comboNull.isOpen(), false);
  assert.equal(listbox.hidden, true);
  assert.equal(findAllByRole(listbox, "group").length, 0);
  comboNull.destroy();

  // 4. Touch selection via pointerdown followed by synthetic mousedown activates ONCE
  const activated = [];
  const comboTouch = createSearchCombobox({
    input,
    listbox,
    status,
    idPrefix: "touch-opt",
    getSuggestions: () => ({
      apps: [{ id: "irc", score: 1, listing: CATALOG[0] }],
      filters: [],
    }),
    onSelectApp: (item) => activated.push(item.id),
  });
  input.value = "chat";
  input.dispatch("input");
  const opt = findAllByRole(listbox, "option")[0];
  listbox.dispatch("pointerdown", { target: opt });
  listbox.dispatch("mousedown", { target: opt });
  assert.deepEqual(activated, ["irc"], "pointerdown + mousedown must not double-activate");
  comboTouch.destroy();

  // 5. close() cancels pending Atlas debounce/fetch immediately
  let atlasFetched = 0;
  let aborted = false;
  const comboAbort = createSearchCombobox({
    input,
    listbox,
    status,
    idPrefix: "abort-opt",
    getSuggestions: () => ({ apps: [{ id: "irc", score: 1, listing: CATALOG[0] }], filters: [] }),
    isSignedIn: () => true,
    atlasDebounceMs: 25,
    fetchAtlas: async (_q, signal) => {
      atlasFetched++;
      signal?.addEventListener?.("abort", () => { aborted = true; });
      await new Promise((r) => setTimeout(r, 80));
      return { results: [{ title: "Late", url: "/try/store/?id=irc" }] };
    },
  });
  input.value = "chat";
  input.dispatch("input");
  comboAbort.close();
  await new Promise((r) => setTimeout(r, 40));
  assert.equal(atlasFetched, 0, "close() must cancel pending Atlas debounce timer");

  // Also test aborting an in-flight Atlas request via close()
  input.value = "chat";
  input.dispatch("input");
  await new Promise((r) => setTimeout(r, 35));
  assert.equal(atlasFetched, 1);
  comboAbort.close();
  assert.equal(aborted, true, "close() must abort in-flight Atlas request");
  comboAbort.destroy();
});

test("oracle: store/store.mjs onSelectApp resets incompatible activeGenre/activeMood, guards CSS.escape & openAtlasResult, and CSS + store-browser.mjs prevent overlay regressions", () => {
  const storeJs = readFileSync(resolve(STORE_DIR, "store.mjs"), "utf8");
  const storeCss = readFileSync(resolve(STORE_DIR, "store.css"), "utf8");
  const browserTest = readFileSync(resolve(PKG_DIR, "test/store-browser.mjs"), "utf8");

  // 1. Both headerCombobox and directoryCombobox onSelectApp clear incompatible activeGenre/activeMood & cancel pending semantic fetches
  assert.ok(storeJs.includes("function clearIncompatibleAppFilters("), "missing clearIncompatibleAppFilters helper");
  assert.ok(storeJs.includes("if (activeGenre && !matchesGenreFilter(item, activeGenre))"), "must clear incompatible activeGenre");
  assert.ok(storeJs.includes("if (activeMood && !matchesMood(item, activeMood))"), "must clear incompatible activeMood");
  const onSelectCount = (storeJs.match(/clearIncompatibleAppFilters\(item\);/g) || []).length;
  assert.equal(onSelectCount, 3, "headerCombobox, directoryCombobox, and installIDLinks.chooseListing must call clearIncompatibleAppFilters");
  assert.ok(storeJs.includes("cancelSemanticSearch("), "store.mjs must cancel pending semantic searches");
  assert.ok(
    storeJs.includes("if (state.controller !== controller || state.query !== normKey) return;"),
    "scheduleSemanticSearch must verify active controller before applying response",
  );

  // 2. No bare CSS?.escape reference; uses globalThis.CSS?.escape + /^[a-z]+$/ validation + try/catch
  assert.equal(/(?<![.\w])CSS\?\./.test(storeJs), false, "bare CSS?.escape throws ReferenceError when CSS is undefined");
  assert.ok(storeJs.includes("globalThis.CSS?.escape"), "applyComboboxFilter must use globalThis.CSS?.escape");
  assert.ok(storeJs.includes("/^[a-z]+$/.test(filter.kind)"), "applyComboboxFilter must validate filter.kind");

  // 3. openAtlasResult rejects backslashes, control chars, and verifies same-origin resolution
  const openAtlasStart = storeJs.indexOf("function openAtlasResult(");
  const openAtlasBody = storeJs.slice(openAtlasStart, openAtlasStart + 650);
  assert.ok(openAtlasBody.includes('raw.includes("\\\\")'), "openAtlasResult must reject backslashes");
  assert.ok(openAtlasBody.includes("https://same-origin.invalid"), "openAtlasResult must verify same-origin URL resolution");

  // 4. Non-overlapping CSS layout for #directory-search-listbox and narrow viewports (<=1120px)
  assert.match(
    storeCss,
    /#directory-search-listbox\s*\{[^}]*position:\s*static;/,
    "#directory-search-listbox must render in-flow (position: static) so it never covers .directory-filters or #directory-list",
  );
  assert.match(
    storeCss,
    /@media\s*\(max-width:\s*1120px\)\s*\{[\s\S]*?\.tools\s+\.search-listbox\s*\{[^}]*position:\s*static;/,
    "narrow-viewport .tools .search-listbox must render in-flow (position: static) so it never covers #cards",
  );

  // 5. test/store-browser.mjs routes /try/store/api/semantic and /try/store/api/atlas cleanly
  assert.ok(
    browserTest.includes('url.pathname === "/try/store/api/semantic"'),
    "test/store-browser.mjs must route /try/store/api/semantic",
  );
  assert.ok(
    browserTest.includes('url.pathname === "/try/store/api/atlas"'),
    "test/store-browser.mjs must route /try/store/api/atlas",
  );
});

test("oracle: behavioral runtime check of Atlas fallback URL guard, in-flow click stability, and extracted store.mjs search helpers", async () => {
  // 1. createSearchCombobox fallback Atlas navigation blocks /\evil.com/phish and allows /try/store/?id=obsidian
  const doc = createMockDom();
  const input = doc.createElement("input");
  input.id = "search";
  const listbox = doc.createElement("div");
  listbox.id = "search-listbox";
  const assignedUrls = [];
  const origLocation = globalThis.location;
  Object.defineProperty(globalThis, "location", {
    configurable: true,
    value: { assign(u) { assignedUrls.push(u); } },
  });
  try {
    const combo = createSearchCombobox({
      input,
      listbox,
      idPrefix: "nav-opt",
      getSuggestions: () => ({ apps: [], filters: [] }),
      isSignedIn: () => true,
      atlasDebounceMs: 10,
      fetchAtlas: async () => ({
        results: [
          { title: "Evil Redirect", snippet: "bad", url: "/\\evil.com/phish" },
          { title: "Safe Doc", snippet: "ok", url: "/try/store/?id=obsidian" },
        ],
      }),
    });
    input.value = "phish";
    input.dispatch("input");
    await new Promise((r) => setTimeout(r, 30));
    const opts = findAllByRole(listbox, "option");
    assert.equal(opts.length, 2);
    listbox.dispatch("pointerdown", { target: opts[0] });
    assert.deepEqual(assignedUrls, [], "backslash protocol-relative URL must NEVER reach location.assign");

    // Re-open and select safe option
    input.value = "phish";
    input.dispatch("input");
    await new Promise((r) => setTimeout(r, 30));
    const opts2 = findAllByRole(listbox, "option");
    listbox.dispatch("pointerdown", { target: opts2[1] });
    assert.deepEqual(assignedUrls, ["/try/store/?id=obsidian"]);
    combo.destroy();
  } finally {
    if (origLocation === undefined) delete globalThis.location;
    else Object.defineProperty(globalThis, "location", { configurable: true, value: origLocation });
  }

  // 2. In-flow listbox (position: static) stays open across outside pointerdown + blur until after pointerup
  const origGetComputedStyle = globalThis.getComputedStyle;
  globalThis.getComputedStyle = () => ({ position: "static" });
  try {
    const docFlow = createMockDom();
    const docUpListeners = [];
    const origAdd = docFlow.addEventListener.bind(docFlow);
    docFlow.addEventListener = (type, fn) => {
      if (type === "pointerup") docUpListeners.push(fn);
      origAdd(type, fn);
    };
    const inFlowInput = docFlow.createElement("input");
    inFlowInput.id = "directory-search";
    const inFlowListbox = docFlow.createElement("div");
    inFlowListbox.id = "directory-search-listbox";
    const comboFlow = createSearchCombobox({
      input: inFlowInput,
      listbox: inFlowListbox,
      idPrefix: "flow-opt",
      getSuggestions: () => ({ apps: [{ id: "irc", score: 1, listing: CATALOG[0] }], filters: [] }),
    });
    inFlowInput.value = "chat";
    inFlowInput.dispatch("input");
    assert.equal(comboFlow.isOpen(), true);

    // Outside pointerdown + blur must NOT collapse in-flow listbox before pointerup/click
    docFlow.dispatchPointerdown(docFlow.createElement("button"));
    inFlowInput.dispatch("blur");
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(comboFlow.isOpen(), true, "in-flow listbox must stay open until pointerup so click target does not shift");

    // After pointerup, listbox closes on next tick
    for (const fn of [...docUpListeners]) fn();
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(comboFlow.isOpen(), false, "in-flow listbox must close after pointerup");
    comboFlow.destroy();
  } finally {
    if (origGetComputedStyle === undefined) delete globalThis.getComputedStyle;
    else globalThis.getComputedStyle = origGetComputedStyle;
  }

  // 3. Execute real extracted helpers from store/store.mjs (clearIncompatibleAppFilters, applyComboboxFilter, openAtlasResult)
  const storeJs = readFileSync(resolve(STORE_DIR, "store.mjs"), "utf8");
  const start = storeJs.indexOf("// BEGIN_SEARCH_HELPERS");
  const end = storeJs.indexOf("// END_SEARCH_HELPERS", start);
  assert.ok(start >= 0 && end > start);
  const helpersSrc = storeJs.slice(start, end);

  const syncedGenres = [];
  const clickedChips = [];
  const assigned = [];
  const opened = [];
  let browseCalls = 0;
  const mockDirGenre = { value: "racing" };
  const mockSearchInput = { value: "chat" };
  const mockDirSearchInput = { value: "" };

  const harness = new Function(
    "deps",
    `
    let { activeGenre, activeMood, tab = "all", publisher = "" } = deps;
    const {
      $, document, location, window, matchesGenreFilter, matchesMood,
      syncGenreUrl, parseGenreParam, browse, renderDirectory, openDirectory,
      categorySlug, hasOverride, isIdShortcut, data,
    } = deps;
    ${helpersSrc}
    return {
      getState: () => ({ activeGenre, activeMood }),
      setState: (g, m) => { activeGenre = g; activeMood = m; },
      clearIncompatibleAppFilters,
      applyComboboxFilter,
      openAtlasResult,
    };
    `,
  )({
    activeGenre: "racing",
    activeMood: "quick",
    $: (sel) => {
      if (sel === "#directory-genre") return mockDirGenre;
      if (sel === "#search") return mockSearchInput;
      if (sel === "#directory-search") return mockDirSearchInput;
      return null;
    },
    document: {
      querySelector(sel) {
        if (sel.includes('data-tag="co\\"op\\\\1"')) {
          return { click() { clickedChips.push(sel); } };
        }
        return null;
      },
    },
    location: { href: "https://launchpad.test/try/store/", assign(u) { assigned.push(u); } },
    window: { open(u) { opened.push(u); } },
    matchesGenreFilter: (item, g) => (item.genres || []).includes(g),
    matchesMood: (item, m) => (item.moods || []).includes(m),
    syncGenreUrl: (g) => syncedGenres.push(g),
    parseGenreParam: (qs) => new URLSearchParams(qs).get("genre") || "",
    browse: () => { browseCalls++; },
    renderDirectory: () => {},
    openDirectory: () => {},
    categorySlug: (s) => s.toLowerCase(),
    hasOverride: () => false,
    isIdShortcut: () => false,
    data: { listings: CATALOG, actor: { id: "u-1", guest: false } },
  });

  // Selecting an app incompatible with activeGenre="racing" & activeMood="quick" clears both
  harness.clearIncompatibleAppFilters({ id: "irc", genres: ["social"], moods: ["cozy"] });
  assert.deepEqual(harness.getState(), { activeGenre: "", activeMood: "" });
  assert.equal(mockDirGenre.value, "");
  assert.deepEqual(syncedGenres, [""]);

  // Selecting an app compatible with activeGenre & activeMood preserves both
  harness.setState("social", "cozy");
  mockDirGenre.value = "social";
  harness.clearIncompatibleAppFilters({ id: "irc", genres: ["social"], moods: ["cozy"] });
  assert.deepEqual(harness.getState(), { activeGenre: "social", activeMood: "cozy" });

  // applyComboboxFilter handles undefined globalThis.CSS without ReferenceError and escapes quotes/backslashes
  const origCSS = globalThis.CSS;
  delete globalThis.CSS;
  try {
    harness.applyComboboxFilter({ kind: "tag", value: 'co"op\\1' }, false);
    assert.equal(clickedChips.length, 1);
    // Invalid filter.kind falls back safely to search box without throwing
    harness.applyComboboxFilter({ kind: "bad[kind]", value: "retro" }, false);
    assert.equal(mockSearchInput.value, "retro");
    assert.ok(browseCalls >= 1);
  } finally {
    if (origCSS !== undefined) globalThis.CSS = origCSS;
  }

  // openAtlasResult blocks /\evil.com/phish, //evil.com, control chars, javascript:; allows /try/store/?id=irc & https://
  for (const bad of ["/\\evil.com/phish", "/foo\\bar", "//evil.com/phish", "/try/store\n/bad", "javascript:alert(1)"]) {
    harness.openAtlasResult({ url: bad });
  }
  assert.deepEqual(assigned, []);
  assert.deepEqual(opened, []);
  harness.openAtlasResult({ url: "/try/store/?id=irc" });
  harness.openAtlasResult({ url: "https://example.com/note" });
  assert.deepEqual(assigned, ["/try/store/?id=irc"]);
  assert.deepEqual(opened, ["https://example.com/note"]);
});

function createTrackedWindowDom() {
  const docEntries = new Map();
  const winEntries = new Map();
  const isCapture = (opts) => (typeof opts === "boolean" ? opts : Boolean(opts?.capture));

  const add = (map, type, fn, opts) => {
    const cap = isCapture(opts);
    if (!map.has(type)) map.set(type, []);
    map.get(type).push({ fn, capture: cap });
  };
  const remove = (map, type, fn, opts) => {
    const list = map.get(type);
    if (!list) return;
    const cap = isCapture(opts);
    const idx = list.findIndex((e) => e.fn === fn && e.capture === cap);
    if (idx >= 0) list.splice(idx, 1);
  };
  const dispatch = (map, type, event = {}) => {
    for (const entry of [...(map.get(type) ?? [])]) entry.fn(event);
  };
  const listFor = (map, type) => [...(map.get(type) ?? [])];

  const win = {
    addEventListener(type, fn, opts) { add(winEntries, type, fn, opts); },
    removeEventListener(type, fn, opts) { remove(winEntries, type, fn, opts); },
    dispatch(type, event = {}) { dispatch(winEntries, type, event); },
    listeners(type) { return listFor(winEntries, type); },
  };
  const doc = {
    activeElement: null,
    defaultView: win,
    createElement(tag) { return makeElement(tag, doc); },
    addEventListener(type, fn, opts) { add(docEntries, type, fn, opts); },
    removeEventListener(type, fn, opts) { remove(docEntries, type, fn, opts); },
    dispatch(type, event = {}) { dispatch(docEntries, type, event); },
    listeners(type) { return listFor(docEntries, type); },
  };
  return { doc, win };
}

test("oracle: in-flow outside-pointer closes immediately on non-primary button and cleans up capture/window/timeout listeners", async () => {
  const origGetComputedStyle = globalThis.getComputedStyle;
  globalThis.getComputedStyle = () => ({ position: "static" });
  try {
    const { doc, win } = createTrackedWindowDom();
    const input = doc.createElement("input");
    input.id = "directory-search";
    const listbox = doc.createElement("div");
    listbox.id = "directory-search-listbox";
    const outsideBtn = doc.createElement("button");

    const combo = createSearchCombobox({
      input,
      listbox,
      idPrefix: "inflow-fix-opt",
      outsidePointerTimeoutMs: 30,
      getSuggestions: () => ({ apps: [{ id: "irc", score: 1, listing: CATALOG[0] }], filters: [] }),
    });

    const assertZeroOutsideListeners = (phase) => {
      assert.equal(doc.listeners("pointerup").length, 0, `${phase}: pointerup listener leaked`);
      assert.equal(doc.listeners("pointercancel").length, 0, `${phase}: pointercancel listener leaked`);
      assert.equal(doc.listeners("contextmenu").length, 0, `${phase}: contextmenu listener leaked`);
      assert.equal(win.listeners("blur").length, 0, `${phase}: window blur listener leaked`);
    };

    const openCombo = () => {
      input.value = "chat";
      input.dispatch("input");
      assert.equal(combo.isOpen(), true);
    };

    // 1. Non-primary button (right-click button: 2, middle-click button: 1) outside closes immediately with zero listeners attached.
    for (const button of [2, 1]) {
      openCombo();
      doc.dispatch("pointerdown", { target: outsideBtn, button, pointerType: "mouse" });
      assert.equal(combo.isOpen(), false, `button=${button} outside pointerdown must close immediately`);
      assertZeroOutsideListeners(`non-primary button=${button}`);
    }

    // Right-click inside the input keeps dropdown open.
    openCombo();
    doc.dispatch("pointerdown", { target: input, button: 2, pointerType: "mouse" });
    assert.equal(combo.isOpen(), true, "right-click inside input must not close dropdown");
    assertZeroOutsideListeners("right-click inside input");

    // 2. Primary outside pointerdown attaches capture-phase listeners on doc + blur on window, cleaned up by contextmenu.
    doc.dispatch("pointerdown", { target: outsideBtn, button: 0, pointerType: "mouse" });
    assert.equal(combo.isOpen(), true);
    assert.deepEqual(doc.listeners("pointerup").map((e) => e.capture), [true]);
    assert.deepEqual(doc.listeners("pointercancel").map((e) => e.capture), [true]);
    assert.deepEqual(doc.listeners("contextmenu").map((e) => e.capture), [true]);
    assert.equal(win.listeners("blur").length, 1);

    doc.dispatch("contextmenu", { target: outsideBtn });
    assert.equal(combo.isOpen(), false, "contextmenu must close stuck in-flow dropdown");
    assertZeroOutsideListeners("after contextmenu");

    // 3. Window blur (e.g. dragging into an iframe or switching windows) closes and cleans up all listeners.
    openCombo();
    doc.dispatch("pointerdown", { target: outsideBtn, button: 0, pointerType: "mouse" });
    input.dispatch("blur");
    assert.equal(combo.isOpen(), true);
    win.dispatch("blur");
    assert.equal(combo.isOpen(), false, "window blur must close in-flow dropdown when pointerup is missed");
    assertZeroOutsideListeners("after window blur");

    // 4. Bounded safety timeout closes and cleans up all listeners if neither pointerup nor blur ever fires.
    openCombo();
    doc.dispatch("pointerdown", { target: outsideBtn, button: 0, pointerType: "mouse" });
    input.dispatch("blur");
    await new Promise((r) => setTimeout(r, 8));
    assert.equal(combo.isOpen(), true, "in-flow dropdown stays open before safety timeout elapses");
    await new Promise((r) => setTimeout(r, 40));
    assert.equal(combo.isOpen(), false, "safety timeout must close stuck in-flow dropdown");
    assertZeroOutsideListeners("after safety timeout");

    // 5. Focus recovery before timeout cancels fallback timer and cleans up all listeners while keeping dropdown open.
    openCombo();
    doc.dispatch("pointerdown", { target: outsideBtn, button: 0, pointerType: "mouse" });
    input.dispatch("focus");
    assertZeroOutsideListeners("after focus recovery");
    await new Promise((r) => setTimeout(r, 45));
    assert.equal(combo.isOpen(), true, "focus recovery must cancel pending fallback close");

    combo.destroy();
    assert.equal(doc.listeners("pointerdown").length, 0);
    assertZeroOutsideListeners("after destroy");
  } finally {
    if (origGetComputedStyle === undefined) delete globalThis.getComputedStyle;
    else globalThis.getComputedStyle = origGetComputedStyle;
  }
});

test("oracle: stale blurTimer never slams dropdown shut on same-tick blur->focus/input/open while normal Tab blur still closes", async () => {
  const { doc } = createTrackedWindowDom();
  const input = doc.createElement("input");
  input.id = "search";
  const listbox = doc.createElement("div");
  listbox.id = "search-listbox";

  const combo = createSearchCombobox({
    input,
    listbox,
    idPrefix: "blur-fix-opt",
    getSuggestions: () => ({ apps: [{ id: "irc", score: 1, listing: CATALOG[0] }], filters: [] }),
  });

  // 1. Open -> blur -> same-tick focus (both with activeElement === input and with shim activeElement === null).
  input.value = "chat";
  input.dispatch("input");
  assert.equal(combo.isOpen(), true);
  doc.activeElement = input;
  input.dispatch("blur");
  input.dispatch("focus");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), true, "same-tick blur -> focus must NOT slam dropdown shut");

  doc.activeElement = null;
  input.dispatch("blur");
  input.dispatch("focus");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), true, "same-tick blur -> focus must cancel blurTimer even when activeElement is null");

  // 2. Closed -> blur -> same-tick focus re-opens and stays open after tick.
  combo.close();
  assert.equal(combo.isOpen(), false);
  input.dispatch("blur");
  input.dispatch("focus");
  assert.equal(combo.isOpen(), true);
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), true, "closed -> blur -> same-tick focus must stay open after tick");

  // 3. Open -> blur -> same-tick input stays open after tick.
  input.dispatch("blur");
  input.value = "cha";
  input.dispatch("input");
  assert.equal(combo.isOpen(), true);
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), true, "open -> blur -> same-tick input must stay open after tick");

  // 4. Open -> blur while doc.activeElement === input (without separate focus event) stays open.
  doc.activeElement = input;
  input.dispatch("blur");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), true, "blurTimer callback must not close while doc.activeElement === input");

  // 5. Normal Tab blur (doc.activeElement moved away or null) still closes cleanly on next tick.
  doc.activeElement = doc.createElement("button");
  input.dispatch("blur");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), false, "normal Tab blur must close when activeElement !== input");

  // Also verify normal blur with activeElement === null (minimal DOM shim behavior).
  input.value = "chat";
  input.dispatch("input");
  assert.equal(combo.isOpen(), true);
  doc.activeElement = null;
  input.dispatch("blur");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(combo.isOpen(), false, "normal blur must close when activeElement is null");

  combo.destroy();
});

test("oracle: M1+M3 integration — clearIncompatibleAppFilters and applyComboboxFilter wire topic, tag, and mechanic filters", () => {
  const storeJs = readFileSync(resolve(STORE_DIR, "store.mjs"), "utf8");
  const start = storeJs.indexOf("// BEGIN_SEARCH_HELPERS");
  const end = storeJs.indexOf("// END_SEARCH_HELPERS", start);
  assert.ok(start >= 0 && end > start);
  const helpersSrc = storeJs.slice(start, end);

  let taxonomySyncs = 0;
  let browseCalls = 0;
  let renderDirCalls = 0;
  let dirAddrCalls = 0;
  const mockDirTopic = { value: "finance" };
  const mockListTopic = { value: "finance" };
  const mockDirTag = { value: "budgeting" };
  const mockListTag = { value: "budgeting" };
  const mockSearchInput = { value: "coffee" };
  const mockDirSearchInput = { value: "coffee" };

  const harness = new Function(
    "deps",
    `
    let { activeGenre, activeMood, activeTopic, activeTag, activeMechanic, tab = "saved", publisher = "alice" } = deps;
    const {
      $, document, location, window, matchesGenreFilter, matchesMood,
      matchesTopicFilter, matchesTagFilter, matchesMechanicFilter,
      syncGenreUrl, syncTaxonomyUrl, parseGenreParam, parseTopicParam,
      parseTagParam, parseMechanicParam, browse, renderDirectory,
      directoryAddress, openDirectory, categorySlug, hasOverride,
      isIdShortcut, data,
    } = deps;
    ${helpersSrc}
    return {
      getState: () => ({ activeGenre, activeMood, activeTopic, activeTag, activeMechanic, tab, publisher }),
      clearIncompatibleAppFilters,
      applyComboboxFilter,
    };
    `,
  )({
    activeGenre: "",
    activeMood: "",
    activeTopic: "finance",
    activeTag: "budgeting",
    activeMechanic: "turn-based",
    $: (sel) => ({
      "#directory-topic": mockDirTopic,
      "#list-topic": mockListTopic,
      "#directory-tag": mockDirTag,
      "#list-tag": mockListTag,
      "#search": mockSearchInput,
      "#directory-search": mockDirSearchInput,
    }[sel] ?? null),
    document: { querySelector: () => null },
    location: { href: "https://launchpad.test/try/store/" },
    window: { open() {} },
    matchesGenreFilter: () => true,
    matchesMood: () => true,
    matchesTopicFilter: (item, slug) => (item.topics || []).includes(slug),
    matchesTagFilter: (item, slug) => (item.tags || []).includes(slug),
    matchesMechanicFilter: (item, slug) => (item.mechanics || []).includes(slug),
    syncGenreUrl: () => {},
    syncTaxonomyUrl: () => { taxonomySyncs++; },
    parseGenreParam: (qs) => new URLSearchParams(qs).get("genre") || "",
    parseTopicParam: (qs) => {
      const v = (new URLSearchParams(qs).get("topic") || "").trim().toLowerCase();
      return /^[a-z0-9-]+$/.test(v) ? v : "";
    },
    parseTagParam: (qs) => {
      const v = (new URLSearchParams(qs).get("tag") || "").trim().toLowerCase();
      return /^[a-z0-9-]+$/.test(v) ? v : "";
    },
    parseMechanicParam: (qs) => {
      const v = (new URLSearchParams(qs).get("mechanic") || "").trim().toLowerCase();
      return /^[a-z0-9-]+$/.test(v) ? v : "";
    },
    browse: () => { browseCalls++; },
    renderDirectory: () => { renderDirCalls++; },
    directoryAddress: () => { dirAddrCalls++; },
    openDirectory: () => {},
    categorySlug: (s) => s.toLowerCase(),
    hasOverride: () => false,
    isIdShortcut: () => false,
    data: { listings: CATALOG, actor: { id: "u-1", guest: false } },
  });

  // Selecting an app incompatible with activeTopic/activeTag/activeMechanic clears all three
  harness.clearIncompatibleAppFilters({ id: "coffee-brew-ratio", topics: ["cooking"], tags: ["coffee"], mechanics: [] });
  assert.deepEqual(harness.getState(), {
    activeGenre: "",
    activeMood: "",
    activeTopic: "",
    activeTag: "",
    activeMechanic: "",
    tab: "saved",
    publisher: "alice",
  });
  assert.equal(mockDirTopic.value, "");
  assert.equal(mockListTopic.value, "");
  assert.equal(mockDirTag.value, "");
  assert.equal(mockListTag.value, "");
  assert.equal(taxonomySyncs, 1);

  // applyComboboxFilter in directory keeps main tab/publisher untouched, while header resets them to all/""
  harness.applyComboboxFilter({ kind: "tag", value: "coffee" }, true);
  assert.equal(harness.getState().activeTag, "coffee");
  assert.equal(harness.getState().tab, "saved");
  assert.equal(harness.getState().publisher, "alice");
  assert.equal(mockDirTag.value, "coffee");
  assert.equal(mockListTag.value, "coffee");
  assert.equal(mockDirSearchInput.value, "");
  assert.equal(renderDirCalls, 1);
  assert.equal(dirAddrCalls, 1);

  // applyComboboxFilter in header activates M1 topic filter and resets tab/publisher to global scope
  harness.applyComboboxFilter({ kind: "topic", value: "cooking" }, false);
  assert.equal(harness.getState().activeTopic, "cooking");
  assert.equal(harness.getState().tab, "all");
  assert.equal(harness.getState().publisher, "");
  assert.equal(mockDirTopic.value, "cooking");
  assert.equal(mockListTopic.value, "cooking");
  assert.equal(mockSearchInput.value, "");

  harness.applyComboboxFilter({ kind: "mechanic", value: "deckbuilder" }, true);
  assert.equal(harness.getState().activeMechanic, "deckbuilder");
  assert.equal(renderDirCalls, 2);
  assert.equal(dirAddrCalls, 2);
  assert.ok(browseCalls >= 3);
  assert.ok(taxonomySyncs >= 4);
});

test("oracle: store.mjs search helpers keep public search/combobox isolated while allowing admin rankCatalogQuery to find hidden listings", () => {
  const storeJs = readFileSync(resolve(STORE_DIR, "store.mjs"), "utf8");
  const start = storeJs.indexOf("// BEGIN_SEARCH_HELPERS");
  const end = storeJs.indexOf("// END_SEARCH_HELPERS", start);
  assert.ok(start >= 0 && end > start);
  const helpersSrc = storeJs.slice(start, end);

  const publicApp = {
    id: "quartz-public",
    namespace: "u-pub",
    name: "quartz-public",
    title: "Quartz Public",
    description: "Public quartz utility",
    genres: ["utility"],
    tags: ["quartz"],
  };
  const hiddenApp = {
    id: "quartz-hidden",
    namespace: "u-pub",
    name: "quartz-hidden",
    title: "Quartz Hidden",
    description: "Admin-hidden quartz release awaiting restore",
    genres: ["utility"],
    tags: ["quartz"],
    hidden: true,
  };
  const listings = [publicApp, hiddenApp];

  const harness = new Function(
    "deps",
    `
    const {
      buildSearchIndex, runCatalogSearch, suggestCatalog, fuseSearchResults,
      keywords, aliases, sessionRows, modeNames, category, offlineFile, touchGame, racing,
      midway, classics, data,
    } = deps;
    ${helpersSrc}
    return { getSearchIndex, rankCatalogQuery, getComboboxSuggestions };
    `,
  )({
    buildSearchIndex: buildIndex,
    runCatalogSearch: search,
    suggestCatalog: suggest,
    fuseSearchResults: fuse,
    keywords: new Map(),
    aliases: new Map(),
    sessionRows: () => [],
    modeNames: new Map(),
    category: () => "Tools",
    offlineFile: () => "",
    touchGame: () => false,
    racing: () => false,
    midway: new Map(),
    classics: new Map(),
    data: { listings, actor: { id: "admin-1", guest: false, admin: true } },
  });

  // Public candidates (e.g., directory or non-admin browse) use public index and never surface hidden releases
  const publicIdx = harness.getSearchIndex(false);
  assert.equal(publicIdx.count, 1);
  assert.deepEqual(
    harness.rankCatalogQuery([publicApp], "quartz", "directory", () => 0).map((x) => x.id),
    ["quartz-public"],
  );
  assert.deepEqual(
    harness.getComboboxSuggestions("quartz", "header").apps.map((x) => x.id),
    ["quartz-public"],
  );

  // Admin browse candidates include hidden releases and opt into cached admin index for search-to-restore
  const adminHits = harness.rankCatalogQuery(listings, "quartz", "header", () => 0);
  assert.deepEqual(new Set(adminHits.map((x) => x.id)), new Set(["quartz-public", "quartz-hidden"]));
  assert.equal(
    harness.rankCatalogQuery(listings, "quartz-hidden", "header", () => 0)[0]?.id,
    "quartz-hidden",
  );
  assert.deepEqual(
    harness.rankCatalogQuery(listings, "awaiting restore", "header", () => 0).map((x) => x.id),
    ["quartz-hidden"],
  );
  // Public combobox remains unaffected after admin index is built
  assert.deepEqual(
    harness.getComboboxSuggestions("quartz", "header").apps.map((x) => x.id),
    ["quartz-public"],
  );
});

