import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { stagedPlayer } from "../scripts/staged-builtins.mjs";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { sha } from "./release-fixture.mjs";

const revision = "1".repeat(40);
function approved(f, release, previous = null, id = "arcade", version = release.version) {
  const expected = { revision, previous, id, version, wasmSha256: sha(f.wasm.bytes), scope: f.host.store.scope,
    namespace: f.query.namespace, name: f.query.name, binding: release.binding,
    manifest: release.manifest, artifact: f.wasm.id, app: f.app, publisher: release.publisher,
    source: f.source.id, platform: f.platform.id };
  return candidate => Object.isFrozen(candidate) &&
    Object.entries(expected).every(([key, value]) => candidate[key] === value);
}
function pick(f, release = f.first, previous = null) {
  return { revision, previous, bytes: f.wasm.bytes,
    entry: { id: "arcade", service: false, version: release.version, wasmSha256: sha(f.wasm.bytes) } };
}

test("the stage cannot authorize itself, substitute a catalog slot or change bytes", async t => {
  const f = await builtIn(t);
  const input = pick(f);
  const stage = changes => f.index.promoteStaged(f.first, f.host, { ...input, ...changes });
  await assert.rejects(stage({}), /builtin-candidate/);
  f.host.approveStage = approved(f, f.first);
  for (const changes of [{ version: "3" }, { service: true }, { id: "../arcade" }])
    await assert.rejects(stage({ entry: { ...input.entry, ...changes } }), /builtin-candidate/);
  await assert.rejects(stage({ revision: "2".repeat(40) }), /builtin-gate/);
  await assert.rejects(stage({ entry: { ...input.entry, id: "different" } }), /builtin-gate/);
  const other = new Uint8Array(input.bytes);
  other[0] ^= 1;
  await assert.rejects(stage({ bytes: other }), /builtin-artifact/);
  await assert.rejects(stage({ entry: { ...input.entry, wasmSha256: sha(other) } }), /builtin-artifact/);
  assert.equal(f.transfers.length, 0);
  assert.throws(() => stagedPlayer(".", [input.entry, input.entry]), /builtin-catalog/);
  assert.throws(() => stagedPlayer(".", [{ ...input.entry, id: "../outside" }]), /builtin-catalog/);
  const selected = stagedPlayer(".", [input.entry]);
  await assert.rejects(selected("missing", f.first, f.index, f.host, input), /builtin-release/);
});

test("a retry reopens the proof and an interrupted upgrade leaves its predecessor usable", async t => {
  const f = await builtIn(t);
  const host = { ...f.host, approveStage: approved(f, f.first) };
  const first = await f.index.promoteStaged(f.first, host, pick(f));
  const reopened = builtInPublications(f.db);
  const count = f.transfers.length, workers = f.status.workers;
  assert.deepEqual(await reopened.promoteStaged(f.first, host, pick(f)), first);
  assert.equal(f.transfers.length, count);
  assert.equal(f.status.workers, workers);
  host.approveStage = () => false;
  await assert.rejects(reopened.promoteStaged(f.first, host, pick(f)), /builtin-gate/);
  const shared = f.details.shared.map(item => ({ ...item, license: "MIT" }));
  const next = await f.issue("3", { ...f.details, shared });
  const review = approved(f, next, first.binding);
  let current = true;
  host.approveStage = selection => current && review(selection);
  host.obtain = (...args) => {
    const item = f.host.obtain(...args);
    current = false;
    return item;
  };
  const input = pick(f, next, first.binding);
  await assert.rejects(reopened.promoteStaged(next, host, input), /closure-stale|builtin-stale/);
  assert.equal(current, false);
  assert.equal((await reopened.open(f.first, f.host)).evidence, first.evidence);
  host.obtain = f.host.obtain;
  current = true;
  const promoted = await reopened.promoteStaged(next, host, input);
  assert.equal(promoted.binding, next.binding);
  host.approveStage = approved(f, f.first);
  await assert.rejects(reopened.promoteStaged(f.first, host, pick(f)), /builtin-conflict/);
  assert.equal((await reopened.open(f.first, f.host, { pinned: true })).evidence, first.evidence);
  f.stop();
  host.approveStage = review;
  await assert.rejects(reopened.promoteStaged(next, host, input), /closure-stale/);
});

test("a withdrawal during independent readback prevents the append", async t => {
  const f = await builtIn(t);
  const approvedStage = approved(f, f.first);
  let valid = true;
  const host = { ...f.host, approveStage: candidate => valid && approvedStage(candidate),
    verifier: { scope: f.host.verifier.scope, async read(id) {
      const item = await f.host.verifier.read(id);
      if (id === f.platform.id) valid = false;
      return item;
    } } };
  await assert.rejects(f.index.promoteStaged(f.first, host, pick(f)), /closure-stale|builtin-stale/);
  assert.equal(valid, false);
  await assert.rejects(f.index.latest(f.query, f.host), /builtin-unknown/);
  host.approveStage = approvedStage;
  host.verifier = f.host.verifier;
  const receipt = await f.index.promoteStaged(f.first, host, pick(f));
  assert.equal(receipt.binding, f.first.binding);
  assert.equal(new Set(f.transfers).size, f.transfers.length);
});

if (process.env.ID_OWNED_PLAYER) test("the actual staged Checklist matches its verified graph closure", async t => {
  const directory = process.env.ID_OWNED_PLAYER;
  const catalog = JSON.parse(await readFile(join(directory, "catalog.json"), "utf8"));
  const row = catalog.find(x => x.id === "checklist");
  const bytes = new Uint8Array(await readFile(join(directory, "apps/checklist-web.wasm")));
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  const f = await builtIn(t, { bytes, source, checklist: true, actions: [
    { op: "input", participant: 1, text: "add sample" },
    { op: "touch", participant: 1, text: "check sample" },
  ] });
  const release = await f.issue(row.version);
  const host = { ...f.host, approveStage: approved(f, release, null, row.id, row.version) };
  const promote = stagedPlayer(directory, catalog);
  const selection = { revision, previous: null };
  const receipt = await promote(row.id, release, f.index, host, selection);
  const reopened = builtInPublications(f.db);
  assert.deepEqual(await promote(row.id, release, reopened, host, selection), receipt);
  const { release: live, proof } = await reopened.latest(f.query, f.host);
  t.after(live.disconnect);
  assert.equal(live.buildSha256, row.wasmSha256);
  assert.equal(live.version, row.version);
  assert.equal(live.binding, receipt.binding);
  assert.deepEqual((await proof.read(live.source)).bytes, source);
  assert.deepEqual((await proof.read(live.artifact)).bytes, bytes);
  assert.deepEqual((await proof.read(live.builtIn.platform)).bytes, f.platform.bytes);
  assert.ok((await live.checkDemo(live.demos[0])).summary.replayed);
  t.diagnostic(JSON.stringify({ build: live.buildSha256, size: bytes.length,
    version: live.version, retained: f.transfers.length, demo: "replayed" }));
});
