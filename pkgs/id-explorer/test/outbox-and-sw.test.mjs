import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { readFileSync } from "node:fs";

function loadServiceWorker({ online = true, precached = new Map() } = {}) {
  const listeners = new Map();
  const stores = new Map();
  const ensureStore = (name) => {
    if (!stores.has(name)) stores.set(name, new Map());
    return stores.get(name);
  };
  const shell = ensureStore("id-launchpad-shell-v11");
  for (const [k, v] of precached) shell.set(k, v);

  const caches = {
    async open(name) {
      const m = ensureStore(name);
      return {
        async add(req) {
          const url = typeof req === "string" ? req : req.url;
          m.set(url, new Response("cached:" + url, { status: 200 }));
        },
        async match(req) {
          const url = typeof req === "string" ? req : req.url;
          return m.get(url) ?? undefined;
        },
        async put(req, res) {
          const url = typeof req === "string" ? req : req.url;
          m.set(url, res);
        },
      };
    },
    async match(req, opts) {
      const raw = typeof req === "string" ? req : req.url;
      const url = new URL(raw, "https://launchpad.test").href;
      if (opts?.cacheName !== undefined) {
        const m = stores.get(opts.cacheName);
        if (!m) return undefined;
        return m.get(url) ?? m.get(raw) ?? undefined;
      }
      for (const m of stores.values()) {
        if (m.has(url)) return m.get(url);
        if (m.has(raw)) return m.get(raw);
      }
      return undefined;
    },
    async keys() { return [...stores.keys()]; },
    async delete(k) { return stores.delete(k); },
  };

  const fetchCalls = [];
  const fetchOptions = [];
  const mockFetch = async (req, options) => {
    fetchOptions.push(options);
    const url = typeof req === "string" ? req : req.url;
    fetchCalls.push(url);
    if (!online) throw new TypeError("Network offline");
    return new Response("live:" + url, { status: 200 });
  };

  const self = {
    location: { origin: "https://launchpad.test" },
    addEventListener: (type, fn) => listeners.set(type, fn),
    skipWaiting: () => Promise.resolve(),
    clients: { claim: () => Promise.resolve() },
  };

  const code = readFileSync(new URL("../store/sw.js", import.meta.url), "utf8");
  vm.runInNewContext(code, { self, caches, fetch: mockFetch, URL, Request, Response, Promise, Set, Number });

  return { listeners, stores, fetchCalls, fetchOptions };
}

test("store/sw.js bypasses APIs, player, downloads, upgrades, non-GET, and override queries", () => {
  const { listeners } = loadServiceWorker();
  const bypassCases = [
    ["GET", "https://launchpad.test/try/graph/api?q=hello", {}],
    ["GET", "https://launchpad.test/try/community/stream", { upgrade: "websocket" }],
    ["GET", "https://launchpad.test/try/store/api", {}],
    ["GET", "https://launchpad.test/try/player/?app=chess", {}],
    ["GET", "https://launchpad.test/try/super", {}],
    ["GET", "https://launchpad.test/try/super/", {}],
    ["GET", "https://launchpad.test/try/super/main.mjs", {}],
    ["GET", "https://launchpad.test/try/midway.download", {}],
    ["GET", "https://launchpad.test/try/store/?iroh_id=abc", {}],
    ["POST", "https://launchpad.test/try/store/", {}],
    ["GET", "https://other.test/try/store/", {}],
  ];
  for (const [method, url, hdrs] of bypassCases) {
    let intercepted = false;
    listeners.get("fetch")({
      request: { method, url, mode: "navigate", headers: new Headers(hdrs) },
      respondWith: () => { intercepted = true; },
      waitUntil: () => {},
    });
    assert.equal(intercepted, false, `Expected bypass for ${method} ${url}`);
  }
});

