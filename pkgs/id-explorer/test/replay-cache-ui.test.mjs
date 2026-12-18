import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { build } from "esbuild";
import { validProgress } from "../player/saves.mjs";
import {
  clearLocalCache,
  createLocalRunStore,
  formatBytes,
  measureLocalCache,
  mountReplayPanel,
} from "../player/replay-viewer.mjs";
import * as runtimeApi from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import * as rendererApi from "../../id/examples/roc-web-wasm/web/renderer.mjs";
import * as liveSessionApi from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

// Minimal in-memory IndexedDB mock faithfully implementing stores, indexes,
// transactions, getAll, get, put, delete, and clear on separate named DBs.
function createMockIndexedDB() {
  const databases = new Map();
  function fire(fn, target) {
    if (typeof fn === "function") fn({ target });
  }
  return {
    databases,
    open(name, version = 1) {
      const req = { onupgradeneeded: null, onsuccess: null, onerror: null, onblocked: null, result: null, error: null };
      queueMicrotask(() => {
        const existed = databases.has(name);
        let dbState = databases.get(name);
        if (!dbState) {
          dbState = { name, version, stores: new Map() };
          databases.set(name, dbState);
        }
        const conn = {
          name,
          version: dbState.version,
          objectStoreNames: {
            contains: (s) => dbState.stores.has(s),
          },
          createObjectStore(s, opts = {}) {
            const store = { name: s, keyPath: opts.keyPath ?? null, data: new Map() };
            dbState.stores.set(s, store);
            return { createIndex() {} };
          },
          transaction(storeName) {
            const store = dbState.stores.get(storeName);
            const tx = {
              oncomplete: null,
              onabort: null,
              error: null,
              objectStore() {
                const exec = (fn) => {
                  const r = { result: undefined, onsuccess: null, onerror: null };
                  queueMicrotask(() => {
                    r.result = fn();
                    fire(r.onsuccess, r);
                  });
                  return r;
                };
                return {
                  getAll: () => exec(() => [...store.data.values()].map((v) => structuredClone(v))),
                  get: (k) => exec(() => (store.data.has(k) ? structuredClone(store.data.get(k)) : undefined)),
                  put: (val, explicitKey) => exec(() => {
                    const k = store.keyPath ? val[store.keyPath] : explicitKey;
                    store.data.set(k, structuredClone(val));
                    return k;
                  }),
                  delete: (k) => exec(() => store.data.delete(k)),
                  clear: () => exec(() => store.data.clear()),
                };
              },
            };
            setTimeout(() => fire(tx.oncomplete, tx), 2);
            return tx;
          },
          close() {},
        };
        req.result = conn;
        if (!existed) fire(req.onupgradeneeded, req);
        fire(req.onsuccess, req);
      });
      return req;
    },
  };
}

function createMockStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    get length() { return map.size; },
    key: (i) => [...map.keys()][i] ?? null,
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
    dump: () => Object.fromEntries(map),
  };
}

// Strict mock DOM rejecting any innerHTML/outerHTML or inline style= assignment
function createStrictMockDocument() {
  let doc;
  class MockElement {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.ownerDocument = doc;
      this.children = [];
      this.parentElement = null;
      this.attributes = new Map();
      this.dataset = {};
      this.hidden = false;
      this.disabled = false;
      this.checked = false;
      this.selected = false;
      this.className = "";
      this.classList = {
        add: (...cs) => { this.className = [...new Set([...this.className.split(/\s+/).filter(Boolean), ...cs])].join(" "); },
        remove: (...cs) => { this.className = this.className.split(/\s+/).filter((c) => c && !cs.includes(c)).join(" "); },
        contains: (c) => this.className.split(/\s+/).includes(c),
      };
      this._text = "";
      this.value = "";
      this.style = { setProperty() {} };
    }
    set innerHTML(_) { throw new Error("Strict DOM forbids innerHTML"); }
    set outerHTML(_) { throw new Error("Strict DOM forbids outerHTML"); }
    get textContent() {
      return this._text + this.children.map((c) => c.textContent).join("");
    }
    set textContent(v) {
      this.children = [];
      this._text = String(v);
    }
    setAttribute(k, v) {
      if (k === "style") throw new Error("Strict DOM forbids inline style attribute");
      this.attributes.set(k, String(v));
      if (k === "id") this.id = String(v);
    }
    getAttribute(k) { return this.attributes.get(k) ?? null; }
    append(...nodes) {
      for (const n of nodes) {
        if (typeof n === "string") {
          this._text += n;
        } else if (n) {
          n.parentElement = this;
          this.children.push(n);
        }
      }
    }
    prepend(...nodes) {
      for (const n of [...nodes].reverse()) {
        if (typeof n === "string") this._text = n + this._text;
        else if (n) {
          n.parentElement = this;
          this.children.unshift(n);
        }
      }
    }
    insertBefore(node, ref) {
      node.parentElement = this;
      const idx = this.children.indexOf(ref);
      if (idx === -1) this.children.push(node);
      else this.children.splice(idx, 0, node);
    }
    replaceChildren(...nodes) {
      this.children = [];
      this._text = "";
      this.append(...nodes);
    }
    querySelector(sel) {
      if (sel === ":scope > details:last-child") {
        return this.children.filter((c) => c.tagName === "DETAILS").at(-1) ?? null;
      }
      return this.querySelectorAll(sel)[0] ?? null;
    }
    querySelectorAll(sel) {
      const out = [];
      const walk = (node) => {
        for (const c of node.children) {
          if (sel.startsWith("#") && c.id === sel.slice(1)) out.push(c);
          else if (sel.startsWith(".") && c.className.split(/\s+/).includes(sel.slice(1))) out.push(c);
          else if (c.tagName.toLowerCase() === sel.toLowerCase()) out.push(c);
          walk(c);
        }
      };
      walk(this);
      return out;
    }
    get isConnected() { return true; }
    focus() {}
    click() { this.onclick?.(); }
  }
  doc = {
    body: null,
    createElement: (tag) => new MockElement(tag),
    createTextNode: (t) => String(t),
    createDocumentFragment: () => new MockElement("#fragment"),
    getElementById(id) { return this.body.querySelector("#" + id); },
  };
  doc.body = new MockElement("body");
  return doc;
}

