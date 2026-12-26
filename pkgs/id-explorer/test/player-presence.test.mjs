import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isEmbeddedInStore,
  shouldReportPlayerPresence,
  startPlayerPresence,
} from "../community/presence.mjs";

const personalId = "u-" + "a".repeat(64);

function makeEnv({
  href = "https://id.test/try/player/?app=chess",
  hosted = true,
  ua = "Mozilla/5.0",
  parentMode = "top", // "top" | "store" | "super" | "cross-origin" | "store-sandboxed"
  referrer = "",
  frameId = "",
  parentHasPlayer = false,
} = {}) {
  const url = new URL(href);
  const win = {
    location: { href: url.href, origin: url.origin, protocol: url.protocol, pathname: url.pathname },
    navigator: { userAgent: ua },
    document: {
      referrer,
      body: {
        hasAttribute: (name) => name === "data-launchpad" && hosted,
      },
    },
    frameElement: frameId ? { id: frameId } : null,
  };
  if (parentMode === "top") {
    win.parent = win;
  } else if (parentMode === "store") {
    win.parent = {
      location: { origin: url.origin, pathname: "/try/store/" },
      document: { querySelector: (sel) => (parentHasPlayer && sel === "#player" ? {} : null) },
    };
  } else if (parentMode === "super") {
    win.parent = {
      location: { origin: url.origin, pathname: "/try/super/" },
      document: { querySelector: () => null },
    };
  } else if (parentMode === "cross-origin" || parentMode === "store-sandboxed") {
    win.parent = {
      get location() {
        throw Object.assign(new Error("Blocked a frame with origin"), { name: "SecurityError" });
      },
      get document() {
        throw Object.assign(new Error("Blocked a frame with origin"), { name: "SecurityError" });
      },
    };
  }
  return { window: win, document: win.document, navigator: win.navigator };
}

test("oracle: isEmbeddedInStore and shouldReportPlayerPresence separate store iframes from direct, Super, Android, and cross-origin launches", () => {
  // Oracle: only launches inside /try/store/ (or offline/override/unhosted) skip player presence.
  const direct = makeEnv({ parentMode: "top" });
  assert.equal(isEmbeddedInStore(direct), false);
  assert.equal(shouldReportPlayerPresence(direct, { appId: "chess" }), true);

  const android = makeEnv({ parentMode: "top", hosted: false, ua: "Mozilla/5.0 IDLaunchpadAndroid/1.2" });
  assert.equal(isEmbeddedInStore(android), false);
  assert.equal(shouldReportPlayerPresence(android, { appId: "chess" }), true);

  const superCabinet = makeEnv({
    parentMode: "super",
    href: "https://id.test/try/player/?app=chess&cabinet=1&return=super",
    referrer: "https://id.test/try/super/",
  });
  assert.equal(isEmbeddedInStore(superCabinet), false);
  assert.equal(shouldReportPlayerPresence(superCabinet, { appId: "chess" }), true);

  const crossOrigin = makeEnv({
    parentMode: "cross-origin",
    referrer: "https://external.example/embed",
  });
  assert.equal(isEmbeddedInStore(crossOrigin), false);
  assert.equal(shouldReportPlayerPresence(crossOrigin, { appId: "chess" }), true);

  // Store modal iframe (covers both games and utility apps without .immersive).
  const storeIframe = makeEnv({
    parentMode: "store",
    referrer: "https://id.test/try/store/?id=chess",
    frameId: "session",
    parentHasPlayer: true,
  });
  assert.equal(isEmbeddedInStore(storeIframe), true);
  assert.equal(shouldReportPlayerPresence(storeIframe, { appId: "chess" }), false);

  // Sandboxed store iframe where parent.location throws SecurityError, caught via referrer.
  const sandboxedStore = makeEnv({
    parentMode: "store-sandboxed",
    referrer: "https://id.test/try/store/?id=bill-split",
  });
  assert.equal(isEmbeddedInStore(sandboxedStore), true);
  assert.equal(shouldReportPlayerPresence(sandboxedStore, { appId: "bill-split" }), false);

  // Offline edition, file: protocol, override, or missing appId are skipped.
  assert.equal(shouldReportPlayerPresence(direct, { appId: "chess", edition: { catalog: [] } }), false);
  assert.equal(shouldReportPlayerPresence(direct, { appId: "chess", hasOverride: true }), false);
  assert.equal(shouldReportPlayerPresence(direct, { appId: "" }), false);
  assert.equal(shouldReportPlayerPresence(makeEnv({ href: "file:///tmp/player.html" }), { appId: "chess" }), false);
  assert.equal(shouldReportPlayerPresence(makeEnv({ hosted: false }), { appId: "chess" }), false);
});

