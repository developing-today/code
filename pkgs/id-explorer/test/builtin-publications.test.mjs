import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { sha } from "./release-fixture.mjs";
import { CDC } from "../graph/chunks.mjs";
import { MAX_PACK, descriptor, unpack } from "../graph/pack.mjs";
import { closureArchive } from "../src/public-closure.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

test("a built-in binds the platform, shared attribution, source, demos and verified boot closure", async t => {
  const f = await builtIn(t);
  const before = f.status.workers;
  const proof = await f.index.promote(f.first, f.host, null);
  assert.ok(f.status.workers > before, "promotion must actually replay the demo");
  const reopened = await builtInPublications(f.db).open(f.first, f.host);
  assert.equal(reopened.evidence, proof.evidence);
  for (const item of [f.platform, f.source, f.wasm, f.demo, f.art, f.wire, f.spec])
    assert.deepEqual((await reopened.read(item.id)).bytes, item.bytes);
  const manifest = JSON.parse(new TextDecoder().decode((await reopened.read(f.first.manifest)).bytes));
  assert.deepEqual(manifest.builtIn, f.details);
  assert.equal(manifest.boot, f.pack.id);
  assert.equal(manifest.source, f.source.id);
  assert.equal(new Set(f.transfers).size, f.transfers.length);
  await assert.rejects(reopened.read(f.plan.ledger), /closure-denied/);
  f.status.allowed = false;
  assert.equal(reopened.current(), false);
  await assert.rejects(reopened.read(f.source.id), /builtin-stale/);
});

test("an incomplete upgrade leaves the previous release available, a successful change preserves its pin", async t => {
  const f = await builtIn(t);
  const previous = await f.index.promote(f.first, f.host, null);
  const view = await f.index.open(f.first, f.host);
  const same = f.transfers.length;
  const meta = { ...f.details, shared: [{ ...f.details.shared[0], license: "MIT" }] };
  const newer = await f.issue("3", meta);
  assert.notEqual(newer.manifest, f.first.manifest);
  const workers = f.status.workers;
  const decision = f.rows.get(newer.manifest);
  decision.dependencies = decision.dependencies.filter(id => id !== f.platform.id);
  await assert.rejects(f.index.promote(newer, f.host, previous.binding), /closure-built-in/);
  assert.equal(f.transfers.length, same, "missing direct edges must fail before uploading");
  assert.equal(f.status.workers, workers, "missing direct edges must fail before demo execution");
  assert.equal((await f.index.open(f.first, f.host)).binding, previous.binding);
  assert.equal(view.current(), true);
  const fallback = await builtInPublications(f.db).latest(f.query, f.host);
  t.after(fallback.release.disconnect);
  assert.equal(fallback.release.binding, previous.binding);
  assert.equal(fallback.proof.current(), true);
  assert.ok((await fallback.release.run({ actions: [{ op: "view" }] })).ok);
  decision.dependencies.push(f.platform.id);
  await f.index.promote(newer, f.host, previous.binding);
  assert.equal(view.current(), false);
  assert.equal(fallback.proof.current(), false);
  await assert.rejects(view.read(f.wasm.id), /builtin-stale/);
  assert.equal((await f.index.open(newer, f.host)).manifest, newer.manifest);
  const old = await f.index.open(f.first, f.host, { pinned: true });
  assert.deepEqual((await old.read(f.wasm.id)).bytes, f.wasm.bytes);
  assert.equal(f.transfers.length, same + 1, "only the new manifest needed transfer");
  await assert.rejects(f.index.promote(newer, f.host, previous.binding), /builtin-conflict/);
  await assert.rejects(f.index.promote(f.first, f.host, newer.binding), /builtin-reused/);
  assert.deepEqual(f.reports.map(row => row.requests), [1, 0, 0]);
});