test("Oracle: validProgress accepts club & master opponents while rejecting unknown modes", () => {
  for (const opponent of ["shared", "easy", "tactical", "club", "master"]) {
    assert.equal(validProgress("shogi", JSON.stringify({ state: "s", opponent })), true, opponent);
  }
  assert.equal(validProgress("shogi", JSON.stringify({ state: "s", opponent: "other" })), false);
});

test("Oracle: id-runs-v1 store evicts oldest synced runs before unsynced runs under byte/count limits", async () => {
  const idb = createMockIndexedDB();
  const store = createLocalRunStore({ idb, maxRuns: 3, maxBytes: 10000 });
  await store.putRun({ runId: "r-unsynced-old", appId: "rally", synced: false, updatedAt: 100, payload: "x" });
  await store.putRun({ runId: "r-synced-old", appId: "rally", synced: true, updatedAt: 200, payload: "x" });
  await store.putRun({ runId: "r-synced-new", appId: "rally", synced: true, updatedAt: 300, payload: "x" });
  const res = await store.putRun({ runId: "r-newest", appId: "rally", synced: false, updatedAt: 400, payload: "x" });
  assert.deepEqual(res.evictedRunIds, ["r-synced-old"]);
  assert.equal(res.evictedUnsyncedCount, 0);
  const remaining = (await store.listRuns()).map((r) => r.runId);
  assert.ok(remaining.includes("r-unsynced-old"), "Unsynced run must outlive older synced run");
  assert.ok(!remaining.includes("r-synced-old"));
});

