// Tier 2 — Boundary & Corner Cases: Milestones M1 & M2 (F1–F10).
// Covers error boundaries, malformed inputs, isolation guards, idempotency,
// post-close DOM immutability, zero-dim coordinates, and shortcut blocking.

import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";

import { graphResponse } from "../../src/graph.mjs";
import { warehouse, drawWarehouseItem, INTERSECTION_DROP_DY } from "../../super/tube.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { openAdminMenu } from "../../super/admin.mjs";
import { tapTarget } from "../../super/controls.mjs";
import { portraitSVG, portraitBackSVG, portraitFor } from "../../community/portraits.mjs";
import { putRelease, publishForm } from "../../store/publish.mjs";
import { keepDrawing } from "../../../id/apps/sprite-studio/studio/shelf.mjs";

import {
  makeD1Adapter,
  makeR2Mock,
  makeSuperWorldCtx,
  makeMockVisitor,
  makeFullCanvasCtx,
  makeFakeDom,
  makeFakeIndexedDb,
  patchGlobal,
  registerCleanup,
} from "./helpers/doubles.mjs";
import { withBrowserHarness } from "./helpers/browser-server.mjs";

const ACTOR_A = { id: "u-" + "a".repeat(64), name: "Alice" };
const ACTOR_B = { id: "u-" + "b".repeat(64), name: "Bob" };

function graphReq(qs, { method = "POST", headers = {}, body = null } = {}) {
  const h = new Headers({ origin: "https://id.test", ...headers });
  if (body !== null && !h.has("content-length")) {
    const len = typeof body === "string" ? Buffer.byteLength(body) : body.byteLength;
    h.set("content-length", String(len));
  }
  return new Request(`https://id.test/try/graph/api${qs}`, { method, headers: h, body });
}

function makeGraphEnv(shardsCfg) {
  const db0 = makeD1Adapter(new DatabaseSync(":memory:"));
  const db1 = makeD1Adapter(new DatabaseSync(":memory:"));
  return {
    GRAPH: db0,
    GRAPH_SHARD_1: db1,
    GRAPH_BLOBS: makeR2Mock(),
    GRAPH_SHARDS: JSON.stringify(shardsCfg),
  };
}

function makeAdminNode(tag, text = "") {
  return {
    tagName: tag.toUpperCase(),
    textContent: text,
    className: "",
    value: "",
    type: "",
    selected: false,
    placeholder: "",
    maxLength: 0,
    children: [],
    attrs: {},
    onclick: null,
    append(...items) { this.children.push(...items); },
    replaceChildren(...items) { this.children = [...items]; },
    setAttribute(k, v) { this.attrs[k] = v; },
  };
}

// 1. Graph upload epoch mismatch (409) & frozen shard (503)
test("T2-M1-1: graph.mjs rejects epoch mismatch (409) and frozen shard writes (503)", async () => {
  const env = makeGraphEnv({
    shards: [
      { id: "GRAPH", binding: "GRAPH", epoch: 3, state: "active" },
      { id: "GRAPH_SHARD_1", binding: "GRAPH_SHARD_1", epoch: 5, state: "frozen" },
    ],
    rooms: { connections: "GRAPH", "frozen-room": "GRAPH_SHARD_1" },
  });

  const body = JSON.stringify({ room: "connections", totalSize: 1024, chunkBytes: 1024 });
  const epochRes = await graphResponse(
    graphReq("?upload=init&room=connections", {
      headers: { "content-type": "application/json", "x-graph-epoch": "999" },
      body,
    }),
    env, ACTOR_A, () => true,
  );
  assert.equal(epochRes.status, 409, "wrong x-graph-epoch must return 409");

  const frozenBody = JSON.stringify({ room: "frozen-room", totalSize: 1024, chunkBytes: 1024 });
  const frozenRes = await graphResponse(
    graphReq("?upload=init&room=frozen-room", {
      headers: { "content-type": "application/json" },
      body: frozenBody,
    }),
    env, ACTOR_A, () => true,
  );
  assert.equal(frozenRes.status, 503, "write to frozen shard must return 503");
});