test("store/sw.js refreshes code even on a cache hit and retains offline UI", async () => {
  for (const online of [true, false]) {
    const { listeners, stores, fetchOptions } = loadServiceWorker({ online });
    const revalidate = [
      "store/account.mjs", "store/store.mjs", "community/panel.css", "community/panel.mjs",
      "system/system.mjs", "system/system.css", "platforms/adapters/chip8.mjs",
      "src/board-specs.mjs", "src/vendored-cartridges.json",
    ];
    for (const path of [...revalidate, "store/icon.svg", "src/other.json", "platforms/trail.wasm"]) {
      const url = "https://launchpad.test/try/" + path;
      stores.set("id-launchpad-assets-v5", new Map([[url, new Response("old")]]));
      let response;
      listeners.get("fetch")({
        request: { method: "GET", url, mode: "cors", headers: new Headers() },
        respondWith: (p) => { response = p; },
        waitUntil: () => {},
      });
      assert.equal(await (await response).text(), online && revalidate.includes(path) ? "live:" + url : "old", path);
      assert.equal(fetchOptions.at(-1)?.cache, revalidate.includes(path) ? "no-cache" : undefined, path);
    }
  }
});

test("store/sw.js uses offline fallback for navigations and revalidates UI assets", async () => {
  const offlineMap = new Map([
    ["https://launchpad.test/try/store/", new Response("cached-store", { status: 200 })],
    ["https://launchpad.test/try/graph/", new Response("cached-graph", { status: 200 })],
  ]);
  const { listeners } = loadServiceWorker({ online: false, precached: offlineMap });

  let storeResp;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/store/some-page", mode: "navigate", headers: new Headers() },
    respondWith: (p) => { storeResp = p; },
    waitUntil: () => {},
  });
  assert.equal(await (await storeResp).text(), "cached-store");

  let graphResp;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/graph/nodes", mode: "navigate", headers: new Headers() },
    respondWith: (p) => { graphResp = p; },
    waitUntil: () => {},
  });
  assert.equal(await (await graphResp).text(), "cached-graph");

  // Online code requests revalidate on each visit.
  const onlineSw = loadServiceWorker({ online: true });
  const bgTasks = [];
  let firstAsset, secondAsset;
  const assetReq = { method: "GET", url: "https://launchpad.test/try/community/audio.mjs", mode: "cors", headers: new Headers() };
  onlineSw.listeners.get("fetch")({ request: assetReq, respondWith: (p) => { firstAsset = p; }, waitUntil: (p) => bgTasks.push(p) });
  assert.equal(await (await firstAsset).text(), "live:https://launchpad.test/try/community/audio.mjs");

  onlineSw.listeners.get("fetch")({ request: assetReq, respondWith: (p) => { secondAsset = p; }, waitUntil: (p) => bgTasks.push(p) });
  await Promise.all(bgTasks);
  assert.equal(await (await secondAsset).text(), "live:https://launchpad.test/try/community/audio.mjs");
  assert.ok(onlineSw.fetchCalls.length >= 2);
});

