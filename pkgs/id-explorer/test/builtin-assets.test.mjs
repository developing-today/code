import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";
import { createLaunchPolicy } from "../player/isolation/launch.mjs";
import { sharedAssets } from "../src/builtin-assets.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { file, key, owner, sha } from "./release-fixture.mjs";

test("shared art needs the specific public release and a live authorization even on a hit", async t => {
  const f = await builtIn(t);
  await f.index.promote(f.first, f.host, null);
  const proof = await f.index.open(f.first, f.host);
  const hash = f.art.file.hash, store = new Map(), seen = [];
  const assets = sharedAssets({ store, maxFetchBytes: f.art.bytes.length,
    observe(row) { seen.push(row); throw Error("collector down"); } });
  const query = { ...f.first, object: hash };
  assert.throws(() => assets.graph.resolve(query));
  assets.bind(f.first, proof);
  assert.equal(assets.graph.resolve({ ...query, app: "other" }), null);
  assert.equal(assets.graph.resolve({ ...query, object: f.source.id }), null);
  assert.equal(assets.graph.resolve({ ...query, object: f.platform.id }), null);
  assert.deepEqual(assets.graph.resolve(query).file, f.art.file);
  assert.deepEqual(assets.graph.resolve({ ...query, object: f.art.id }).file, f.art.file);
  await assert.rejects(assets.graph.local(hash, 1));
  assert.deepEqual(await assets.graph.local(hash, 1024), f.art.bytes);
  const copy = await assets.graph.local(f.art.id, 1024);
  copy[0] ^= 1;
  assert.deepEqual(store.get(hash), f.art.bytes);
  assert.deepEqual(seen, [{ hit: false, bytes: f.art.bytes.length, reused: 0 },
    { hit: true, bytes: 0, reused: f.art.bytes.length }]);
  store.get(hash)[0] ^= 1;
  await assert.rejects(assets.graph.local(hash, 1024));
  store.set(hash, f.art.bytes);
  f.stop();
  assert.throws(() => assets.graph.resolve(query));
  await assert.rejects(assets.graph.local(hash, 1024));
});

test("withdrawal during a shared read prevents storing or returning the answer", async t => {
  const f = await builtIn(t);
  await f.index.promote(f.first, f.host, null);
  const proof = await f.index.open(f.first, f.host);
  const assets = sharedAssets({ store: { get() { f.stop(); }, set: assert.fail }, maxFetchBytes: 1024 });
  assets.bind(f.first, proof);
  await assert.rejects(assets.graph.local(f.art.file.hash, 1024), /builtin-asset/);
});

if (process.env.ID_OWNED_CORE) test("Core Graph reads Store artwork through a promoted boot and a later authorized fetch", async t => {
  const bytes = new Uint8Array(await readFile(process.env.ID_OWNED_CORE));
  assert.equal(sha(bytes), process.env.ID_OWNED_CORE_SHA256);
  const source = new Uint8Array(await readFile("../id/apps/core-graph/web/main.roc"));
  async function icon(name) {
    const path = "store/cabinet-icons/" + name + ".svg";
    return file(path, new Uint8Array(await readFile(path)), "text");
  }
  const art = await icon("core-graph"), late = await icon("checklist");
  const objects = [art, late];
  const refs = objects.map(x => x.file.hash);
  const f = await builtIn(t, { bytes, source, art, late,
    actions: [{ op: "input", participant: 1, text: "list" }],
    privileges: () => ({ priv: { askedFor: refs.map(ref => ({ op: "graph.get", ref })),
      canAskFor: [], noAdditional: true } }) });
  await f.index.promote(f.first, f.host, null);
  const logs = [], journal = [], grants = new Set(refs);
  const launchPolicy = createLaunchPolicy({ user: owner, keys: await key(),
    prompt: () => ({ selected: refs }), append(receipt) { journal.push(receipt); return true; } });
  f.host.names = { ...f.host.names, launchPolicy, grants };
  f.host.assets = { store: f.store, maxFetchBytes: late.file.size, observe: row => logs.push(row) };
  function inspect(item) {
    return [{ op: "input", participant: 1, text: "inspect " + item.file.hash },
      { op: "effects" }, { op: "view" }, { op: "records" }, { op: "snapshot" }];
  }
  async function open() {
    const { release, proof } = await f.index.latest(f.query, f.host);
    t.after(release.disconnect);
    assert.equal(proof.current(), true);
    return release;
  }
  assert.deepEqual(f.store.get(art.file.hash), art.bytes);
  assert.equal(f.store.has(late.file.hash), false);
  const first = await open();
  const read = async (r, item) => {
    const run = await r.run({ seed: 13n, actions: inspect(item) });
    assert.ok(run.ok, run.reason);
    assert.deepEqual(run.events[0].bytes, item.bytes);
    // Ui.text applies Line.sanitize to a single displayed line. Only
    // display drops the line breaks. The raw event above keeps every byte.
    const svg = new TextDecoder("utf-8", { fatal: true }).decode(item.bytes);
    const expected = "Graph text " + item.file.hash + svg.replaceAll("\n", "");
    const values = [];
    JSON.parse(run.results[0], (_, value) => {
      if (typeof value === "string") values.push(value);
      return value;
    });
    assert.ok(values.includes(expected), "complete SVG must remain data in a text node");
    return run;
  };
  await read(first, art);
  const activated = await read(first, late);
  assert.deepEqual(f.store.get(late.file.hash), late.bytes);
  f.host.assets = { ...f.host.assets, maxFetchBytes: 0 };
  const warm = await open();
  await read(warm, late);
  f.host.assets = { ...f.host.assets, replayRef: activated.journalRef };
  const pinned = await open();
  const replay = await pinned.run({ seed: 13n, actions: inspect(late), replay: activated.events });
  assert.ok(replay.ok, replay.reason);
  assert.deepEqual(replay.results, activated.results);
  assert.equal(replay.metering.bandwidthBytes, 0);
  assert.deepEqual(logs.map(row => [row.hit, row.bytes]), [[true, 0], [false, late.file.size], [true, 0]]);
  assert.deepEqual(f.reports.map(row => row.requests), [1, 0, 0, 0]);
  assert.ok(journal.length);
  grants.clear();
  const denied = await warm.run({ actions: inspect(art) });
  assert.equal(denied.ok, false);
  assert.equal(logs.length, 3);
  t.diagnostic(JSON.stringify({ wasm: bytes.length, boot: first.bootBytes, art: art.file.size,
    late: late.file.size, warm: 0, replay: replay.metering.bandwidthBytes }));
});