// 2. Graph cross-actor isolation (403) & query/body room mismatch (400)
test("T2-M1-2: graph.mjs enforces cross-actor upload isolation (403) and query/body room mismatch (400)", async () => {
  const env = makeGraphEnv({
    shards: [{ id: "GRAPH", binding: "GRAPH", epoch: 1, state: "active" }],
    rooms: { connections: "GRAPH" },
  });

  // Query room != body room -> 400
  const mismatchBody = JSON.stringify({ room: "alpha", totalSize: 1024, chunkBytes: 1024 });
  const mismatchRes = await graphResponse(
    graphReq("?upload=init&room=beta", { headers: { "content-type": "application/json" }, body: mismatchBody }),
    env, ACTOR_A, () => true,
  );
  assert.equal(mismatchRes.status, 400);

  // Actor A initializes upload; Actor B attempts status/part/abort -> 403
  const initBody = JSON.stringify({ room: "connections", totalSize: 1024, chunkBytes: 1024 });
  const initRes = await graphResponse(
    graphReq("?upload=init&room=connections", { headers: { "content-type": "application/json" }, body: initBody }),
    env, ACTOR_A, () => true,
  );
  assert.equal(initRes.status, 200);
  const { uploadId } = await initRes.json();

  const bPart = await graphResponse(
    graphReq(`?upload=part&id=${uploadId}&part=0&room=connections`, { body: new Uint8Array(1024) }),
    env, ACTOR_B, () => true,
  );
  assert.equal(bPart.status, 403);

  const bAbort = await graphResponse(
    graphReq(`?upload=abort&id=${uploadId}&room=connections`),
    env, ACTOR_B, () => true,
  );
  assert.equal(bAbort.status, 403);
});

// 3. tube.mjs abort() idempotency when idle, drawWarehouseItem station undefined/{}, opposed-input & offline cancel
test("T2-M1-3: tube.mjs abort() idle idempotency, drawWarehouseItem with missing/empty station, and offline cancel", t => {
  patchGlobal(t, "document", { createElement: () => ({}) });

  const player = { x: 0, y: 0 };
  const events = [];
  const messages = [];
  let online = true;
  let onClose;
  const [X, Y, star, copy, go] = Array.from({ length: 5 }, () => ({}));
  const form = { elements: [X, Y, star, copy, go] };
  const slots = {
    div: {},
    canvas: { getContext: () => new Proxy({}, { get: () => () => {} }) },
    form,
    aside: { children: [{}, {}] },
    "[type=search]": { value: "" },
    nav: { rows: [], append(b) { this.rows.push(b); }, replaceChildren() { this.rows = []; } },
  };
  const floor = warehouse({
    player,
    catalog: [{ id: "g0", title: "G0" }],
    people: () => [],
    online: () => online,
    local: (_k, f) => f,
    save: () => {},
    panel: () => ({ querySelector: s => slots[s.slice(9)] }),
    onClose: fn => { onClose = fn; },
    close: () => onClose?.(),
    say: m => messages.push(m),
    sound: () => {},
    transit: v => events.push(v),
    launch: () => {},
  });
  registerCleanup(t, () => onClose?.());

  // Idle abort() repeated calls are safe no-ops
  floor.abort();
  floor.abort();
  assert.equal(floor.riding(), false);
  assert.equal(events.length, 0);

  // drawWarehouseItem with station: undefined and station: {}
  for (const stationVal of [undefined, {}]) {
    const rec = makeFullCanvasCtx();
    drawWarehouseItem(rec.c, { kind: "drop", x: 176, y: INTERSECTION_DROP_DY, station: stationVal }, { time: 0 });
    const arc = rec.arcs.find(a => a.r === 62);
    assert.ok(arc && arc.wy - arc.r === -310, `drawWarehouseItem must align at -310 for station=${JSON.stringify(stationVal)}`);
  }

  // Offline disconnect mid-ride cancels ride and reports Maintenance
  const tube = floor.objects(0, 0).find(o => o.kind === "tube");
  floor.act(tube); floor.act(tube); floor.act(tube);
  X.value = 1; Y.value = 0;
  form.onsubmit({ preventDefault() {} });
  assert.equal(floor.riding(), true);
  floor.step(1 / 60, {});
  online = false;
  floor.step(1 / 60, {});
  assert.equal(floor.riding(), false, "offline disconnect must cancel active ride");
  assert.ok(messages.includes("Maintenance"), "offline disconnect must inform Maintenance");
});

