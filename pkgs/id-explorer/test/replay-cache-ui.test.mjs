import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { build } from "esbuild";
import { validProgress } from "../player/saves.mjs";
import {
  clearLocalCache,
  createLocalRunStore,
  createReplayController,
  createRunSyncClient,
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
                  getAllKeys: () => exec(() => [...store.data.keys()]),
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
  const body = "@body/tic-tac-toe/" + crypto.randomUUID();
  const actDb = await new Promise((resolve) => {
    const r = idb.open("id-activity-v1", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("bodies");
    r.onsuccess = () => resolve(r.result);
  });
  await new Promise((resolve) => {
    const tx = actDb.transaction("bodies", "readwrite");
    tx.objectStore("bodies").put("cached-activity-body", body);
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
    "id-activity/v1/tic-tac-toe": body,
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
  assert.equal(idb.databases.get("id-activity-v1").stores.get("bodies").data.size, 0);
});

test("Oracle: profile cache cleanup counts only its checkpoints and removes only its exact recovery slots", async () => {
  const owner = "u-" + "a".repeat(64), other = "u-" + "b".repeat(64);
  const idb = createMockIndexedDB();
  let current = owner;
  const runStore = createLocalRunStore({ idb, ownerId: () => current });
  const token = scope => "@body/vault/" + scope + "/" + crypto.randomUUID();
  const mine = token(owner), theirs = token(other), orphan = token(owner);
  const prefix = "id-activity/v1/";
  const retained = {
    [prefix + "vault/" + other]: theirs,
    [prefix + "vault/" + other + ".deal-7"]: "another deal",
    [prefix + "vault/" + owner + "-suffix"]: "unknown",
    [prefix + "vault/" + owner + ".deal-8/extra"]: "unknown",
    [prefix + "vault/unverified"]: "unverified",
    [prefix + "vault/" + "c".repeat(64)]: "directed",
    [prefix + "vault"]: "device",
  };
  const storage = createMockStorage({
    ...retained,
    [prefix + "vault/" + owner]: mine,
    [prefix + "game/" + owner + ".deal-7"]: "fixed deal",
    [prefix + "rally/" + owner]: theirs,
  });
  const bodies = new Map([[mine, "my snapshot"], [theirs, "private".repeat(1000)],
    [orphan, "unpublished"], ["vault", "legacy"]]);
  const progress = new Map([
    [[owner, "game", "1"], { unsent: true }], [[owner, "game", "2"], { unsent: false }],
    [[other, "game", "1"], { unsent: true, payload: "private" }],
    [["device", "vault", "1"], { unsent: true }], [["guest", "game", "1"], { unsent: true, claimed: other }],
    [["unverified", "game", "1"], { unsent: true }], ["ambiguous", { unsent: true }],
  ]);
  for (const [name, store, data] of [["id-activity-v1", "bodies", bodies], ["id-player-progress", "working", progress]])
    idb.databases.set(name, { version: 1, stores: new Map([[store, { data }]]) });
  const originalProgress = structuredClone(progress);
  const request = { idb, storage, runStore };
  const measure = await measureLocalCache(request);
  assert.equal(measure.activityCount, 4);
  assert.ok(measure.activityBytes < 1000);
  assert.equal(measure.unsentProgressCount, 1);
  assert.equal(measure.unsentProgressBytes, JSON.stringify({ unsent: true }).length);
  const pending = measureLocalCache(request);
  current = other;
  await assert.rejects(pending, /Profile changed/);
  current = owner;
  await assert.rejects(clearLocalCache({ ...request, confirmFn: () => { current = other; return true; } }), /Profile changed/);
  current = owner;
  const hooks = [];
  await assert.rejects(clearLocalCache({ ...request, onBeforeClearCache: () => { current = other; },
    onAfterClearCache: row => hooks.push(row.activityCleared) }), /Profile changed/);
  assert.deepEqual(hooks, [false]);
  assert.equal(storage.getItem(prefix + "vault/" + owner), mine);
  assert.equal(bodies.size, 4);
  current = owner;
  const result = await clearLocalCache({ ...request, confirmFn: () => true });
  assert.equal(result.verified, true);
  assert.equal(result.after.activityCount, 0);
  assert.equal(result.after.unsentProgressCount, 1);
  assert.deepEqual(storage.dump(), retained);
  assert.deepEqual([...bodies.keys()], [theirs, orphan, "vault"]);
  assert.deepEqual(progress, originalProgress);

  const local = await measureLocalCache({ idb, storage });
  assert.equal(local.activityCount, 1);
  assert.equal(local.unsentProgressCount, 1);
  const originalDevice = createLocalRunStore({ idb, ownerId: () => owner, activityScope: "local" });
  const device = await measureLocalCache({ idb, storage, runStore: originalDevice });
  assert.equal(device.activityCount, 1);
  assert.equal(device.unsentProgressBytes, measure.unsentProgressBytes);
  const guest = createLocalRunStore({ idb, guestProgress: true });
  assert.equal((await measureLocalCache({ idb, storage, runStore: guest })).unsentProgressCount, 0);
  const unknown = createLocalRunStore({ idb, activityScope: "unverified" });
  const inactive = await clearLocalCache({ idb, storage, runStore: unknown,
    onBeforeClearCache: () => assert.fail("unverified recovery slot must not be reset") });
  assert.equal(inactive.before.activityCount, 0);
  assert.equal(inactive.before.unsentProgressCount, 0);
  await clearLocalCache({ idb, storage });
  assert.equal(storage.getItem(prefix + "vault"), null);
  assert.equal(storage.getItem(prefix + "vault/" + other), theirs);
  assert.deepEqual([...bodies.keys()], [theirs, orphan, "vault"]);
  assert.deepEqual(progress, originalProgress);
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
    cpSync("graph", join(stage, "graph"), { recursive: true });
    mkdirSync(join(stage, "src"), { recursive: true });
    cpSync(join("src", "ui-layout-prefs.mjs"), join(stage, "src", "ui-layout-prefs.mjs"));
    mkdirSync(join(stage, "platforms"), { recursive: true });
    for (const file of ["diagnostics-panel.mjs", "notices-panel.mjs", "system-registry.mjs", "first-load-notice.mjs"]) {
      cpSync(join("platforms", file), join(stage, "platforms", file));
    }
    for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]) {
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

test("Oracle: Iteration 2 replay viewer & cache regressions (VC1, VC4, VC5B, F-04, F-06, F-07, Sec #3, up.ok, timeline reuse, IDB reject, BLOCKING-1)", async () => {
  // VC4 & VC5B: both memory and IDB stores refuse single record > maxBytes BEFORE evicting & store exact UTF-8 byteLength
  for (const store of [
    createLocalRunStore({ idb: null, maxBytes: 500, maxRuns: 10 }),
    createLocalRunStore({ idb: createMockIndexedDB(), maxBytes: 500, maxRuns: 10 }),
  ]) {
    const small = { runId: "small-keep", appId: "rally", startedAt: 1, updatedAt: 1, synced: false, frames: [] };
    const r1 = await store.putRun(small);
    assert.equal(r1.stored, true);
    const saved = await store.getRun("small-keep");
    assert.equal(saved.byteLength, new TextEncoder().encode(JSON.stringify(saved)).length, "VC5B exact UTF-8 byteLength");

    const huge = { runId: "huge-reject", appId: "rally", startedAt: 2, updatedAt: 2, synced: false, pad: "x".repeat(600), frames: [] };
    const rHuge = await store.putRun(huge);
    assert.equal(rHuge.stored, false);
    assert.equal(rHuge.reason, "exceeds_max_bytes");
    assert.ok(await store.getRun("small-keep"), "VC4 must preserve existing unsynced runs");
    assert.equal(await store.getRun("huge-reject"), null);
  }

  // IDB reject guard in measureLocalCache
  const failingStore = { async stats() { throw new Error("SecurityError: IDB blocked"); } };
  const safeMeasure = await measureLocalCache({ idb: null, storage: null, runStore: failingStore });
  assert.equal(safeMeasure.runsCount, 0);
  assert.equal(safeMeasure.runsBytes, 0);

  // F-06 clearLocalCache hooks: skipped on cancel, called in order on confirm
  const hookOrder = [];
  const memStore = createLocalRunStore({ idb: null });
  await memStore.putRun({ runId: "r-clear", appId: "rally", startedAt: 1, updatedAt: 1, synced: false, frames: [] });
  const cancelled = await clearLocalCache({
    idb: null,
    storage: null,
    runStore: memStore,
    confirmFn: () => false,
    onBeforeClearCache: () => hookOrder.push("before-cancel"),
    onAfterClearCache: () => hookOrder.push("after-cancel"),
  });
  assert.equal(cancelled.cancelled, true);
  assert.deepEqual(hookOrder, []);
  const cleared = await clearLocalCache({
    idb: null,
    storage: null,
    runStore: memStore,
    confirmFn: () => true,
    onBeforeClearCache: () => hookOrder.push("before"),
    onAfterClearCache: ({ activityCleared }) => hookOrder.push(activityCleared ? "after:true" : "after:false"),
  });
  assert.equal(cleared.verified, true);
  assert.deepEqual(hookOrder, ["before", "after:true"]);

  // VC1 live setSpeed reschedules timer immediately + F-04 pause() emits
  const sSpeed = new liveSessionApi.RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n });
  const t0 = sSpeed.header.startedAt;
  sSpeed.start({ nowMs: t0 });
  sSpeed.tick({ interval: 800, mode: "play", now: t0 + 800 });
  sSpeed.tick({ interval: 800, mode: "play", now: t0 + 1600 });
  sSpeed.end({ nowMs: t0 + 2400 });
  const states = [];
  const ctrl = createReplayController(sSpeed.exportBundle(), {
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    onState: (st) => states.push({ playing: st.playing, cursor: st.cursor, speed: st.speed }),
  });
  ctrl.setSpeed(0.25);
  ctrl.play();
  const playStart = Date.now();
  ctrl.setSpeed(8);
  await new Promise((r) => setTimeout(r, 180));
  assert.ok(ctrl.cursor >= 1, `VC1 live setSpeed(8) should advance within 180ms (got cursor=${ctrl.cursor})`);
  assert.ok(Date.now() - playStart < 800);
  const lenBeforePause = states.length;
  ctrl.pause();
  assert.equal(ctrl.playing, false);
  assert.ok(states.length > lenBeforePause && states.at(-1).playing === false, "F-04 pause() must emit immediately");
  ctrl.close();

  // Minimal strict DOM for mountReplayPanel checks: Sec #3, up.ok, F-07 part 2, timeline node reuse, F-04 button text
  const byId = new Map();
  const makeNode = (tag) => {
    const node = {
      tagName: tag.toUpperCase(),
      id: "",
      className: "",
      textContent: "",
      hidden: false,
      disabled: false,
      value: "",
      type: "",
      accept: "",
      min: "",
      max: "",
      checked: false,
      selected: false,
      open: false,
      children: [],
      dataset: {},
      attributes: new Map(),
      parentElement: null,
      append(...kids) { for (const k of kids) if (k && typeof k === "object") { k.parentElement = this; this.children.push(k); } },
      prepend(...kids) { for (const k of kids.reverse()) if (k && typeof k === "object") { k.parentElement = this; this.children.unshift(k); } },
      insertBefore(n, ref) { n.parentElement = this; const idx = this.children.indexOf(ref); if (idx < 0) this.children.push(n); else this.children.splice(idx, 0, n); },
      replaceChildren(...kids) { this.children = []; this.append(...kids); },
      setAttribute(k, v) { this.attributes.set(k, String(v)); },
      getAttribute(k) { return this.attributes.get(k) ?? null; },
      removeAttribute(k) { this.attributes.delete(k); },
      querySelector() { return null; },
      click() { return this.onclick?.(); },
    };
    Object.defineProperty(node, "id", {
      get() { return this._id || ""; },
      set(v) { if (this._id) byId.delete(this._id); this._id = v; if (v) byId.set(v, node); },
    });
    return node;
  };
  const doc = { createElement: makeNode, getElementById: (id) => byId.get(id) ?? null, body: makeNode("body") };
  const controlsRoot = makeNode("div");
  const surface = makeNode("div");
  doc.body.append(surface, controlsRoot);

  let uploadOutcome = { ok: false, status: 413, data: { error: "Batch too large" } };
  let verifyCalls = 0;
  let verifyOutcome = { ok: true, status: 200, data: { ok: true, verified: false, status: "unverified_wasm_worker_limit", trust: "self_reported" } };
  const syncClient = {
    async listRuns() { return { items: [] }; },
    async uploadBundle() { return uploadOutcome; },
    async verifyRun() { verifyCalls++; return verifyOutcome; },
  };
  const panel = mountReplayPanel({
    doc,
    controlsRoot,
    surface,
    bannerParent: doc.body,
    appId: "rally",
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    runStore: createLocalRunStore({ idb: null }),
    syncClient,
    hosted: true,
    getActiveBundle: () => sSpeed.exportBundle(),
  });
  const goodBundle = sSpeed.exportBundle();
  await panel.openBundle(goodBundle);
  const firstBtnRef = doc.getElementById("replay-timeline").children[0];
  doc.getElementById("replay-step").click();
  assert.equal(doc.getElementById("replay-timeline").children[0], firstBtnRef, "timeline buttons must be reused across seeks");
  assert.equal(doc.getElementById("replay-timeline").children[1].getAttribute("aria-current"), "step");
  assert.equal(firstBtnRef.getAttribute("aria-current"), null);

  // F-04 Play -> Pause button text
  doc.getElementById("replay-play").click();
  assert.equal(doc.getElementById("replay-play").textContent, "Pause");
  doc.getElementById("replay-play").click();
  assert.equal(doc.getElementById("replay-play").textContent, "Play");

  // F-07 part 2: invalid frames: [] does NOT clobber open replay
  const detailBefore = doc.getElementById("replay-frame-detail").textContent;
  const badRes = await panel.openBundle({ format: "id.run/v1", header: goodBundle.header, frames: [] });
  assert.equal(badRes.ok, false);
  assert.equal(panel.isReplaying(), true);
  assert.equal(doc.getElementById("replay-frame-detail").textContent, detailBefore);

  // up.ok check before verifyRun
  await doc.getElementById("replay-server-verify").onclick();
  assert.equal(verifyCalls, 0);
  assert.equal(doc.getElementById("replay-verify-status").dataset.verifyState, "error");
  assert.match(doc.getElementById("replay-verify-status").textContent, /Batch too large/);

  // Sec #3: verified:false -> "ok", verified:true -> "verified"
  uploadOutcome = { ok: true, status: 200, data: {} };
  await doc.getElementById("replay-server-verify").onclick();
  assert.equal(verifyCalls, 1);
  assert.equal(doc.getElementById("replay-verify-status").dataset.verifyState, "ok");
  verifyOutcome = { ok: true, status: 200, data: { ok: true, verified: true, status: "verified", trust: "verified" } };
  await doc.getElementById("replay-server-verify").onclick();
  assert.equal(verifyCalls, 2);
  assert.equal(doc.getElementById("replay-verify-status").dataset.verifyState, "verified");
  panel.exitReplay();

  // BLOCKING-1: all 3 existing browser test routers include live-session.mjs in shared allowlist
  for (const rel of ["../test/notebook-browser.mjs", "../test/portable-browser.mjs", "../test/save-release-browser.mjs"]) {
    const src = readFileSync(new URL(rel, import.meta.url), "utf8");
    assert.match(src, /const shared = \[[^\]]*"live-session\.mjs"/, `${rel} must include live-session.mjs`);
  }
});

test("Oracle: Iteration 3 regressions (R2-BUG-3 uploadBundle 409, skipped message, BLOCKING-A/B guards, activity clearing)", async () => {
  // R2-BUG-3: createRunSyncClient.uploadBundle MUST fail closed on 409 without calling /frames
  const calledPaths = [];
  const sync409 = createRunSyncClient({
    origin: "https://id.test",
    enabled: () => true,
    fetchFn: async (url) => {
      calledPaths.push(new URL(url).pathname);
      return new Response(JSON.stringify({ error: "Run ID already exists with a different header." }), {
        status: 409,
        headers: { "content-type": "application/json" },
      });
    },
  });
  const s = new liveSessionApi.RunSession({ appId: "rally", buildSha256: "rally-1", seed: 1n });
  s.start();
  s.end();
  const up409 = await sync409.uploadBundle(s.exportBundle());
  assert.equal(up409.ok, false);
  assert.equal(up409.status, 409);
  assert.deepEqual(calledPaths, ["/try/runs/start"], "409 conflict on /start must NOT proceed to flushFrames");

  // Skipped upload message never prints "(undefined)"
  const byId = new Map();
  const makeNode = (tag) => {
    const node = {
      tagName: tag.toUpperCase(), id: "", className: "", textContent: "", hidden: false, disabled: false,
      value: "", type: "", accept: "", min: "", max: "", checked: false, selected: false, open: false,
      children: [], dataset: {}, attributes: new Map(), parentElement: null,
      append(...kids) { for (const k of kids) if (k && typeof k === "object") { k.parentElement = this; this.children.push(k); } },
      prepend(...kids) { for (const k of kids.reverse()) if (k && typeof k === "object") { k.parentElement = this; this.children.unshift(k); } },
      insertBefore(n, ref) { n.parentElement = this; const idx = this.children.indexOf(ref); if (idx < 0) this.children.push(n); else this.children.splice(idx, 0, n); },
      replaceChildren(...kids) { this.children = []; this.append(...kids); },
      setAttribute(k, v) { this.attributes.set(k, String(v)); },
      getAttribute(k) { return this.attributes.get(k) ?? null; },
      removeAttribute(k) { this.attributes.delete(k); },
      querySelector() { return null; },
      click() { return this.onclick?.(); },
    };
    Object.defineProperty(node, "id", {
      get() { return this._id || ""; },
      set(v) { if (this._id) byId.delete(this._id); this._id = v; if (v) byId.set(v, node); },
    });
    return node;
  };
  const doc = { createElement: makeNode, getElementById: (id) => byId.get(id) ?? null, body: makeNode("body") };
  const controlsRoot = makeNode("div");
  const surface = makeNode("div");
  doc.body.append(surface, controlsRoot);
  mountReplayPanel({
    doc, controlsRoot, surface, bannerParent: doc.body, appId: "rally",
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    runStore: createLocalRunStore({ idb: null }),
    syncClient: {
      async listRuns() { return { items: [] }; },
      async uploadBundle() { return { skipped: true }; },
      async verifyRun() { assert.fail("verifyRun must not be called when upload is skipped"); },
    },
    hosted: true,
    getActiveBundle: () => s.exportBundle(),
  });
  await doc.getElementById("replay-server-verify").onclick();
  assert.equal(doc.getElementById("replay-verify-status").dataset.verifyState, "error");
  assert.doesNotMatch(doc.getElementById("replay-verify-status").textContent, /undefined/);

  // BLOCKING-A/B & R2-BUG-1/2/3 source contract assertions on player.mjs & activity.mjs
  const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.doesNotMatch(playerSrc, /status\s*!==\s*409/, "player.mjs must not swallow /start 409 conflicts");
  assert.match(playerSrc, /function sendKeys\(keys\)\s*\{\s*if \(replayActive \|\| !keys/, "sendKeys must guard replayActive");
  assert.match(playerSrc, /const active=\(\)=>!replayActive && !restoring/, "arcadeControls.active must guard replayActive");
  assert.match(playerSrc, /if \(replayActive \|\| restoring \|\| document\.body\.dataset\.state !== "ready"\) return;/, "update() must guard replayActive");
  assert.match(playerSrc, /function paint\(preserve = false, steering = false\)\s*\{\s*if \(replayActive\) return/, "paint() must return early before trail/settle when replayActive");
  assert.match(playerSrc, /if \(replayActive\) \{\s*deferredAlarms\.add\(id\);/, "schedule() must defer alarms during replayActive");
  assert.match(playerSrc, /bootedFromSnapshot = true/, "enableRecovery initial restore must set bootedFromSnapshot");
  assert.match(playerSrc, /payload: bootedFromSnapshot \? \{ restoredActivity: true, restoredFromSnapshot: true \} : undefined/, "boot startFreshRunSession must propagate restoredFromSnapshot");
  assert.match(playerSrc, /document\.querySelector\("\.ld-manual"\)\?\.remove\(\);/, "controls() must deduplicate loomGuide");
  assert.match(playerSrc, /runSession\.pause\(\{ seat: player, reason: "step_sync", nowMs: now \}\);[\s\S]{0,400}app\.sendHostEvent/, "tick() must pause before sendHostEvent");
  const activitySrc = readFileSync(new URL("../player/activity.mjs", import.meta.url), "utf8");
  assert.match(activitySrc, /function reset\(\)\s*\{\s*if \(!active\(\) \|\| stopped \|\| clearing\) return false;/);
  assert.match(activitySrc, /async function forget\(\)\s*\{\s*if \(!active\(\) \|\| stopped \|\| clearing\) return false;/);
  assert.match(activitySrc, /const canReplace=\(\)=>active\(\) && !stopped && !clearing/);
});

test("Oracle: Iteration 4 regressions (R3-BUG-1 withSuppressedHook, R3-GAP-1/2 & R3-NOTE-6 replayActive guards, failed import preserves verifyState)", async () => {
  // Source contract checks on player.mjs for R3-BUG-1, R3-GAP-1, R3-GAP-2, and R3-NOTE-6
  const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(playerSrc, /const withSuppressedHook = \(fn\) => \{\s*const prevSuppress = suppressAppHook;/);
  assert.match(playerSrc, /rawApp\.sendHostEvent = \(eventObj\) => \{\s*withSuppressedHook\(\(\) => origSendHostEvent\(eventObj\)\);/);
  assert.match(playerSrc, /rawApp\.update = \(participant, text\) => \{\s*withSuppressedHook\(\(\) => origUpdate\(participant, text\)\);/);
  assert.match(playerSrc, /rawApp\.updateBytes = \(participant, bytes\) => \{\s*withSuppressedHook\(\(\) => origUpdateBytes\(participant, bytes\)\);/);
  assert.match(playerSrc, /rawApp\.reset = \(nextSeed = 0n\) => \{\s*withSuppressedHook\(\(\) => origReset\(nextSeed\)\);/);
  assert.match(playerSrc, /const active=\(\)=>!replayActive && !locked && !pair\?\.live;/, "R3-GAP-1: enableRecovery active() must guard replayActive");
  assert.match(playerSrc, /send:key=>\{\s*if \(replayActive\) return;\s*if \(key==="restart"\) paused=awaitingStart=false;/, "R3-GAP-2: asteroids installFlight send must guard replayActive");
  assert.match(playerSrc, /forget\.onclick = \(\)=>\{\s*if \(replayActive\) return;/, "R3-NOTE-6: gameShelf forget.onclick must guard replayActive");
  assert.match(playerSrc, /if \(replayActive \|\| restoring \|\| original !== app\) throw Error\(/, "R3-NOTE-6: checklistHost.commit must guard replayActive");
  assert.match(playerSrc, /replace\(candidate\) \{\s*if \(replayActive\) throw new Error\("Exit Replay Mode before replacing the notebook\."\);\s*\$\("records"\)\.textContent=candidate\.recordsRaw\(\);\s*const prevSession = runSession;\s*app=instrumentApp\(candidate\);/, "R3-NOTE-6/R4-CHAL2-MED-1: notebookEditor.replace must throw during replayActive and instrument replacement");

  // replay-viewer.mjs:1303: failed file import preserves active verified replay's verifyState (and sets error when closed)
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  controlsRoot.id = "controls";
  const surface = doc.createElement("div");
  surface.id = "surface";
  doc.body.append(surface, controlsRoot);

  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await runtimeApi.computeWasmSha256(wasmBytes);
  const guest = await runtimeApi.WebWasmApp.instantiate(wasmBytes, 77n);
  const session = new liveSessionApi.RunSession({
    appId: "synth-wasm",
    buildSha256: sha,
    seed: 77n,
    guest,
    checkpointStride: 1,
  });
  session.start();
  session.input("go");
  session.end();
  const validBundle = session.exportBundle();

  const panel = mountReplayPanel({
    doc,
    controlsRoot,
    surface,
    bannerParent: doc.body,
    appId: "synth-wasm",
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    runStore: createLocalRunStore({ idb: null }),
    getActiveBundle: () => validBundle,
    getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
    getExpectedBuildSha256: () => sha,
  });

  const statusEl = doc.getElementById("replay-verify-status");
  const importInput = doc.getElementById("replay-file");

  // When NO replay is open, invalid file import sets verifyState = "error"
  importInput.files = [{ async arrayBuffer() { return new TextEncoder().encode("not-json").buffer; } }];
  await importInput.onchange();
  assert.equal(statusEl.dataset.verifyState, "error");

  // When a verified replay IS open, invalid file import keeps verifyState === "verified" while showing error text
  await panel.openBundle(validBundle);
  assert.equal(statusEl.dataset.verifyState, "verified");
  importInput.files = [{ async arrayBuffer() { return new TextEncoder().encode('{"bad":true}').buffer; } }];
  await importInput.onchange();
  assert.equal(panel.isReplaying(), true);
  assert.equal(statusEl.dataset.verifyState, "verified");
  assert.match(statusEl.textContent, /Could not open replay file:/);
  panel.exitReplay();
});

test("Oracle: Iteration 5 replay-viewer regressions (openBundle, loadBtn, export catches preserve verifyState; omitted runStore safe)", async () => {
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  controlsRoot.id = "controls";
  const surface = doc.createElement("div");
  surface.id = "surface";
  doc.body.append(surface, controlsRoot);

  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await runtimeApi.computeWasmSha256(wasmBytes);
  const guest = await runtimeApi.WebWasmApp.instantiate(wasmBytes, 88n);
  const session = new liveSessionApi.RunSession({
    appId: "synth-wasm",
    buildSha256: sha,
    seed: 88n,
    guest,
    checkpointStride: 1,
  });
  session.start();
  session.input("go");
  session.end();
  const validBundle = session.exportBundle();

  // Omitting runStore must NOT trigger an unhandled rejection
  const rejections = [];
  const onReject = (err) => rejections.push(err);
  process.on("unhandledRejection", onReject);
  try {
    const noStorePanel = mountReplayPanel({
      doc,
      controlsRoot: doc.createElement("div"),
      surface: doc.createElement("div"),
      bannerParent: doc.body,
      appId: "synth-wasm",
      deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
      getActiveBundle: () => null,
    });
    await noStorePanel.refreshRunList();
    await new Promise((r) => setTimeout(r, 20));
    assert.equal(rejections.length, 0, `Unexpected unhandled rejection: ${rejections[0]}`);
  } finally {
    process.off("unhandledRejection", onReject);
  }

  let failExport = false;
  const wrappedDeps = {
    ...runtimeApi,
    ...rendererApi,
    ...liveSessionApi,
    exportRunJson: (b) => { if (failExport) throw new Error("json export boom"); return liveSessionApi.exportRunJson(b); },
    exportRunPack: (b) => { if (failExport) throw new Error("pack export boom"); return liveSessionApi.exportRunPack(b); },
    exportStandaloneReplayHtml: (b) => { if (failExport) throw new Error("html export boom"); return liveSessionApi.exportStandaloneReplayHtml(b); },
  };
  const syncClient = {
    listRuns: async () => ({ items: [{ runId: "bad-remote", appId: "synth-wasm", frameCount: 0, trust: "self_reported" }] }),
    fetchRun: async () => { throw new Error("remote 500"); },
  };
  const panel = mountReplayPanel({
    doc,
    controlsRoot,
    surface,
    bannerParent: doc.body,
    appId: "synth-wasm",
    hosted: true,
    canSync: () => true,
    syncClient,
    deps: wrappedDeps,
    runStore: createLocalRunStore({ idb: null }),
    getActiveBundle: () => validBundle,
    getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
    getExpectedBuildSha256: () => sha,
  });
  await panel.refreshRunList();
  const statusEl = doc.getElementById("replay-verify-status");
  const sourceSelect = doc.getElementById("replay-source");
  const loadBtn = doc.getElementById("replay-load");
  const dlJsonBtn = doc.getElementById("replay-export-json");
  const dlPackBtn = doc.getElementById("replay-export-pack");
  const dlHtmlBtn = doc.getElementById("replay-export-html");

  // When NO replay is open, structural error sets verifyState = "error"
  await panel.openBundle({ format: "id.run/v1", header: { runId: "bad" }, frames: [] });
  assert.equal(statusEl.dataset.verifyState, "error");

  // Open a verified replay
  await panel.openBundle(validBundle);
  assert.equal(panel.isReplaying(), true);
  assert.equal(statusEl.dataset.verifyState, "verified");

  // openBundle(!structural.ok) preserves verifyState === "verified" while replay is open
  await panel.openBundle({ format: "id.run/v1", header: { runId: "bad" }, frames: [] });
  assert.equal(panel.isReplaying(), true);
  assert.equal(statusEl.dataset.verifyState, "verified");
  assert.match(statusEl.textContent, /Could not open replay:/);

  // loadBtn error preserves verifyState === "verified" while replay is open
  sourceSelect.value = "bad-remote";
  await loadBtn.onclick();
  assert.equal(panel.isReplaying(), true);
  assert.equal(statusEl.dataset.verifyState, "verified");
  assert.match(statusEl.textContent, /remote 500/);

  // Export button errors preserve verifyState === "verified" while replay is open
  failExport = true;
  for (const [btn, label] of [
    [dlJsonBtn, /json export boom/],
    [dlPackBtn, /pack export boom/],
    [dlHtmlBtn, /html export boom/],
  ]) {
    await btn.onclick();
    assert.equal(panel.isReplaying(), true);
    assert.equal(statusEl.dataset.verifyState, "verified");
    assert.match(statusEl.textContent, label);
  }
  panel.exitReplay();
});

test("a standalone run page hides private server verification unless it can sync", () => {
  for (const [sync, hidden] of [[false, true], [true, false]]) {
    const doc = createStrictMockDocument();
    const standaloneRoot = doc.createElement("main");
    doc.body.append(standaloneRoot);
    mountReplayPanel({
      doc,
      standaloneRoot,
      appId: "synth-wasm",
      hosted: true,
      canSync: () => sync,
      deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
      runStore: createLocalRunStore({ idb: null }),
    });
    assert.equal(doc.getElementById("replay-server-verify").hidden, hidden);
  }
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  doc.body.append(controlsRoot);
  mountReplayPanel({ doc, controlsRoot, surface: doc.createElement("div"), bannerParent: doc.body,
    appId: "synth-wasm", hosted: true, canSync: () => false, getActiveBundle: () => null,
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi }, runStore: createLocalRunStore({ idb: null }) });
  // Inside the player the button stays, so a signed-out player learns why it is unavailable.
  assert.equal(doc.getElementById("replay-server-verify").hidden, false);
});

test("an open still checking its run cannot reopen replay after exit or a newer open", async () => {
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  const surface = doc.createElement("div");
  doc.body.append(surface, controlsRoot);
  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await runtimeApi.computeWasmSha256(wasmBytes);
  const record = async (seed) => {
    const guest = await runtimeApi.WebWasmApp.instantiate(wasmBytes, seed);
    const session = new liveSessionApi.RunSession({ appId: "synth-wasm", buildSha256: sha, seed, guest, checkpointStride: 1 });
    session.start();
    session.input("go");
    session.end();
    return session.exportBundle();
  };
  const [first, second] = [await record(41n), await record(42n)];
  // Hold the structural check for the first bundle until the test releases it.
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  const deps = {
    ...runtimeApi,
    ...rendererApi,
    ...liveSessionApi,
    verifyRunTranscript: async (bundle, options) => {
      if (bundle === first) await held;
      return liveSessionApi.verifyRunTranscript(bundle, options);
    },
  };
  const panel = mountReplayPanel({
    doc,
    controlsRoot,
    surface,
    bannerParent: doc.body,
    appId: "synth-wasm",
    deps,
    runStore: createLocalRunStore({ idb: null }),
    getActiveBundle: () => null,
    getCreateGuest: () => (seed) => runtimeApi.WebWasmApp.instantiate(wasmBytes, seed),
    getExpectedBuildSha256: () => sha,
  });
  const statusEl = doc.getElementById("replay-verify-status");
  const idle = statusEl.textContent;

  // Exit while the open waits: releasing it afterwards changes nothing.
  const pending = panel.openBundle(first);
  panel.exitReplay();
  release();
  assert.deepEqual(await pending, { ok: false, status: "superseded" });
  assert.equal(panel.isReplaying(), false);
  assert.equal(statusEl.textContent, idle);

  // A newer open wins over an older one that finishes later.
  let releaseAgain;
  const heldAgain = new Promise((resolve) => { releaseAgain = resolve; });
  deps.verifyRunTranscript = async (bundle, options) => {
    if (bundle === first) await heldAgain;
    return liveSessionApi.verifyRunTranscript(bundle, options);
  };
  const older = panel.openBundle(first);
  await panel.openBundle(second);
  assert.equal(panel.isReplaying(), true);
  const shown = statusEl.textContent;
  releaseAgain();
  assert.deepEqual(await older, { ok: false, status: "superseded" });
  assert.equal(statusEl.textContent, shown);
  assert.equal(panel.isReplaying(), true);
  panel.exitReplay();
  assert.equal(panel.isReplaying(), false);
});

test("Oracle: Iteration 6 replay-viewer regressions (R5-CHAL2-STANDALONE-VERIFYSTATE, R5-CHAL2-EXIT-STALE-ACTIVEBUNDLE, R5-CHAL2-UNHANDLED-RENDER, notebook player contracts)", async () => {
  const doc = createStrictMockDocument();
  const controlsRoot = doc.createElement("div");
  controlsRoot.id = "controls";
  const surface = doc.createElement("div");
  surface.id = "surface";
  const standaloneRoot = doc.createElement("div");
  standaloneRoot.id = "standalone";
  doc.body.append(surface, controlsRoot, standaloneRoot);

  const wasmBytes = buildSyntheticRocWasmBytes();
  const sha = await runtimeApi.computeWasmSha256(wasmBytes);
  const mkBundle = async (seed, inputText) => {
    const guest = await runtimeApi.WebWasmApp.instantiate(wasmBytes, seed);
    const s = new liveSessionApi.RunSession({
      appId: "synth-wasm",
      buildSha256: sha,
      seed,
      guest,
      checkpointStride: 1,
    });
    s.start();
    s.input(inputText);
    s.end();
    return s.exportBundle();
  };
  const archivedBundle = await mkBundle(91n, "archived");
  const liveBundle = await mkBundle(92n, "live");

  // 1. R5-CHAL2-STANDALONE-VERIFYSTATE: all 6 guards check (!controller), not (!inReplayMode || !controller)
  let failExport = false;
  const standaloneDeps = {
    ...runtimeApi,
    ...rendererApi,
    ...liveSessionApi,
    exportRunJson: (b) => { if (failExport) throw new Error("standalone json boom"); return liveSessionApi.exportRunJson(b); },
    exportRunPack: (b) => { if (failExport) throw new Error("standalone pack boom"); return liveSessionApi.exportRunPack(b); },
    exportStandaloneReplayHtml: (b) => { if (failExport) throw new Error("standalone html boom"); return liveSessionApi.exportStandaloneReplayHtml(b); },
  };
  const standalonePanel = mountReplayPanel({
    doc,
    standaloneRoot,
    appId: "synth-wasm",
    hosted: true,
    canSync: () => true,
    syncClient: {
      listRuns: async () => ({ items: [{ runId: "standalone-bad", appId: "synth-wasm", frameCount: 0, trust: "self_reported" }] }),
      fetchRun: async () => { throw new Error("standalone remote 500"); },
    },
    deps: standaloneDeps,
    runStore: createLocalRunStore({ idb: null }),
    getActiveBundle: () => liveBundle,
    getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
    getExpectedBuildSha256: () => sha,
  });
  await standalonePanel.refreshRunList();
  const sStatus = doc.getElementById("replay-verify-status");
  await standalonePanel.openBundle(archivedBundle);
  assert.equal(standalonePanel.isReplaying(), false, "standalone mode leaves inReplayMode false");
  assert.equal(sStatus.dataset.verifyState, "verified");

  // :1165 openBundle invalid
  await standalonePanel.openBundle({ format: "id.run/v1", header: { runId: "bad" }, frames: [] });
  assert.equal(sStatus.dataset.verifyState, "verified");
  // :1287 loadBtn fetchRun failure
  doc.getElementById("replay-source").value = "standalone-bad";
  await doc.getElementById("replay-load").onclick();
  assert.equal(sStatus.dataset.verifyState, "verified");
  // :1303 importFile invalid JSON
  doc.getElementById("replay-file").files = [{ async arrayBuffer() { return new TextEncoder().encode("not-json").buffer; } }];
  await doc.getElementById("replay-file").onchange();
  assert.equal(sStatus.dataset.verifyState, "verified");
  // :1323, :1333, :1343 export failures
  failExport = true;
  for (const id of ["replay-export-json", "replay-export-pack", "replay-export-html"]) {
    await doc.getElementById(id).onclick();
    assert.equal(sStatus.dataset.verifyState, "verified", `${id} must preserve verified in standalone mode`);
  }
  standalonePanel.exitReplay();
  await doc.getElementById("replay-export-json").onclick();
  assert.equal(sStatus.dataset.verifyState, "error", "after exitReplay, failed export sets error");

  // 2. R5-CHAL2-EXIT-STALE-ACTIVEBUNDLE: exitReplay() clears activeViewerBundle so exports & serverVerify use liveBundle
  const eDoc = createStrictMockDocument();
  const eControls = eDoc.createElement("div");
  eControls.id = "controls";
  const eSurface = eDoc.createElement("div");
  eSurface.id = "surface";
  eDoc.body.append(eSurface, eControls);
  const exportedRunIds = [];
  const uploadedRunIds = [];
  const origSetTimeout = globalThis.setTimeout;
  const origCreateObjectUrl = URL.createObjectURL;
  URL.createObjectURL = () => "blob:mock-url";
  globalThis.setTimeout = (fn, ms, ...args) => {
    const t = origSetTimeout(fn, ms, ...args);
    t.unref?.();
    return t;
  };
  try {
    const ePanel = mountReplayPanel({
      doc: eDoc,
      controlsRoot: eControls,
      surface: eSurface,
      bannerParent: eDoc.body,
      appId: "synth-wasm",
      hosted: true,
      canSync: () => true,
      syncClient: {
        listRuns: async () => ({ items: [] }),
        uploadBundle: async (b) => { uploadedRunIds.push(b.header.runId); return { ok: true, status: 200, data: {} }; },
        verifyRun: async () => ({ ok: true, status: 200, data: { ok: true, verified: true, status: "verified", trust: "verified" } }),
      },
      deps: {
        ...runtimeApi,
        ...rendererApi,
        ...liveSessionApi,
        exportRunJson: (b) => { exportedRunIds.push(b.header.runId); return liveSessionApi.exportRunJson(b); },
      },
      runStore: createLocalRunStore({ idb: null }),
      getActiveBundle: () => liveBundle,
      getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
      getExpectedBuildSha256: () => sha,
    });
    await ePanel.openBundle(archivedBundle);
    await eDoc.getElementById("replay-export-json").onclick();
    assert.equal(exportedRunIds.at(-1), archivedBundle.header.runId);
    ePanel.exitReplay();
    await eDoc.getElementById("replay-export-json").onclick();
    assert.equal(exportedRunIds.at(-1), liveBundle.header.runId, "export after exitReplay must target active live run");
    await eDoc.getElementById("replay-server-verify").onclick();
    assert.equal(uploadedRunIds.at(-1), liveBundle.header.runId, "serverVerify after exitReplay must target active live run");
  } finally {
    URL.createObjectURL = origCreateObjectUrl;
    globalThis.setTimeout = origSetTimeout;
  }

  // 3. R5-CHAL2-UNHANDLED-RENDER: throwing onRenderReplayView never leaks unhandledRejection and preserves verifyState
  const rDoc = createStrictMockDocument();
  const rControls = rDoc.createElement("div");
  rControls.id = "controls";
  const rSurface = rDoc.createElement("div");
  rSurface.id = "surface";
  rDoc.body.append(rSurface, rControls);
  const rejections = [];
  const onReject = (err) => rejections.push(err);
  process.on("unhandledRejection", onReject);
  try {
    const rPanel = mountReplayPanel({
      doc: rDoc,
      controlsRoot: rControls,
      surface: rSurface,
      bannerParent: rDoc.body,
      appId: "synth-wasm",
      deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
      runStore: createLocalRunStore({ idb: null }),
      getActiveBundle: () => liveBundle,
      getCreateGuest: () => (s) => runtimeApi.WebWasmApp.instantiate(wasmBytes, s),
      getExpectedBuildSha256: () => sha,
      onRenderReplayView: async () => { throw new Error("render boom"); },
    });
    await rPanel.openBundle(liveBundle);
    await new Promise((r) => setTimeout(r, 20));
    assert.equal(rejections.length, 0, `Unexpected unhandledRejection: ${rejections[0]}`);
    assert.equal(rDoc.getElementById("replay-verify-status").dataset.verifyState, "verified");
    assert.match(rDoc.getElementById("replay-verify-status").textContent, /render boom/);
    rPanel.exitReplay();
  } finally {
    process.off("unhandledRejection", onReject);
  }

  // 4. Player notebook source contracts (R5-CHAL2-NB-STALE-GUEST & R5-CHAL2-NB-DOM-LOST)
  const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(playerSrc, /notebookNodes = \[\.\.\.surface\.childNodes\];/);
  assert.match(playerSrc, /if \(notebookNodes\?\.length && notebookNodes\.some\(\(n\) => !surface\.contains\(n\)\)\) \{\s*surface\.classList\.add\("nb-surface"\);\s*surface\.replaceChildren\(\.\.\.notebookNodes\);\s*\}/);
  assert.match(playerSrc, /archiveDetachedSession\(prevSession, "notebook_replace"\);[\s\S]{0,220}payload: \{ restoredFromSnapshot: true, notebookReplace: true \}/);
});

test("signed-out device owner oracle • listRuns omits mine=1 when canSync is false and device uploads require a matching authenticated session", async () => {
  const seenUrls = [];
  const syncClient = createRunSyncClient({
    origin: "https://example.test",
    enabled: () => true,
    ownerId: () => null,
    fetchFn: async (url) => {
      seenUrls.push(String(url));
      return { ok: true, status: 200, async json() { return { items: [], nextCursor: null }; } };
    },
  });
  await syncClient.listRuns({ appId: "comet-rally", mine: false, limit: 20 });
  assert.equal(seenUrls.length, 1);
  const anonUrl = new URL(seenUrls[0]);
  assert.equal(anonUrl.pathname, "/try/runs");
  assert.equal(anonUrl.searchParams.get("appId"), "comet-rally");
  assert.equal(anonUrl.searchParams.get("mine"), null, "signed-out listRuns must omit mine=1 to avoid HTTP 401");
  assert.equal(anonUrl.searchParams.get("limit"), "20");

  await syncClient.listRuns({ appId: "comet-rally", mine: true, limit: 20 });
  assert.equal(new URL(seenUrls[1]).searchParams.get("mine"), "1");

  const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(playerSrc, /function verifiedRunSyncOwner\(\) \{\s*return !locked && \(!device \|\| deviceSession\)/);
  assert.match(playerSrc, /if \(device\) deviceSession=await signedInDevice\(recoveryOwner\);/);
  assert.match(playerSrc, /function flushRunToServer[\s\S]{0,190}\|\| !verifiedRunSyncOwner\(\)\) return Promise\.resolve\(\);/);
  assert.match(playerSrc, /if \(runSync && isRunHosted\(\) && verifiedRunSyncOwner\(\) && bundle\.frames\.length\)/);
  assert.match(playerSrc, /ownerId: \(\) => verifiedRunSyncOwner\(\)/);
  assert.match(playerSrc, /canSync: \(\) => isRunHosted\(\) && Boolean\(verifiedRunSyncOwner\(\)\)/);

  const storeCss = readFileSync(new URL("../store/store.css", import.meta.url), "utf8");
  assert.match(storeCss, /#player\[open\]\s*\{[\s\S]*?display:\s*flex;[\s\S]*?flex-direction:\s*column;[\s\S]*?height:\s*min\(94dvh,\s*920px\);/);
  const playerCss = readFileSync(new URL("../player/player.css", import.meta.url), "utf8");
  assert.match(playerCss, /@media \(max-height: 700px\) and \(min-width: 600px\)[\s\S]*?max-width:\s*min\(100%,\s*62dvh\);/);
});

test("Oracle: one sync switch defaults on for games, protects private-only preferences across reload and excludes Pool", () => {
  for (const [appId, legacy, eligible] of [["asteroids", false, true], ["asteroids", true, false], ["pool", false, false]]) {
    const values = new Map();
    const storage = { getItem: k => values.get(k), setItem: (k, v) => values.set(k, v) };
    if (legacy) values.set("id.runs.consent.v1", JSON.stringify({ privateArchive: true, publicGraph: false }));
    function panel() {
      const doc = createStrictMockDocument();
      const controlsRoot = doc.createElement("div");
      doc.body.append(controlsRoot);
      const view = mountReplayPanel({ doc, controlsRoot, surface: doc.createElement("div"), bannerParent: doc.body,
        appId, hosted: true, defaultPrivate: true, storage, deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
        runStore: createLocalRunStore({ idb: null }) });
      assert.ok(!doc.getElementById("replay-consent-public"));
      return { view, box: doc.getElementById("replay-consent-private") };
    }
    const first = panel();
    assert.equal(first.box.checked, true);
    assert.deepEqual(first.view.getConsent(), { privateArchive: true, publicGraph: eligible });
    first.box.checked = false;
    first.box.onchange();
    const next = panel();
    assert.equal(next.box.checked, false);
    next.box.checked = true;
    next.box.onchange();
    assert.deepEqual(next.view.getConsent(), { privateArchive: true, publicGraph: eligible });
  }
});

test("Replay cache keeps unacknowledged checks ahead of settled runs and never evicts another owner", async () => {
  const owner = "u-" + "a".repeat(64);
  const other = "u-" + "b".repeat(64);
  const row = (playerId, runId, at, extra) => ({ runId, updatedAt: at, appId: "bricks", synced: true,
    header: { runId, participants: [{ seat: 1, playerId }] }, ...extra });
  for (const idb of [null, createMockIndexedDB()]) {
    let current = owner;
    const store = createLocalRunStore({ idb, maxRuns: 2, ownerId: () => current });
    await store.putRun(row(owner, "retry", 1, { verificationStatus: "rank_pending", verifyAfter: 12345 }));
    await store.putRun(row(owner, "complete", 2, { verified: true }));
    const write = await store.putRun(row(owner, "newer", 3, { verified: true }));
    assert.deepEqual(write.evictedRunIds, ["complete"]);
    assert.equal((await store.stats()).unsyncedCount, 1);
    const read = store.getRun("retry");
    current = other;
    if (idb) assert.equal(await read, null);
    assert.equal(await store.getRun("retry"), null);
    assert.equal((await store.listRuns()).length, 0);
    assert.equal((await store.stats()).count, 0);
    assert.equal((await store.putRun(row(owner, "retry", 4))).stored, false);
    assert.equal(await store.deleteRun("retry"), false);
    await store.clearRuns();
    if (idb) {
      const second = createLocalRunStore({ idb, maxRuns: 2, ownerId: () => other });
      assert.equal((await second.putRun(row(other, "newer", 4))).stored, false);
      assert.equal((await second.putRun(row(other, "other", 5))).reason, "cache_full");
      assert.equal((await second.stats()).count, 0);
      assert.equal((await measureLocalCache({ idb })).runsCount, 0);
      await clearLocalCache({ idb, includeActivity: false });
    }
    current = owner;
    assert.equal((await store.listRuns()).length, 2);
    assert.equal((await store.getRun("retry")).verificationStatus, "rank_pending");
  }
});
