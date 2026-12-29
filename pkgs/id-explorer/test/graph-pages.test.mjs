import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphPageSnapshot, pageArgs, pageReaders, projectGraphPages } from "../player/graph-pages.mjs";
import { createPageSession } from "../player/graph-page-session.mjs";
import { createGraphStreamHost } from "../player/graph-stream.mjs";
import { journalRef } from "../player/isolation/reads.mjs";
import { RunSession, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

const budget = { source: "test", maxObjectBytes: 4 << 20, maxOpen: 1, inFlightBytes: 512 << 10,
  bandwidthBytes: 4 << 20, outputBytes: 4 << 20, effects: 1024 };
const id = n => digest(new TextEncoder().encode(String(n)));
const ids = Array.from({ length: 70 }, (_, i) => id(i));
const policy = "policy-v1";
const yes = () => true;
const query = "search:sprite";
const snap = graphPageSnapshot(query, ids.slice(0, 5), 5);
const args = { ref: snap.ref, query, limit: 2, cursor: null };
const admission = { app: "viewer", publisher: "host", buildSha256: "a".repeat(64),
  expires: Date.now() + 600_000, allowed: [snap.ref] };
const options = { budget, policy, admission, active: yes, visible: yes, resolve: () => snap, maxPageSize: 5 };
const bad = code => err => err.code === code;

function viewer() {
  let items, cursor, index, done;
  const guest = {
    reset() { items = []; cursor = null; index = 0; done = false; },
    update() {},
    sendHostEvent({ value }) {
      items.push(...value.items);
      cursor = value.cursor;
      index++;
      done = cursor === null;
    },
    wants: () => ({ requests: done ? [] : [{ id: "p" + index, cap: "graph.get", args: { ...args, cursor } }] }),
    snapshot: () => JSON.stringify({ items, cursor, index, done }),
    records: () => ({}),
  };
  guest.reset();
  return guest;
}

function launch(overrides) {
  const guest = viewer();
  let now = 100;
  const run = new RunSession({ appId: "viewer", guest, clock: () => now++ });
  run.start();
  const session = createPageSession({ ...options, ...overrides });
  return { guest, run, session, next: () => session.issue(run) };
}

async function play(overrides) {
  const { guest, run, session, next } = launch(overrides);
  for (let i = 0; i < 3; i++) assert.equal(await next(), 1);
  assert.equal(await next(), 0);
  assert.deepEqual(JSON.parse(guest.snapshot()).items, snap.items);
  run.end();
  return { ...session.finish(), bundle: run.exportBundle() };
}

test("oracle: a real RunSession records page IDs in order and replays without transport", async t => {
  const result = await play();
  assert.equal(result.events.length, 3);
  assert.equal(result.metering.pulls, 3);
  assert.deepEqual(result.events.flatMap(e => JSON.parse(new TextDecoder().decode(e.bytes)).items), snap.items);
  t.mock.method(globalThis, "fetch", assert.fail);
  const offline = await play({ replay: result.events, replayRef: result.journalRef });
  assert.equal(offline.journalRef, result.journalRef);
  assert.equal(offline.metering.bandwidthBytes, 0);
  assert.equal(offline.metering.pulls, 0);
  const checked = await verifyRunTranscript(result.bundle,
    { createGuest: viewer, requireEffects: true, yieldAsync: false, yieldStride: 1 });
  assert.equal(checked.ok, true, JSON.stringify(checked));
});

test("oracle: a page replay pin requires a complete private journal, independent of caller storage", async t => {
  const { events, journalRef: replayRef } = await play();
  t.mock.method(globalThis, "fetch", assert.fail);
  for (const replay of [undefined, null, [], events.slice(1), events.toReversed(), [null]])
    assert.throws(() => launch({ replay, replayRef, resolve: assert.fail }), bad("replay"));
  assert.throws(() => launch({ replay: events }), bad("replay"));
  for (const [key, limit] of [["effects", events.length - 1], ["outputBytes", events[0].bytes.length]])
    assert.throws(() => launch({ replay: events, replayRef, budget: { ...budget, [key]: limit } }), bad(key));

  // Stored JSON keys may be sorted independently of the original wire order.
  const replay = structuredClone(events);
  for (const e of replay) e.binding = Object.fromEntries(Object.entries(e.binding).reverse());
  const { next, session, guest } = launch({ replay, replayRef, budget: { ...budget, bandwidthBytes: 0 } });
  replay[0].bytes.fill(0);
  replay[1].binding.position = "999";
  replay.length = 0;
  assert.throws(() => session.finish(), bad("incomplete"));
  for (let i = 0; i < events.length; ++i) assert.equal(await next(), 1);
  assert.deepEqual(JSON.parse(guest.snapshot()).items, snap.items);
  const result = session.finish();
  assert.deepEqual(result.events, events);
  assert.equal(result.journalRef, replayRef);
  assert.equal(result.metering.pulls, 0);
  assert.equal(result.metering.bandwidthBytes, 0);
});

test("oracle: replay still needs the same policy, grant, result order and visibility", async () => {
  const { events: replay, journalRef: replayRef } = await play();
  const mode = { replay, replayRef };
  await assert.rejects(launch({ ...mode, policy: "other" }).next(), bad("replay"));
  await assert.rejects(launch({ ...mode, visible: (_, ref) => ref !== ids[0] }).next(), bad("forbidden"));
  assert.equal(await launch({ ...mode, active: () => false, resolve: assert.fail }).next(), 0);
  assert.equal(await launch({ admission: { ...admission, allowed: [] }, resolve: assert.fail }).next(), 0);
  assert.equal(await launch({ admission: { ...admission, expires: 1 }, resolve: assert.fail }).next(), 0);
  const swapped = graphPageSnapshot(query, snap.items.toReversed(), 5);
  await assert.rejects(launch({ ...mode, resolve: () => swapped }).next(), bad("bad_page"));
  const altered = structuredClone(replay);
  altered[0].bytes = new TextEncoder().encode(JSON.stringify({ items: [ids[1], ids[0]], next: "2" }));
  altered[0].ref = digest(altered[0].bytes);
  assert.throws(() => launch({ replay: altered, replayRef }), bad("replay"));
  await assert.rejects(launch({ replay: altered, replayRef: journalRef(altered) }).next(), bad("bad_page"));
  let live = true;
  const revoked = launch({ active: () => live, resolve: () => { live = false; return snap; } });
  await assert.rejects(revoked.next(), bad("forbidden"));
  assert.deepEqual(JSON.parse(revoked.guest.snapshot()).items, []);
  assert.throws(() => revoked.session.finish(), bad("incomplete"));
});

test("oracle: output, transfer, page and concurrent request ceilings apply before delivery", async () => {
  for (const cap of ["maxOpen", "maxObjectBytes", "effects", "bandwidthBytes", "outputBytes", "inFlightBytes"]) {
    const run = launch({ budget: { ...budget, [cap]: 0 } });
    await assert.rejects(run.next(), bad(cap));
    assert.deepEqual(JSON.parse(run.guest.snapshot()).items, []);
  }
  const host = launch({ maxPageSize: 1, resolve: assert.fail });
  await assert.rejects(host.next(), bad("forbidden"));
  assert.equal(pageArgs(args), true);
  for (const wrong of [{ limit: 0 }, { limit: 251 }, { query: "links:bad" }, { cursor: {} },
    { cursor: { position: "01", context: ids[0] } }, { query: "sql:select" }, { url: "x" }])
    assert.equal(pageArgs({ ...args, ...wrong }), false);
});

test("oracle: generated page walks partition a pinned result, including empty and partial pages", async () => {
  for (let n = 0; n <= ids.length; ++n) {
    const query = ["links:" + id(77), "names:local/", "search:café"][n % 3];
    const expected = ids.slice(0, n), held = graphPageSnapshot(query, expected.slice(), ids.length);
    const stream = createGraphStreamHost({ ...pageReaders({ ...options, resolve: () => held,
      maxPageSize: 10 }), budget, policy });
    const items = [], limit = 1 + n % 10;
    let cursor = null;
    do {
      const reply = await stream.page("read", { query, limit, snapshot: held.ref, cursor });
      assert.ok(reply.value.items.length <= limit);
      items.push(...reply.value.items);
      cursor = reply.value.cursor;
      if (cursor) assert.equal(cursor.position, String(items.length));
    } while (cursor);
    assert.deepEqual(items, expected);
    assert.equal(stream.finish().length, Math.max(1, Math.ceil(n / limit)));
  }
});

test("oracle: links, names and search exclude invisible rows before counts and cursor positions", async () => {
  const object = { kind: "file", format: "text", hash: ids[2], label: "Sprite", size: 1, sources: [] };
  const first = descriptor(object), link = { kind: "link", relation: "art", from: first, to: ids[0], note: "" };
  const edge = descriptor(link);
  const rows = [{ id: first, object, name: "local/sprite" }, { id: edge, object: link },
    { id: ids[8], get object() { assert.fail("private metadata accessed"); } }];
  const project = (q, extra) => projectGraphPages(q, { rows, maxRows: 3, authorize: yes,
    visible: ref => ref !== ids[8], ...extra });
  assert.deepEqual((await project(query)).items, [first]);
  assert.deepEqual((await project("names:local/")).items, [first]);
  assert.deepEqual((await project("links:" + first)).items, [edge]);
  assert.deepEqual((await project("links:" + first, { visible: ref => ref === first || ref === edge })).items, []);
  await assert.rejects(project(query, { authorize: () => false, rows: null }), bad("forbidden"));
  await assert.rejects(project(query, { maxRows: 2 }), bad("budget"));
  await assert.rejects(project(query, { rows: [{ id: ids[1], object }] }), bad("bad_content"));
  assert.throws(() => graphPageSnapshot(query, [first, first], 2), bad("bad_page"));
});