// 4. portraits.mjs malformed trait coalescing, unknown frame/crest, zero XSS
test("T2-M1-4: portraits.mjs safely coalesces null/primitive/malformed traits and emits zero undefined or XSS vectors", () => {
  const malformedInputs = [
    null,
    undefined,
    42,
    "not-an-object",
    false,
    { base: "<script>alert(1)</script>", hat: "javascript:void(0)", frame: "UnknownFrame", crest: "UnknownCrest" },
  ];
  const xssPatterns = [/<script/i, /\bonload=/i, /\bhref=/i, /url\(/i, /undefined/, /NaN/];

  for (const bad of malformedInputs) {
    const front = portraitSVG("edge-id", bad);
    const back = portraitBackSVG("edge-id", bad);
    assert.ok(front.startsWith("<svg") && front.endsWith("</svg>"));
    assert.ok(back.startsWith("<svg") && back.endsWith("</svg>"));
    for (const re of xssPatterns) {
      assert.doesNotMatch(front, re, `front SVG leaked pattern ${re} for input ${JSON.stringify(bad)}`);
      assert.doesNotMatch(back, re, `back SVG leaked pattern ${re} for input ${JSON.stringify(bad)}`);
    }
  }
  assert.ok(portraitFor("det-1").base === portraitFor("det-1").base);
});

// 5. admin.mjs post-close DOM immutability & per-key read error isolation
test("T2-M1-5: admin.mjs enforces post-close DOM immutability via all-node recording Proxy and isolates per-key api.read errors", async t => {
  let closed = false;
  let nodeSeq = 0;
  const postCloseMutations = [];
  const MUTATING_METHODS = new Set(["append", "replaceChildren", "setAttribute", "remove"]);

  const wrapRecordingNode = (raw, label) => new Proxy(raw, {
    set(target, prop, val) {
      if (closed) {
        postCloseMutations.push(`${label}.${String(prop)} = ${JSON.stringify(val)}`);
      }
      target[prop] = val;
      return true;
    },
    get(target, prop) {
      const value = Reflect.get(target, prop, target);
      if (typeof value === "function" && MUTATING_METHODS.has(prop)) {
        return (...args) => {
          if (closed) {
            postCloseMutations.push(`${label}.${String(prop)}()`);
          }
          return value.apply(target, args);
        };
      }
      return value;
    },
  });

  patchGlobal(t, "document", {
    createElement: tag => wrapRecordingNode(makeAdminNode(tag), `${tag}#${++nodeSeq}`),
  });

  let onCloseFn = null;
  const gateState = { arcade: false, den: false };
  let throwOnArcadeRead = false;
  let arcadeReadThrew = false;
  let holdRequests = false;
  const pendingResolvers = [];

  const rawPanel = makeAdminNode("div");
  const guardedPanel = wrapRecordingNode(rawPanel, "panel");

  openAdminMenu({
    panel: () => guardedPanel,
    player: { id: ACTOR_A.id, x: 0, y: 0 },
    people: () => [],
    room: () => "Reception",
    read(k, fallback) {
      if (throwOnArcadeRead && k === "arcade") {
        arcadeReadThrew = true;
        throw new Error("Simulated corrupt arcade key read");
      }
      if (Object.hasOwn(gateState, k)) return gateState[k];
      return fallback;
    },
    onClose: fn => { onCloseFn = fn; },
    admin: {
      isAdmin: () => true,
      isOwner: () => true,
      request(cmd) {
        if (holdRequests) {
          return new Promise(resolve => { pendingResolvers.push({ cmd, resolve }); });
        }
        if (cmd.op === "group-list") {
          return Promise.resolve({ ok: true, members: [{ actor: ACTOR_A.id, role: "admin" }] });
        }
        if (cmd.op === "fixture" && Object.hasOwn(gateState, cmd.key)) {
          gateState[cmd.key] = cmd.value;
          return Promise.resolve({ ok: true });
        }
        return Promise.resolve({ ok: true });
      },
    },
  });

  const walkNodes = (n, pred, out = []) => {
    if (n && pred(n)) out.push(n);
    for (const c of n?.children ?? []) walkNodes(c, pred, out);
    return out;
  };
  const flush = async (turns = 4) => {
    for (let i = 0; i < turns; i++) await new Promise(r => setImmediate(r));
  };

  // Phase A: Let initial group-list resolve while panel is OPEN
  await flush();
  const memberSpans = walkNodes(rawPanel, n => n.tagName === "SPAN" && String(n.textContent).includes(ACTOR_A.id));
  assert.ok(memberSpans.length >= 1, "initial group-list must render member list while panel is open");

  // Phase B: Per-key api.read error isolation while panel is OPEN.
  const buttons = walkNodes(rawPanel, n => n.tagName === "BUTTON");
  const arcadeBtn = buttons.find(b => /Arcade shutter:/i.test(b.textContent));
  const denBtn = buttons.find(b => /Den shutter:/i.test(b.textContent));
  assert.ok(arcadeBtn && denBtn, "expected Arcade shutter and Den shutter buttons");
  assert.equal(denBtn.textContent, "Den shutter: open");

  throwOnArcadeRead = true;
  await denBtn.onclick();
  await flush();

  assert.equal(arcadeReadThrew, true, "api.read('arcade') must have been called and thrown during refreshGateButtons()");
  assert.equal(denBtn.textContent, "Den shutter: CLOSED", "corrupt 'arcade' read must not abort sibling gate button updates");
  assert.equal(arcadeBtn.textContent, "Arcade shutter: open", "corrupt 'arcade' button label must stay intact");

  // Phase C: Post-close DOM immutability across ALL nodes (panel, status, memberBox, idInput, gateButtons).
  throwOnArcadeRead = false;
  holdRequests = true;
  const idInput = walkNodes(rawPanel, n => n.tagName === "INPUT" && /Hotel ID/i.test(n.placeholder))[0];
  const addBtn = buttons.find(b => b.textContent === "Add to admins");
  assert.ok(idInput && addBtn, "expected owner Add to admins input and button");
  idInput.value = "u-" + "c".repeat(32);

  const pAdd = addBtn.onclick();
  const pDen = denBtn.onclick();
  await flush(2);
  assert.ok(pendingResolvers.length >= 1, "expected in-flight admin request before close");
  assert.equal(typeof onCloseFn, "function", "openAdminMenu must register an onClose callback");

  // Close panel BEFORE in-flight requests resolve
  closed = true;
  onCloseFn();

  while (pendingResolvers.length) {
    const { cmd, resolve } = pendingResolvers.shift();
    if (cmd.op === "group-add") {
      resolve({ ok: true, members: [{ actor: ACTOR_A.id, role: "admin" }, { actor: cmd.actor, role: "admin" }] });
    } else {
      resolve({ ok: true });
    }
    await flush(2);
  }
  await Promise.allSettled([pAdd, pDen]);
  await flush(4);

  assert.equal(closed, true);
  assert.deepEqual(
    postCloseMutations,
    [],
    `admin.mjs mutated DOM after close: ${postCloseMutations.join("; ")}`,
  );
});

// 6. SuperWorld non-owner privilege rejection & non-admin command denial
test("T2-M1-6: SuperWorld rejects non-admin commands and blocks non-owner members from group-add/group-remove", async () => {
  const { ctx } = makeSuperWorldCtx();
  const world = new SuperWorld(ctx, {});
  const hotelRoot = "u-" + "a".repeat(32);
  const hotelMember = "u-" + "b".repeat(32);
  const hotelGuest = "u-" + "c".repeat(32);
  const rootWs = makeMockVisitor(hotelRoot, { rootAdmin: true });
  const memberWs = makeMockVisitor(hotelMember);
  const guestWs = makeMockVisitor(hotelGuest);
  ctx.acceptWebSocket(rootWs);
  ctx.acceptWebSocket(memberWs);
  ctx.acceptWebSocket(guestWs);

  await world.webSocketMessage(rootWs, JSON.stringify({ type: "hi", key: "a".repeat(36), name: "Root" }));
  await world.webSocketMessage(memberWs, JSON.stringify({ type: "hi", key: "b".repeat(36), name: "Member" }));
  await world.webSocketMessage(guestWs, JSON.stringify({ type: "hi", key: "c".repeat(36), name: "Guest" }));

  // Guest cannot rotate arcade
  await world.webSocketMessage(guestWs, JSON.stringify({ type: "admin", request: 1, op: "rotate-arcade" }));
  const guestReply = guestWs.packets.find(p => p.type === "admin" && p.request === 1);
  assert.ok(guestReply && !guestReply.ok && guestReply.error, "guest must be rejected with error");

  // Root promotes Member as non-owner admin
  await world.webSocketMessage(rootWs, JSON.stringify({ type: "admin", request: 2, op: "group-add", actor: hotelMember, role: "member" }));
  const addReply = rootWs.packets.find(p => p.type === "admin" && p.request === 2);
  assert.equal(addReply?.ok, true);

  // Member cannot add another member (owner required)
  await world.webSocketMessage(memberWs, JSON.stringify({ type: "admin", request: 3, op: "group-add", actor: hotelGuest }));
  const memberReply = memberWs.packets.find(p => p.type === "admin" && p.request === 3);
  assert.ok(memberReply && !memberReply.ok && memberReply.error, "non-owner member must be rejected from group-add");
});

// 7. controls.mjs idle secondary touch ignored, right-click rejected, throwing setPointerCapture resilience
test("T2-M2-1: super/controls.mjs ignores idle secondary touch, rejects non-primary button (right-click), and survives throwing setPointerCapture", () => {
  let captureCalls = 0;
  const commits = [];
  const drags = [];
  const canvas = {
    setPointerCapture() {
      captureCalls++;
      throw new DOMException("Invalid pointer", "InvalidStateError");
    },
  };
  tapTarget(
    canvas,
    () => true,
    pt => commits.push(pt),
    e => ({ x: e.clientX, y: e.clientY }),
    (dx, dy, tier) => drags.push([dx, dy, tier]),
  );

  // Idle secondary finger must NOT call setPointerCapture or commit
  canvas.onpointerdown({ pointerId: 9, isPrimary: false, button: 0, clientX: 50, clientY: 50 });
  canvas.onpointerup({ pointerId: 9, isPrimary: false, button: 0, clientX: 50, clientY: 50 });
  assert.equal(captureCalls, 0);
  assert.equal(commits.length, 0);

  // Right-click (button !== 0) rejected
  canvas.onpointerdown({ pointerId: 10, isPrimary: true, button: 2, clientX: 60, clientY: 60 });
  canvas.onpointerup({ pointerId: 10, isPrimary: true, button: 2, clientX: 60, clientY: 60 });
  assert.equal(commits.length, 0);

  // Primary click with throwing setPointerCapture still commits tap cleanly
  assert.doesNotThrow(() => {
    canvas.onpointerdown({ pointerId: 11, isPrimary: true, button: 0, clientX: 80, clientY: 80 });
    canvas.onpointerup({ pointerId: 11, isPrimary: true, button: 0, clientX: 80, clientY: 80 });
  });
  assert.equal(commits.length, 1);
  assert.deepEqual(commits[0], { x: 80, y: 80 });
});

// 8. shelf.mjs keepDrawing duplicate name still throws user-facing error
test("T2-M2-2: sprite-studio shelf.mjs keepDrawing still surfaces user-facing duplicate name error on ConstraintError", async t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);
  patchGlobal(t, "idSaveSuffix", ".t2-dup-test");

  const fakeIdb = makeFakeIndexedDb({
    initialRows: [{ name: "taken-name", artwork: { name: "taken-name", width: 8, height: 8, frames: [] } }],
  });
  patchGlobal(t, "indexedDB", fakeIdb);

  await assert.rejects(
    () => keepDrawing({ name: "taken-name", width: 8, height: 8, frames: [] }),
    /already taken/i,
  );
});