test("store/sw.js install precaches core Store shell, community static imports, default genre cabinet icon, publish.mjs, and collections.mjs into v10 shell", async () => {
  const { listeners, stores, fetchCalls } = loadServiceWorker({ online: true });
  let wait;
  listeners.get("install")({ waitUntil: (p) => { wait = p; } });
  await wait;

  const expected = [
    "https://launchpad.test/try/store/store.css",
    "https://launchpad.test/try/store/store.mjs",
    "https://launchpad.test/try/store/account.mjs",
    "https://launchpad.test/try/store/publish.css",
    "https://launchpad.test/try/store/showcase.mjs",
    "https://launchpad.test/try/community/activity.mjs",
    "https://launchpad.test/try/community/id-links.mjs",
    "https://launchpad.test/try/community/id-open.css",
    "https://launchpad.test/try/community/id-open.mjs",
    "https://launchpad.test/try/community/people.mjs",
    "https://launchpad.test/try/community/presence.mjs",
    "https://launchpad.test/try/community/recents.mjs",
    "https://launchpad.test/try/community/refresh.mjs",
    "https://launchpad.test/try/store/cabinet-icons/genres/default.svg",
    "https://launchpad.test/try/store/publish.mjs",
    "https://launchpad.test/try/store/collections.mjs",
  ];
  for (const url of expected) {
    assert.ok(fetchCalls.includes(url), `Expected install to fetch ${url}`);
    // Response.type in Node mock is "default" rather than "basic", so verify install attempted fetch into v10 shell cache.
  }

  // Every direct on-disk /try/community/*.mjs static import from store/store.mjs,
  // community/id-open.mjs, and store/index.html must be precached.
  const communityRefs = new Set();
  for (const rel of ["../store/store.mjs", "../community/id-open.mjs", "../store/index.html"]) {
    const src = readFileSync(new URL(rel, import.meta.url), "utf8");
    for (const m of src.matchAll(/(?:from\s+|import\s+|src=)[\s"']*((?:\.\.\/|\.\/|\/try\/)(?:community\/)?[^"'\s?#]+\.mjs)/g)) {
      const spec = m[1];
      const resolved = new URL(spec.startsWith("/try/") ? "https://launchpad.test" + spec : new URL(spec, "https://launchpad.test/try/" + rel.slice(3)).href);
      if (resolved.pathname.startsWith("/try/community/")) {
        communityRefs.add(resolved.href);
      }
    }
  }
  assert.ok(communityRefs.size >= 6, `Expected >=6 community refs, got ${communityRefs.size}`);
  for (const url of communityRefs) {
    assert.ok(fetchCalls.includes(url), `Expected referenced community import to be precached: ${url}`);
  }
  assert.equal(stores.has("id-launchpad-shell-v11"), true);
});

test("store/sw.js activate deletes only older owned caches", async () => {
  const { listeners, stores } = loadServiceWorker();
  stores.set("id-launchpad-shell-v1", new Map());
  stores.set("id-launchpad-shell-v2", new Map());
  stores.set("id-launchpad-shell-v3", new Map());
  stores.set("id-launchpad-shell-v4", new Map());
  stores.set("id-launchpad-shell-v5", new Map());
  stores.set("id-launchpad-shell-v6", new Map());
  stores.set("id-launchpad-shell-v7", new Map());
  stores.set("id-launchpad-shell-v8", new Map());
  stores.set("id-launchpad-shell-v9", new Map());
  stores.set("id-launchpad-shell-v10", new Map());
  stores.set("id-launchpad-shell-v11", new Map());
  stores.set("id-launchpad-assets-v1", new Map());
  stores.set("id-launchpad-assets-v2", new Map());
  stores.set("id-launchpad-assets-v3", new Map());
  stores.set("id-launchpad-assets-v4", new Map());
  stores.set("id-launchpad-assets-v5", new Map());
  stores.set("id-super-shell-15", new Map());
  stores.set("id-player-midway-v1", new Map());
  stores.set("other-app-cache-v1", new Map());

  let wait;
  listeners.get("activate")({ waitUntil: (p) => { wait = p; } });
  await wait;

  assert.equal(stores.has("id-launchpad-shell-v1"), false);
  assert.equal(stores.has("id-launchpad-shell-v2"), false);
  assert.equal(stores.has("id-launchpad-shell-v3"), false);
  assert.equal(stores.has("id-launchpad-shell-v4"), false);
  assert.equal(stores.has("id-launchpad-shell-v5"), false);
  assert.equal(stores.has("id-launchpad-shell-v6"), false);
  assert.equal(stores.has("id-launchpad-shell-v7"), false);
  assert.equal(stores.has("id-launchpad-shell-v8"), false);
  assert.equal(stores.has("id-launchpad-shell-v9"), false);
  assert.equal(stores.has("id-launchpad-shell-v10"), false);
  assert.equal(stores.has("id-launchpad-shell-v11"), true);
  assert.equal(stores.has("id-launchpad-assets-v1"), false);
  assert.equal(stores.has("id-launchpad-assets-v2"), false);
  assert.equal(stores.has("id-launchpad-assets-v3"), false);
  assert.equal(stores.has("id-launchpad-assets-v4"), false);
  assert.equal(stores.has("id-launchpad-assets-v5"), true);
  assert.equal(stores.has("id-super-shell-15"), true);
  assert.equal(stores.has("id-player-midway-v1"), true);
  assert.equal(stores.has("other-app-cache-v1"), true);
});

test("oracle (#27706, #27740): store/sw.js offline navigation ignores decoy entries in Super, Midway, and asset caches", async () => {
  const { listeners, stores } = loadServiceWorker({ online: false });
  const decoys = [
    ["id-super-shell-15", "https://launchpad.test/try/store/decoy", "super-decoy"],
    ["id-player-midway-v1", "https://launchpad.test/try/store/", "midway-decoy"],
    ["id-launchpad-assets-v5", "https://launchpad.test/try/", "asset-decoy"],
    ["id-super-shell-15", "https://launchpad.test/try/graph/", "super-graph-decoy"],
  ];
  for (const [cacheName, url, body] of decoys) {
    if (!stores.has(cacheName)) stores.set(cacheName, new Map());
    stores.get(cacheName).set(url, new Response(body, { status: 200 }));
  }

  for (const path of ["/try/store/decoy", "/try/graph/missing"]) {
    let resp;
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "navigate", headers: new Headers() },
      respondWith: (p) => { resp = p; },
      waitUntil: () => {},
    });
    assert.equal((await resp).type, "error", `Expected Response.error() rather than decoy for ${path}`);
  }

  // Real shell cache fallback still works when present.
  stores.get("id-launchpad-shell-v11").set("https://launchpad.test/try/store/", new Response("real-shell", { status: 200 }));
  let okResp;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/store/decoy", mode: "navigate", headers: new Headers() },
    respondWith: (p) => { okResp = p; },
    waitUntil: () => {},
  });
  assert.equal(await (await okResp).text(), "real-shell");

  // Offline static UI asset falls back to precached SHELL_CACHE entry when ASSET_CACHE is empty.
  stores.get("id-launchpad-shell-v11").set("https://launchpad.test/try/store/store.mjs", new Response("precached-store-mjs", { status: 200 }));
  let assetResp;
  listeners.get("fetch")({
    request: { method: "GET", url: "https://launchpad.test/try/store/store.mjs", mode: "cors", headers: new Headers() },
    respondWith: (p) => { assetResp = p; },
    waitUntil: () => {},
  });
  assert.equal(await (await assetResp).text(), "precached-store-mjs");
});

