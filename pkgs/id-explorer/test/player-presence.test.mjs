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
  originOverride,
  hosted = true,
  ua = "Mozilla/5.0",
  parentMode = "top", // "top" | "store" | "super" | "cross-origin" | "store-sandboxed"
  referrer = "",
  frameId = "",
  parentHasPlayer = false,
} = {}) {
  const url = new URL(href);
  const win = {
    location: {
      href: url.href,
      origin: originOverride ?? url.origin,
      protocol: url.protocol,
      pathname: url.pathname,
    },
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

test("oracle: an opaque origin cannot turn another site's Store path into a Store launch", () => {
  for (const originOverride of ["null", "https://id.test"]) {
    const env = makeEnv({ parentMode: "store-sandboxed", originOverride,
      referrer: "https://other.test/try/store/?id=chess" });
    assert.equal(isEmbeddedInStore(env), false);
    assert.equal(shouldReportPlayerPresence(env, { appId: "chess" }), true);
  }
  // Browsers may expose parent.location but block its individual properties.
  const sandbox = makeEnv({ parentMode: "store", originOverride: "null",
    referrer: "https://id.test/try/store/" });
  Object.defineProperty(sandbox.window.parent.location, "origin", {
    get() { throw new DOMException("Blocked", "SecurityError"); },
  });
  assert.equal(isEmbeddedInStore(sandbox), true);

  const opaque = makeEnv({ parentMode: "store-sandboxed", originOverride: "null",
    href: "file:///try/player/", referrer: "file:///try/store/" });
  assert.equal(isEmbeddedInStore(opaque), false);

  for (const parentOrigin of ["null", "https://other.test"]) {
    const env = makeEnv({ parentMode: "store", frameId: "session", parentHasPlayer: true });
    env.window.parent.location.origin = parentOrigin;
    assert.equal(isEmbeddedInStore(env), false);
  }
});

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

  // Sandboxed store iframe with opaque "null" origin (no allow-same-origin) + /try/store/ referrer.
  const opaqueSandboxedStore = makeEnv({
    parentMode: "store-sandboxed",
    originOverride: "null",
    referrer: "https://id.test/try/store/?id=chess",
  });
  assert.equal(isEmbeddedInStore(opaqueSandboxedStore), true);
  assert.equal(shouldReportPlayerPresence(opaqueSandboxedStore, { appId: "chess" }), false);

  // Opaque "null" origin with a non-store referrer (/try/super/) is NOT treated as store embed.
  const opaqueSandboxedSuper = makeEnv({
    parentMode: "store-sandboxed",
    originOverride: "null",
    referrer: "https://id.test/try/super/",
  });
  assert.equal(isEmbeddedInStore(opaqueSandboxedSuper), false);
  assert.equal(shouldReportPlayerPresence(opaqueSandboxedSuper, { appId: "chess" }), true);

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

test("oracle: startPlayerPresence sends guest open + bounded guest_play interval without signed-in pings/leaves and skips /try/store/ embeds", async () => {
  // Oracle: signed-out player sends {op:'open', id}, schedules bounded guest_play
  // tracking (never signed-in ping/leave); /try/store/ iframe sends zero network requests.
  const requests = [];
  let intervalCalled = false;
  let intervalTick = null;
  let now = 1_700_000_000_000;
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
    now: () => now,
    setIntervalImpl: (fn) => {
      intervalCalled = true;
      intervalTick = fn;
      return 1;
    },
    clearIntervalImpl: () => {},
  });
  const guestState = await guestHandle.ready;
  assert.deepEqual(guestState, { mode: "guest-open" });
  assert.equal(intervalCalled, true);
  assert.equal(requests.length, 2);
  assert.deepEqual(requests[1].body, { op: "open", id: "chess" });
  assert.equal(requests[1].init.keepalive, true);
  // Advancing time and firing the guest interval emits bounded guest_play (never signed-in ping).
  now += 30_000;
  intervalTick();
  assert.equal(requests.length, 3);
  assert.deepEqual(requests[2].body, { op: "guest_play", id: "chess", guestPlayMs: 30_000 });
  guestHandle.stop();
  assert.equal(requests.length, 3, "guest stop with <1s elapsed must not send leave or extra play");
  assert.ok(requests.every((r) => r.body?.op !== "ping" && r.body?.op !== "leave"));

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

test("oracle: startPlayerPresence clears heartbeat timer and suppresses leave on terminal 4xx or {applied:false}, while retrying transient 500/429", async () => {
  // Oracle:
  // 1. Terminal 4xx (403/404/409) or 200 {applied:false} on opening ping never schedules an
  //    interval and sends 0 leave requests on stop().
  // 2. Terminal 4xx or 200 {applied:false} on renewal clears the interval immediately, ignores
  //    any stale timer callbacks, and sends 0 leave requests on stop().
  // 3. Transient 500 or 429 on renewal does NOT kill the interval; subsequent ticks continue.
  const flush = () => new Promise((r) => setTimeout(r, 0));

  for (const openingRejection of [
    { ok: false, status: 403, json: async () => ({ error: "forbidden" }) },
    { ok: false, status: 404, json: async () => ({ error: "missing" }) },
    { ok: false, status: 409, json: async () => ({ error: "conflict" }) },
    { ok: true, status: 200, json: async () => ({ id: "chess", applied: false }) },
  ]) {
    const requests = [];
    let intervalScheduled = false;
    const handle = startPlayerPresence({
      appId: "chess",
      env: makeEnv({ parentMode: "top" }),
      fetchImpl: async (url, init) => {
        requests.push({ url, body: init?.body ? JSON.parse(init.body) : null });
        if (url === "/try/player/profile") return { ok: true, status: 200, json: async () => ({ id: personalId }) };
        return openingRejection;
      },
      setIntervalImpl: () => {
        intervalScheduled = true;
        return 11;
      },
      clearIntervalImpl: () => {},
      now: () => 1000,
      uuid: () => "sess-open-rej",
    });
    await handle.ready;
    assert.equal(intervalScheduled, false, `opening status=${openingRejection.status} must not schedule interval`);
    assert.equal(requests.length, 2);
    handle.stop();
    await flush();
    assert.equal(requests.length, 2, `stop() after opening status=${openingRejection.status} must send 0 leave requests`);
  }

  for (const renewalRejection of [
    { ok: false, status: 403, json: async () => ({ error: "signed out" }) },
    { ok: false, status: 404, json: async () => ({ error: "hidden" }) },
    { ok: false, status: 409, json: async () => ({ error: "account switch" }) },
    { ok: true, status: 200, json: async () => ({ id: "chess", applied: false }) },
  ]) {
    const requests = [];
    let timerCb = null;
    let clearedId = null;
    let pingCount = 0;
    const handle = startPlayerPresence({
      appId: "chess",
      env: makeEnv({ parentMode: "super" }),
      fetchImpl: async (url, init) => {
        requests.push({ url, body: init?.body ? JSON.parse(init.body) : null });
        if (url === "/try/player/profile") return { ok: true, status: 200, json: async () => ({ id: personalId }) };
        pingCount += 1;
        if (pingCount === 1) return { ok: true, status: 200, json: async () => ({ id: "chess", applied: true }) };
        return renewalRejection;
      },
      setIntervalImpl: (cb) => {
        timerCb = cb;
        return 77;
      },
      clearIntervalImpl: (id) => {
        clearedId = id;
      },
      now: () => 2000,
      uuid: () => "sess-renew-rej",
    });
    await handle.ready;
    assert.equal(clearedId, null);
    assert.equal(typeof timerCb, "function");

    // Renewal hits terminal rejection -> clears timer immediately.
    timerCb();
    await flush();
    assert.equal(clearedId, 77, `renewal status=${renewalRejection.status} must clear interval`);
    assert.equal(requests.length, 3);

    // Extra stale callback tick sends 0 pings; stop() sends 0 leaves.
    timerCb();
    await flush();
    handle.stop();
    await flush();
    assert.equal(requests.length, 3, `no pings/leaves allowed after renewal status=${renewalRejection.status}`);
  }

  // Transient 500 and 429 on renewals must NOT kill the interval; recovery tick and stop() leave still work.
  {
    const requests = [];
    let timerCb = null;
    let clearedId = null;
    const responses = [
      { ok: true, status: 200, json: async () => ({ id: "chess", applied: true }) },
      { ok: false, status: 500, json: async () => ({ error: "server hiccup" }) },
      { ok: false, status: 429, json: async () => ({ error: "rate limited" }) },
      { ok: true, status: 200, json: async () => ({ id: "chess", applied: true }) },
      { ok: true, status: 200, json: async () => ({ id: "chess", applied: true }) },
    ];
    let idx = 0;
    const handle = startPlayerPresence({
      appId: "chess",
      env: makeEnv({ parentMode: "top" }),
      fetchImpl: async (url, init) => {
        requests.push({ url, body: init?.body ? JSON.parse(init.body) : null });
        if (url === "/try/player/profile") return { ok: true, status: 200, json: async () => ({ id: personalId }) };
        return responses[idx++];
      },
      setIntervalImpl: (cb) => {
        timerCb = cb;
        return 99;
      },
      clearIntervalImpl: (id) => {
        clearedId = id;
      },
      now: () => 3000,
      uuid: () => "sess-transient",
    });
    await handle.ready;
    assert.equal(requests.length, 2);

    timerCb(); // 500
    await flush();
    assert.equal(clearedId, null, "500 must not clear heartbeat interval");
    assert.equal(requests.length, 3);

    timerCb(); // 429
    await flush();
    assert.equal(clearedId, null, "429 must not clear heartbeat interval");
    assert.equal(requests.length, 4);

    timerCb(); // 200 recovery
    await flush();
    assert.equal(clearedId, null);
    assert.equal(requests.length, 5);
    assert.equal(requests[4].body.op, "ping");
    assert.equal(requests[4].body.lease.revision, 4);

    handle.stop();
    await flush();
    assert.equal(clearedId, 99);
    assert.equal(requests.length, 6);
    assert.equal(requests[5].body.op, "leave");
    assert.equal(requests[5].body.lease.revision, 5);
  }
});

test("oracle: startPlayerPresence aborts on profile HTTP/JSON errors without guest-open fallback and rejects u-000...000 guest sentinel", async () => {
  // Oracle:
  // 1. Non-OK profile HTTP status (e.g. 500) returns {mode:'error'} with 0 POSTs to /try/store/api.
  // 2. Invalid JSON or non-object profile payload returns {mode:'error'} with 0 POSTs.
  // 3. Guest sentinel 'u-000...000' is NOT accepted as a signed-in personal ID (falls back to guest-open).
  for (const badProfile of [
    { label: "HTTP 500", res: { ok: false, status: 500, json: async () => ({ error: "boom" }) } },
    {
      label: "invalid JSON",
      res: {
        ok: true,
        status: 200,
        json: async () => {
          throw new SyntaxError("Unexpected token <");
        },
      },
    },
    { label: "null JSON", res: { ok: true, status: 200, json: async () => null } },
    { label: "array JSON", res: { ok: true, status: 200, json: async () => [] } },
  ]) {
    const requests = [];
    let intervalCalled = false;
    const handle = startPlayerPresence({
      appId: "chess",
      env: makeEnv({ parentMode: "top" }),
      fetchImpl: async (url, init) => {
        requests.push({ url, body: init?.body ? JSON.parse(init.body) : null });
        if (url === "/try/player/profile") return badProfile.res;
        return { ok: true, status: 200, json: async () => ({}) };
      },
      setIntervalImpl: () => {
        intervalCalled = true;
        return 1;
      },
      clearIntervalImpl: () => {},
    });
    const state = await handle.ready;
    assert.deepEqual(state, { mode: "error" }, `${badProfile.label} must return error`);
    assert.equal(requests.length, 1, `${badProfile.label} must send 0 POSTs to /try/store/api`);
    assert.equal(intervalCalled, false);
  }

  // Guest sentinel "u-" + "0".repeat(64) must be treated as guest, not signed-in presence.
  const sentinelRequests = [];
  let sentinelInterval = false;
  const sentinelHandle = startPlayerPresence({
    appId: "chess",
    env: makeEnv({ parentMode: "top" }),
    fetchImpl: async (url, init) => {
      sentinelRequests.push({ url, body: init?.body ? JSON.parse(init.body) : null });
      if (url === "/try/player/profile") {
        return { ok: true, status: 200, json: async () => ({ id: "u-" + "0".repeat(64) }) };
      }
      return { ok: true, status: 200, json: async () => ({ id: "chess", opened: true }) };
    },
    setIntervalImpl: () => {
      sentinelInterval = true;
      return 1;
    },
    clearIntervalImpl: () => {},
  });
  const sentinelState = await sentinelHandle.ready;
  assert.deepEqual(sentinelState, { mode: "guest-open" });
  assert.equal(sentinelInterval, true);
  assert.equal(sentinelRequests.length, 2);
  assert.deepEqual(sentinelRequests[1].body, { op: "open", id: "chess" });
  sentinelHandle.stop();
  assert.ok(sentinelRequests.every((r) => r.body?.op !== "ping" && r.body?.op !== "leave"));
});