// 9. publish.mjs empty 500 body & text/plain 503 body
test("T2-M2-3: store/publish.mjs putRelease survives empty 500 body and text/plain 503 body without JSON SyntaxError", async t => {
  patchGlobal(t, "location", { href: "https://id.test/try/store/" });
  patchGlobal(t, "fetch", globalThis.fetch);

  for (const [status, body, ct] of [
    [500, "", "text/plain"],
    [503, "Service Temporarily Unavailable", "text/plain"],
  ]) {
    globalThis.fetch = async () => new Response(body, { status, headers: { "content-type": ct } });
    await assert.rejects(
      () => putRelease({ op: "prepare", file: new Uint8Array([7]) }, async () => ({ upload: "u-" + status })),
      err => {
        assert.ok(!(err instanceof SyntaxError), `F9: status ${status} must not throw SyntaxError: ${err}`);
        assert.ok(err.message.length > 0);
        return true;
      },
    );
  }
});

// 10. publishForm clearing file selection mid-async inspection
test("T2-M2-4: store/publish.mjs publishForm clearing file selection (files: []) mid-async keeps preview empty", async t => {
  const listeners = new Map();
  const makeStub = (tag, extra = {}) => ({
    tagName: tag.toUpperCase(),
    textContent: "",
    value: "",
    files: [],
    children: [],
    parentElement: { hidden: false },
    setAttribute() {},
    append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = [...xs]; },
    add(o) { this.children.push(o); },
    addEventListener(ev, fn) {
      if (!listeners.has(this)) listeners.set(this, new Map());
      const m = listeners.get(this);
      if (!m.has(ev)) m.set(ev, []);
      m.get(ev).push(fn);
    },
    async dispatch(ev) {
      for (const fn of listeners.get(this)?.get(ev) ?? []) await fn({ preventDefault() {}, target: this });
    },
    ...extra,
  });
  const fields = {
    release: makeStub("input", { type: "file" }),
    namespace: makeStub("select"),
    topology: makeStub("select"),
    shards: makeStub("input"),
    kind: makeStub("select"),
  };
  const previewEl = makeStub("small");
  const formStub = makeStub("form", {
    elements: { namedItem: name => fields[name] ?? makeStub("input") },
    querySelector: sel => (sel === ".pub-preview" ? previewEl : makeStub("div")),
    querySelectorAll: () => [],
  });
  patchGlobal(t, "document", { createElement: tag => (tag === "form" ? formStub : makeStub(tag)) });
  patchGlobal(t, "Option", function FakeOption(text = "", value = text) {
    return makeStub("option", { textContent: String(text), value: String(value) });
  });

  publishForm(
    makeStub("div"),
    { actor: { id: "u-alice" }, maxPackageBytes: 1048576, namespaces: [] },
    async () => ({}),
    null,
    async () => ({}),
  );

  let resolveSlow;
  const slowPromise = new Promise(r => { resolveSlow = r; });
  fields.release.files = [{ name: "slow.bin", size: 8, arrayBuffer: () => slowPromise }];
  const pSlow = fields.release.dispatch("change");

  // Clear file selection before slow inspection settles
  fields.release.files = [];
  await fields.release.dispatch("change");
  assert.equal(previewEl.textContent, "");

  resolveSlow(new Uint8Array(8).buffer);
  await pSlow;
  await new Promise(r => setImmediate(r));
  assert.equal(previewEl.textContent, "", "F9: cleared selection must remain empty after stale inspection resolves");
});