test("regression: store/sw.js deletes stale v4 on activate and preserves newer v5 runtime UI modules over v11 shell offline", async () => {
  const storeUrl = "https://launchpad.test/try/store/store.mjs";
  const peopleUrl = "https://launchpad.test/try/community/people.mjs";

  // (a) Upgrade from stale ASSET_CACHE v4 to fresh SHELL_CACHE v11: activate deletes v4, so v11 wins offline.
  {
    const { listeners, stores } = loadServiceWorker({ online: false });
    stores.set(
      "id-launchpad-assets-v4",
      new Map([
        [storeUrl, new Response("stale-asset-v4-store-mjs", { status: 200 })],
        [peopleUrl, new Response("stale-asset-v4-people-mjs", { status: 200 })],
      ]),
    );
    stores.get("id-launchpad-shell-v11").set(storeUrl, new Response("fresh-shell-v11-store-mjs", { status: 200 }));
    stores.get("id-launchpad-shell-v11").set(peopleUrl, new Response("fresh-shell-v11-people-mjs", { status: 200 }));

    let activateWait;
    listeners.get("activate")({ waitUntil: (p) => { activateWait = p; } });
    await activateWait;

    assert.equal(stores.has("id-launchpad-assets-v4"), false, "Expected activate to delete stale id-launchpad-assets-v4");
    for (const [url, expected] of [
      [storeUrl, "fresh-shell-v11-store-mjs"],
      [peopleUrl, "fresh-shell-v11-people-mjs"],
    ]) {
      let resp;
      listeners.get("fetch")({
        request: { method: "GET", url, mode: "cors", headers: new Headers() },
        respondWith: (p) => { resp = p; },
        waitUntil: () => {},
      });
      assert.equal(await (await resp).text(), expected, `Expected fresh SHELL_CACHE v11 after v4 deletion for ${url}`);
    }
  }

  // (b) Newer runtime update cached in ASSET_CACHE v5 beats older install-time SHELL_CACHE v11 offline (no silent downgrade).
  {
    const { listeners, stores } = loadServiceWorker({ online: false });
    stores.set(
      "id-launchpad-assets-v5",
      new Map([
        [storeUrl, new Response("newer-runtime-v5-store-mjs", { status: 200 })],
        [peopleUrl, new Response("newer-runtime-v5-people-mjs", { status: 200 })],
      ]),
    );
    stores.get("id-launchpad-shell-v11").set(storeUrl, new Response("older-shell-v11-store-mjs", { status: 200 }));
    stores.get("id-launchpad-shell-v11").set(peopleUrl, new Response("older-shell-v11-people-mjs", { status: 200 }));

    for (const [url, expected] of [
      [storeUrl, "newer-runtime-v5-store-mjs"],
      [peopleUrl, "newer-runtime-v5-people-mjs"],
    ]) {
      let resp;
      listeners.get("fetch")({
        request: { method: "GET", url, mode: "cors", headers: new Headers() },
        respondWith: (p) => { resp = p; },
        waitUntil: () => {},
      });
      assert.equal(await (await resp).text(), expected, `Expected ASSET_CACHE v5 runtime copy to win offline for ${url}`);
    }
  }
});