test("built-in promotion requires public authority over every declared object", async t => {
  const f = await builtIn(t);
  const manifest = builtIn => releaseManifest({ ...f.payload, boot: f.pack.id, builtIn });
  const [entry] = f.details.shared;
  for (const shared of [[entry, entry], [{ ...entry, license: "" }], [{ ...entry, author: "bad\nname" }]])
    assert.throws(() => manifest({ ...f.details, shared }));
  await assert.rejects(f.index.promote(f.release, f.host, null), /builtin-release/);
  for (const item of [f.source, f.art, f.platform]) {
    const decision = f.rows.get(item.id);
    decision.visibility = "private";
    await assert.rejects(f.index.promote(f.first, f.host, null), /closure-denied/);
    decision.visibility = "public";
  }
  assert.equal(f.transfers.length, 0);
  f.plan.purpose = "rank";
  await assert.rejects(f.index.promote(f.first, f.host, null), /builtin-release/);
  await assert.rejects(f.index.open(f.first, f.host), /builtin-release/);
});

if (process.env.ID_OWNED_PLAYER) test("owned Checklist promotes a real boot, author demo and platform", async t => {
  const root = process.env.ID_OWNED_PLAYER;
  const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
  const catalog = JSON.parse(await readFile(join(root, "catalog.json"), "utf8"));
  assert.equal(sha(bytes), catalog.find(app => app.id === "checklist").wasmSha256);
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  const f = await builtIn(t, { bytes, source, actions: [
    { op: "input", participant: 1, text: "add sample" },
    { op: "touch", participant: 1, text: "check sample" },
  ] });
  await f.index.promote(f.first, f.host, null);
  const verified = await f.index.open(f.first, f.host);
  assert.deepEqual((await verified.read(f.source.id)).bytes, source);
  assert.deepEqual((await verified.read(f.wasm.id)).bytes, bytes);
  const { summary } = await f.first.checkDemo(f.demo.id);
  assert.ok(summary.restored && summary.replayed && summary.touchCommands === 1);
  t.diagnostic(JSON.stringify({ build: sha(bytes), bytes: bytes.length, boot: f.first.bootBytes,
    retained: f.transfers.length, requests: f.reports[0].requests, replay: summary.replayed }));
});

test("#32442 a build larger than one pack keeps its signed ID, replay and independent readback", async t => {
  // A valid 16 MiB custom section makes the ordinary Wasm descriptor too
  // large for a full graph pack without changing the executable code.
  const base = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  const bytes = new Uint8Array(base.length + 5 + MAX_PACK);
  bytes.set(base);
  bytes.set([0, 0x80, 0x80, 0x80, 8], base.length);
  const f = await builtIn(t, { bytes, maxBytes: 24 << 20 });
  const { file, id } = f.wasm;
  const build = f.rows.get(id);
  build.visibility = "private";
  await assert.rejects(f.index.promote(f.first, f.host, null), /closure-denied/);
  assert.deepEqual(f.transfers, []);
  build.visibility = "public";
  const proof = await f.index.promote(f.first, f.host, null);
  const root = [...f.bucket.data.keys()].find(key => key.endsWith("/" + id.slice(-64)));
  const held = unpack(f.bucket.data.get(root));
  assert.equal(held.blobs.size, 0);
  assert.equal(held.objects.size, 2);
  assert.deepEqual(held.objects.get(id), file);
  const bodies = [...f.bucket.data.keys()].filter(key => key.includes("/body/"));
  assert.ok(bodies.length && bodies.every(key => f.bucket.data.get(key).length <= CDC.max));
  f.host.obtain = () => assert.fail("peer offline");
  f.host.verifier = closureArchive(f.bucket, f.host.store.scope);
  const opened = await builtInPublications(f.db).open(f.first, f.host);
  const item = await opened.read(id);
  assert.equal(descriptor(item.file), id);
  assert.deepEqual(item.bytes, bytes);
  assert.equal(sha(item.bytes), f.first.buildSha256);
  const receipt = await f.host.verifier.read(proof.evidence);
  const record = JSON.parse(new TextDecoder().decode(receipt.bytes));
  assert.equal(record.objects.find(row => row.id === id).sha256, f.first.buildSha256);
  assert.ok((await f.first.checkDemo(f.demo.id)).summary.replayed);
  f.host.policy.maxBytes = MAX_PACK;
  await assert.rejects(opened.read(id), /closure-budget/);
  f.host.policy.maxBytes = 24 << 20;
  f.bucket.data.get(bodies.at(-1))[0] ^= 1;
  await assert.rejects(opened.read(id), /chunk|digest/);
  await assert.rejects(f.index.open(f.first, f.host), /chunk|digest/);
});