// 11. studio.mjs zero-dim 0x0 point() safety (no NaN in #xy)
test("T2-M2-5: sprite-studio studio.mjs in Chromium handles 0x0 bounding rect without NaN in #xy or errors", async t => {
  const { server, browser } = await withBrowserHarness(t);

  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  const xyText = await page.evaluate(() => {
    const canvas = document.getElementById("draw");
    canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0 });
    canvas.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: 10, clientY: 10, pointerId: 1 }));
    canvas.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, isPrimary: true, button: 0, clientX: 10, clientY: 10, pointerId: 1 }));
    return document.getElementById("xy")?.textContent || "";
  });
  await ctx.close();

  assert.deepEqual(errors, [], `F8: 0x0 canvas rect must not throw: ${errors.join("; ")}`);
  assert.ok(!xyText.includes("NaN") && !xyText.includes("Infinity"), `F8: #xy must not display NaN/Infinity on 0x0 rect, got "${xyText}"`);
});

// 12. studio.mjs TEXTAREA & isContentEditable shortcut blocking
test("T2-M2-6: sprite-studio studio.mjs in Chromium blocks Ctrl+Z / Space shortcuts when target is TEXTAREA or contentEditable", async t => {
  const { server, browser } = await withBrowserHarness(t);

  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, serviceWorkers: "block" });
  const page = await ctx.newPage();
  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#undo");

  const res = await page.evaluate(() => {
    let undoClicks = 0;
    let playClicks = 0;
    document.getElementById("undo").addEventListener("click", () => { undoClicks++; });
    document.getElementById("play").addEventListener("click", () => { playClicks++; });

    const ta = document.createElement("textarea");
    const editable = document.createElement("div");
    editable.contentEditable = "true";
    document.body.append(ta, editable);

    const taZ = new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true });
    ta.dispatchEvent(taZ);
    const taSpace = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    ta.dispatchEvent(taSpace);

    const edZ = new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true });
    editable.dispatchEvent(edZ);
    const edSpace = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    editable.dispatchEvent(edSpace);

    return {
      undoClicks,
      playClicks,
      anyPrevented: taZ.defaultPrevented || taSpace.defaultPrevented || edZ.defaultPrevented || edSpace.defaultPrevented,
    };
  });
  await ctx.close();

  assert.equal(res.undoClicks, 0, "F8: Ctrl+Z inside TEXTAREA/contentEditable must NOT trigger #undo");
  assert.equal(res.playClicks, 0, "F8: Space inside TEXTAREA/contentEditable must NOT trigger #play");
  assert.equal(res.anyPrevented, false, "F8: shortcuts inside TEXTAREA/contentEditable must NOT call preventDefault()");
});