test("DM outbox oracle: drop permanent failures only, preserve same-nonce peers and queued retries", async () => {
  const storageMap = new Map();
  const prevLS = globalThis.localStorage;
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevNav = globalThis.navigator;
  const prevWS = globalThis.WebSocket;

  const makeEl = (tag) => {
    const el = {
      addEventListener() {},
      tagName: tag.toUpperCase(),
      textContent: "",
      className: "",
      children: [],
      isConnected: true,
      attributes: new Map(),
      append(...nodes) { this.children.push(...nodes); },
      replaceChildren(...nodes) { this.children = [...nodes]; },
      setAttribute(k, v) { this.attributes.set(k, v); },
    };
    return el;
  };

  let wsInstance = null;
  globalThis.localStorage = {
    getItem: (k) => storageMap.get(k) ?? null,
    setItem: (k, v) => storageMap.set(k, String(v)),
    removeItem: (k) => storageMap.delete(k),
  };
  globalThis.document = {
    hidden: false,
    createElement: makeEl,
    addEventListener: () => {},
  };
  globalThis.window = {
    addEventListener: () => {},
    dispatchEvent: () => {},
  };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { onLine: true } });
  globalThis.WebSocket = class StubStream {
    constructor() { wsInstance = this; }
    close() {}
  };
  const prevLoc = globalThis.location;
  globalThis.location = { protocol: "https:", host: "launchpad.test", search: "" };

  try {
    const { socialPanel } = await import("../community/social.mjs");
    const viewer = "u-" + "1".repeat(64);
    const peerA = "u-" + "2".repeat(64);
    const peerB = "u-" + "3".repeat(64);
    const peerC = "u-" + "4".repeat(64);
    storageMap.set("id.launchpad.outbox.v1", JSON.stringify([
      { kind: "dm", viewer, subject: peerA, ticket: "t1", text: "ok", nonce: "n1" },
      { kind: "dm", viewer, subject: peerB, ticket: "t2", text: "bad", nonce: "n2" },
      { kind: "dm", viewer, subject: peerC, ticket: "t3", text: "retry", nonce: "n3" },
    ]));

    const sent = [];
    let failure = 503;
    const panel = socialPanel({
      viewer,
      subject: viewer,
      expanded: false,
      active: () => true,
      personBadge: () => makeEl("span"),
      openProfile: () => {},
      command: async (payload) => {
        if (payload.action === "send") {
          sent.push(payload.nonce);
          if (payload.nonce === "n2") throw Object.assign(new Error("forbidden"), { status: 403 });
          if (payload.nonce === "n3" && failure) throw Object.assign(new Error("down"), { status: failure });
          if (payload.nonce === "n1") {
            const key = "id.launchpad.outbox.v1";
            const latest = JSON.parse(storageMap.get(key));
            latest.push({...latest[0], subject: peerC, text: "new"});
            storageMap.set(key, JSON.stringify(latest));
          }
        }
        return { viewer, subject: payload.subject, ticket: payload.ticket, edges: [], pairs: [] };
      },
    });

    assert.ok(wsInstance, "private stream opened");
    wsInstance.onmessage({ data: JSON.stringify({ type: "ready", actor: viewer }) });
    await new Promise((r) => setTimeout(r, 25));

    assert.deepEqual(sent, ["n1", "n2", "n3"]);
    const remaining = JSON.parse(storageMap.get("id.launchpad.outbox.v1") || "[]");
    assert.deepEqual(remaining.map((x) => x.nonce), ["n3", "n1"]);
    const key = "id.launchpad.outbox.v1";
    for (failure of [401, 408, 409, 429, 503]) {
      sent.length = 0;
      await panel.refresh();
      assert.deepEqual(sent, ["n3"]);
      assert.deepEqual(JSON.parse(storageMap.get(key)), remaining);
    }
    failure = 0;
    storageMap.set(key, JSON.stringify(remaining.slice(0, 1)));
    await panel.refresh();
    assert.deepEqual(JSON.parse(storageMap.get(key)), []);
    panel.clear();

    const thread = socialPanel({
      viewer, subject: peerA, expanded: true, active: () => true,
      command: async ({action}) => {
        if (action === "send") throw Error("offline");
        return {viewer, subject: peerA, pair:{accepted:true, ticket:"t1"}, ticket:"t1", messages:[]};
      },
    });
    try {
      await thread.refresh();
      const [, , , input, send, feedback] = thread.root.children[1].children[0].children;
      input.value = "unsent";
      const full = JSON.stringify(Array(20).fill(remaining[0]));
      storageMap.set(key, full);
      send.onclick();
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(input.value, "unsent");
      assert.match(feedback.textContent, /Could not queue/);
      assert.equal(storageMap.get(key), full);
      storageMap.set(key, "[]");
      send.onclick();
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(input.value, "");
      assert.equal(JSON.parse(storageMap.get(key))[0].text, "unsent");
    } finally { thread.clear(); }
  } finally {
    globalThis.localStorage = prevLS;
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    Object.defineProperty(globalThis, "navigator", { configurable: true, value: prevNav });
    globalThis.WebSocket = prevWS;
    globalThis.location = prevLoc;
  }
});

test("store/sw.js bypasses save-session, saves, pair, runs, replay-objects, and player profile/progress", () => {
  const { listeners } = loadServiceWorker({ online: true });
  const dynamicPaths = [
    "/try/store/save-session",
    "/try/store/saves?kind=app&name=foo",
    "/try/pair/ws?room=0000",
    "/try/runs/abc.json",
    "/try/replay-objects/v1/abc.json",
    "/try/player/profile",
    "/try/player/progress",
  ];
  for (const path of dynamicPaths) {
    let intercepted = false;
    listeners.get("fetch")({
      request: { method: "GET", url: "https://launchpad.test" + path, mode: "cors", headers: new Headers() },
      respondWith: () => { intercepted = true; },
      waitUntil: () => {},
    });
    assert.equal(intercepted, false, `Expected ${path} to bypass service worker`);
  }
});