if (process.env.ID_LARGE_PLAYER) for (const [id, steps] of [
  ["abyss-ledger", ["shop", "map", "d"]], ["bloodline-ascent", ["n"]],
]) test("#32440 owned " + id + " reopens the retained module from a new R2 verifier", async t => {
  const { worker } = await import("./launchpad-fixture.mjs");
  const mf = await worker(t);
  const bytes = new Uint8Array(await readFile(join(process.env.ID_LARGE_PLAYER, id + "-web.wasm")));
  const source = new Uint8Array(await readFile("../id/apps/" + id + "/web/main.roc"));
  const f = await builtIn(t, { bytes, source, maxBytes: 24 << 20, bucket: await mf.getR2Bucket("GRAPH_BLOBS"),
    actions: steps.map(text => ({ op: "touch", participant: 1, text })) });
  const saved = await f.index.promote(f.first, f.host, null);
  f.host.obtain = () => assert.fail("source offline");
  f.host.verifier = closureArchive(await mf.getR2Bucket("GRAPH_BLOBS"), f.host.store.scope);
  const proof = await builtInPublications(f.db).open(f.first, f.host);
  assert.equal(saved.evidence, proof.evidence);
  const restored = await proof.read(f.wasm.id);
  assert.deepEqual(restored.bytes, bytes);
  assert.deepEqual((await proof.read(f.source.id)).bytes, source);
  const { summary } = await f.first.checkDemo(f.demo.id);
  assert.ok(summary.restored && summary.replayed);
  t.diagnostic(JSON.stringify({ id, build: sha(bytes), bytes: bytes.length, boot: f.first.bootBytes,
    retained: f.transfers.length, replay: summary.replayed }));
});

// Explicitly compiled in-tree game only. No real clock, server or wallet.
if (process.env.ID_RECORDED_CLOCK === "bricks") test("a first-party recorded clock survives private promotion and withdrawal", async t => {
  const { plays, seeds } = await import("../legacy-plays.mjs");
  const { readFile } = await import("node:fs/promises");
  const root = "../id/apps/bricks/web/";
  const bytes = new Uint8Array(await readFile(root + "bricks-web.wasm"));
  const source = new Uint8Array(await readFile(root + "main.roc"));
  const actions = plays.bricks.map(text => {
    if (!text.startsWith("{")) return { op: "input", text, participant: 1 };
    const { cap, interval, now } = JSON.parse(text);
    assert.equal(cap, "time.tick");
    return { op: "tick", interval, now };
  });
  const f = await builtIn(t, { storeName: "bricks", seed: String(seeds.bricks), actions,
    bytes, source, maxBytes: 24 << 20, clock: "recorded", recordedDemoClock: true,
    privileges: () => ({ priv: { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true } }),
  });
  const receipt = await f.index.promote(f.first, f.host, null);
  f.host.obtain = () => assert.fail("source offline");
  const retained = await f.index.open(f.first, f.host);
  assert.equal(retained.evidence, receipt.evidence);
  assert.deepEqual((await retained.read(f.demo.id)).bytes, f.demo.bytes);
  const { summary } = await f.first.checkDemo(f.demo.id);
  assert.equal(summary.steps, 18);
  assert.ok(summary.replayed && summary.restored);
  f.namesHost.grants.clear();
  await assert.rejects(f.first.checkDemo(f.demo.id));
});
