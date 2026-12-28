import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { serveBootPack } from "../graph/boot.mjs";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { releaseManifest } from "../src/named-release.mjs";
import { bootReader, prepareBootRelease } from "../src/release-boot.mjs";
import { scenario } from "./closure-fixture.mjs";
import { encode, file, key, sha } from "./release-fixture.mjs";

async function builtIn(t, owned) {
  const f = await scenario(t, undefined, "first-party", owned);
  const platform = file("examples/roc-web-wasm/platform.roc",
    new Uint8Array(await readFile("../id/examples/roc-web-wasm/platform.roc")), "text");
  const art = file("shared/icon.svg", encode('<svg xmlns="http://www.w3.org/2000/svg"><circle r="8"/></svg>'), "text");
  const details = { platform: platform.id,
    shared: [{ object: art.id, kind: "art", author: "Fixture Artist", license: "CC0-1.0" }] };
  await f.add(f.source, ["source", "dependency"]);
  await f.add(platform, ["platform", "dependency"]);
  await f.add(art, ["art", "dependency"]);
  f.rows.get(f.wasm.id).roles.push("dependency");
  f.rows.get(f.demo.id).roles.push("dependency");
  f.plan.purpose = "publish";
  f.plan.effects = [];
  const pair = await key();
  const signer = { role: "publisher", actor: "release", issued: Date.now(), key: pair.privateKey };
  const trust = { role: signer.role, actor: signer.actor, key: pair.publicKey };
  const authorize = () => "public";
  const read = hash => [...f.graph.values()].find(x => x.file.hash === hash)?.bytes;
  const pack = await prepareBootRelease({ ...f.payload, host: f.namesHost, builtIn: details,
    release: { ...f.status.packet, bytes: f.wasm.bytes }, signer, authorize, read,
    authorRefs: [art.id], resolve: id => f.graph.get(id)?.file });
  const wire = file("bundle", pack.bundle.bytes);
  const spec = file("boot", encode(JSON.stringify(["id.boot/v1", pack.plan])), "record");
  await f.add(spec, ["dependency"], [wire, f.wasm, f.demo, art]);
  await f.add(wire, ["dependency"]);
  f.rows.get(spec.id).bundle = wire.id;
  const server = { ...pack, variant: pack.plan.variant, trust, signer, read, authorize };
  const store = new Map(), reports = [];
  const openBoot = bootReader(() => ({ plan: pack.plan, store, trust, authorize,
    request: ids => serveBootPack(ids, server) }), report => reports.push(report));
  async function issue(version, meta = details) {
    const manifest = releaseManifest({ ...f.payload, boot: pack.id, builtIn: meta });
    await f.add(manifest, ["manifest"], [spec, f.source, platform, art]);
    f.rows.get(manifest.id).bootObject = spec.id;
    const binding = await f.publish(manifest, version);
    const pin = { binding: binding.id, target: manifest.id };
    return f.open({ version, pin }, { openBoot });
  }
  f.host.names.openBoot = openBoot;
  const first = await issue("2");
  return { ...f, first, issue, platform, art, wire, spec, reports, details, pack,
    index: builtInPublications(f.db) };
}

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