test("Oracle: Clear Cache warns on unsynced data, verifies 0 B readback, and never deletes id-launchpad-device or manual saves", async () => {
  const idb = createMockIndexedDB();
  const runStore = createLocalRunStore({ idb });
  await runStore.putRun({ runId: "unsynced-1", appId: "rally", synced: false, startedAt: 1, updatedAt: 1, frames: [{ seq: 1 }] });

  // Populate id-activity-v1 and id-player-progress (unsent: true)
  const actDb = await new Promise((resolve) => {
    const r = idb.open("id-activity-v1", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("bodies");
    r.onsuccess = () => resolve(r.result);
  });
  await new Promise((resolve) => {
    const tx = actDb.transaction("bodies", "readwrite");
    tx.objectStore("bodies").put("cached-activity-body", "tic-tac-toe");
    tx.oncomplete = resolve;
  });

  const progDb = await new Promise((resolve) => {
    const r = idb.open("id-player-progress", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("working");
    r.onsuccess = () => resolve(r.result);
  });
  await new Promise((resolve) => {
    const tx = progDb.transaction("working", "readwrite");
    tx.objectStore("working").put({ unsent: true, copy: { payload: "important" } }, ["device", "rally", "1"]);
    tx.oncomplete = resolve;
  });

  const storage = createMockStorage({
    "id-launchpad-device": '{"id":"keep-me"}',
    "id-notebooks/v1/my-note": "keep-notebook",
    "id-midway/v2/switchback/0.1.0/A": '{"state":"keep-slot-A"}',
    "id.profile.v1/x": '{"name":"Player 1"}',
    "id-activity/v1/tic-tac-toe": '{"data":"temp-draft"}',
  });

  const before = await measureLocalCache({ idb, storage, runStore });
  assert.equal(before.runsCount, 1);
  assert.equal(before.unsyncedCount, 1);
  assert.equal(before.unsentProgressCount, 1);
  assert.ok(before.activityCount >= 2);

  // 1. Cancel prompt preserves everything
  let warningSeen = "";
  const cancelled = await clearLocalCache({
    idb,
    storage,
    runStore,
    confirmFn: (msg) => { warningSeen = msg; return false; },
  });
  assert.equal(cancelled.cancelled, true);
  assert.match(warningSeen, /1 unsynced run/);
  assert.match(warningSeen, /1 unsent checkpoint/);
  assert.equal((await measureLocalCache({ idb, storage, runStore })).runsCount, 1);

  // 2. Confirm clears runs + activity, verifies 0 B readback, and preserves Launchpad ID + saves + notebooks
  const cleared = await clearLocalCache({
    idb,
    storage,
    runStore,
    confirmFn: () => true,
  });
  assert.equal(cleared.cleared, true);
  assert.equal(cleared.verified, true);
  assert.equal(cleared.formattedAfter, "0 B verified");
  assert.equal(cleared.after.runsBytes, 0);
  assert.equal(cleared.after.activityBytes, 0);

  const dumped = storage.dump();
  assert.equal(dumped["id-launchpad-device"], '{"id":"keep-me"}');
  assert.equal(dumped["id-notebooks/v1/my-note"], "keep-notebook");
  assert.equal(dumped["id-midway/v2/switchback/0.1.0/A"], '{"state":"keep-slot-A"}');
  assert.equal(dumped["id.profile.v1/x"], '{"name":"Player 1"}');
  assert.equal(dumped["id-activity/v1/tic-tac-toe"], undefined);
});

test("Oracle: Replay Viewer panel verifies real WASM runs, detects tamper divergence, mounts before Platform details, and obeys narrow CSS rules", async () => {
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  controlsRoot.id = "controls";
  const surface = doc.createElement("div");
  surface.id = "surface";
  const platformDetails = doc.createElement("details");
  const platformSummary = doc.createElement("summary");
  platformSummary.textContent = "Platform & session details";
  platformDetails.append(platformSummary);
  controlsRoot.append(platformDetails);
  doc.body.append(surface, controlsRoot);

  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await runtimeApi.computeWasmSha256(wasmBytes);
  const guest = await runtimeApi.WebWasmApp.instantiate(wasmBytes, 55n);
  const session = new liveSessionApi.RunSession({
    appId: "synth-wasm",
    buildSha256: sha,
    seed: 55n,
    guest,
    checkpointStride: 1,
  });
  session.start();
  session.input("step-one");
  session.tick({ interval: 50, mode: "play", now: session.header.startedAt + 50 });
  session.end();
  const validBundle = session.exportBundle();

  const idb = createMockIndexedDB();
  const runStore = createLocalRunStore({ idb });
  let replayActiveState = false;
  const panel = mountReplayPanel({
    doc,
    controlsRoot,
    surface,
    bannerParent: doc.body,
    appId: "synth-wasm",
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    runStore,
    getActiveBundle: () => validBundle,
    getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
    getExpectedBuildSha256: () => sha,
    onReplayModeChange: (v) => { replayActiveState = v; },
  });

  // Mount placement preserves #controls > details:last-child for Platform & session details
  const detailChildren = controlsRoot.children.filter((c) => c.tagName === "DETAILS");
  assert.deepEqual(detailChildren.map((d) => d.id || "platform"), ["replay-panel", "cache-panel", "platform"]);

  await panel.openBundle(validBundle);
  assert.equal(replayActiveState, true);
  const statusEl = doc.getElementById("replay-verify-status");
  assert.equal(statusEl.dataset.verifyState, "verified");
  assert.match(statusEl.textContent, /^Verified · 2 updates/);

  // Scrubbing updates rendered view & frame index
  doc.getElementById("replay-step").click();
  assert.match(doc.getElementById("replay-banner").textContent, /#2\//);

  // Tampered bundle immediately displays "State diverged at update N"
  const tampered = structuredClone(validBundle);
  tampered.frames[2].stateHash = "0".repeat(64);
  await panel.openBundle(tampered);
  assert.equal(statusEl.dataset.verifyState, "diverged");
  assert.equal(statusEl.textContent, "State diverged at update 2");

  panel.exitReplay();
  assert.equal(replayActiveState, false);

  // Verify replay.css narrow guarantees & tab rules
  const css = readFileSync(new URL("../player/replay.css", import.meta.url), "utf8");
  assert.match(css, /\[data-session-tab="play"\]\s+#controls\s+:is\(#replay-panel,\s*#cache-panel\)/);
  assert.match(css, /\[data-session-tab="share"\]\s+#controls\s+:is\(#replay-panel,\s*#cache-panel\)/);
  assert.match(css, /@media\s*\(max-width:\s*600px\)[\s\S]*min-height:\s*44px/);
  assert.ok(formatBytes(0) === "0 B");
});

test("Oracle: staged player.mjs bundles cleanly via esbuild with MIDWAY_EDITION (offline portable compatibility)", async () => {
  const stage = mkdtempSync(join(tmpdir(), "m2a-stage-"));
  try {
    cpSync("player", join(stage, "player"), { recursive: true });
    cpSync("community", join(stage, "community"), { recursive: true });
    for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "midway.mjs", "styles.css"]) {
      cpSync(join("../id/examples/roc-web-wasm/web", file), join(stage, "player", file));
    }
    const bundled = await build({
      entryPoints: [join(stage, "player/player.mjs")],
      format: "iife",
      bundle: true,
      minify: true,
      write: false,
      define: { MIDWAY_EDITION: JSON.stringify({ catalog: [], wasm: {} }) },
    });
    assert.ok(bundled.outputFiles[0].text.length > 50000);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
});