test("oracle: startPlayerPresence runs lease pings and leave for signed-in standalone/Super launches", async () => {
  // Oracle: signed-in standalone launch queries /try/player/profile, sends rev 1 ping,
  // sends periodic rev 2 renewal on timer tick, and sends rev 3 leave with keepalive on stop().
  const requests = [];
  let timerCb = null;
  let clearedId = null;
  const fetchImpl = async (url, init) => {
    requests.push({ url, init, body: init?.body ? JSON.parse(init.body) : null });
    if (url === "/try/player/profile") {
      return { ok: true, json: async () => ({ id: personalId }) };
    }
    return { ok: true, json: async () => ({ id: "chess", applied: true }) };
  };

  const handle = startPlayerPresence({
    appId: "chess",
    env: makeEnv({ parentMode: "super" }),
    fetchImpl,
    setIntervalImpl: (cb, ms) => {
      assert.equal(ms, 30_000);
      timerCb = cb;
      return 42;
    },
    clearIntervalImpl: (id) => {
      clearedId = id;
    },
    now: () => 5000,
    uuid: () => "session-abc12345",
  });

  assert.equal(handle.active, true);
  const state = await handle.ready;
  assert.deepEqual(state, { mode: "presence", owner: personalId });
  assert.equal(requests.length, 2);
  assert.equal(requests[0].url, "/try/player/profile");
  assert.equal(requests[1].url, "/try/store/api");
  assert.deepEqual(requests[1].body, {
    op: "ping",
    id: "chess",
    shard: 1,
    owner: personalId,
    lease: { session: "session-abc12345", started: 5000, revision: 1 },
  });

  // Simulate one 30s heartbeat tick.
  assert.ok(typeof timerCb === "function");
  timerCb();
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(requests.length, 3);
  assert.equal(requests[2].body.op, "ping");
  assert.equal(requests[2].body.lease.revision, 2);

  // Stop (pagehide) clears timer and sends keepalive leave.
  handle.stop();
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(clearedId, 42);
  assert.equal(requests.length, 4);
  assert.equal(requests[3].body.op, "leave");
  assert.equal(requests[3].body.lease.revision, 3);
  assert.equal(requests[3].init.keepalive, true);
});

test("oracle: startPlayerPresence sends one guest open without pings for signed-out launches and skips /try/store/ embeds", async () => {
  // Oracle: signed-out player sends exactly one {op:'open', id} POST (no timer/leave);
  // /try/store/ iframe sends zero network requests.
  const requests = [];
  let intervalCalled = false;
  const fetchImpl = async (url, init) => {
    requests.push({ url, init, body: init?.body ? JSON.parse(init.body) : null });
    if (url === "/try/player/profile") {
      return { ok: true, json: async () => ({ id: null }) };
    }
    return { ok: true, json: async () => ({ id: "chess", opened: true }) };
  };

  const guestHandle = startPlayerPresence({
    appId: "chess",
    env: makeEnv({ parentMode: "top" }),
    fetchImpl,
    setIntervalImpl: () => {
      intervalCalled = true;
      return 1;
    },
    clearIntervalImpl: () => {},
  });
  const guestState = await guestHandle.ready;
  assert.deepEqual(guestState, { mode: "guest-open" });
  assert.equal(intervalCalled, false);
  assert.equal(requests.length, 2);
  assert.deepEqual(requests[1].body, { op: "open", id: "chess" });
  assert.equal(requests[1].init.keepalive, true);
  guestHandle.stop();
  assert.equal(requests.length, 2, "guest stop must not send leave");

  // Store iframe sends zero requests.
  const storeRequests = [];
  const storeHandle = startPlayerPresence({
    appId: "chess",
    env: makeEnv({ parentMode: "store" }),
    fetchImpl: async (...args) => {
      storeRequests.push(args);
      return { ok: true, json: async () => ({}) };
    },
  });
  assert.equal(storeHandle.active, false);
  assert.deepEqual(await storeHandle.ready, { mode: "skipped" });
  assert.equal(storeRequests.length, 0);
});
