import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import test from "node:test";
import { stageClosure } from "../src/public-closure.mjs";
import { publishReviewedCatalog, verifyReviewedCatalog } from "../scripts/publish-reviewed-catalog.mjs";
import { readStagedCatalog, stageCatalog, stagedPlayer } from "../scripts/staged-builtins.mjs";
import { builtInPublications } from "../src/builtin-publications.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { browserSources } from "../scripts/browser-sources.mjs";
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

// The platform has a separate edge to the compiled wasm32 host.
async function reviewedTree(f, id, root) {
  const inventory = await browserSources(root);
  const { source, platform, files, inputs } = await inventory(id, f.app);
  assert.equal(source, f.source.id);
  assert.equal(platform, f.platform.id);
  for (const { id, bytes, file, dependencies } of files) {
    if (id === source || id === platform) f.rows.get(id).dependencies = [...dependencies];
    else await f.add({ id, bytes, file }, ["dependency"], dependencies.map(id => ({ id })));
  }
  return inputs;
}

if (process.env.ID_OWNED_PLAYER) test("the actual staged Checklist matches its verified graph closure", async t => {
  const directory = process.env.ID_OWNED_PLAYER;
  const catalog = JSON.parse(await readFile(join(directory, "catalog.json"), "utf8"));
  const row = catalog.find(x => x.id === "checklist");
  const bytes = new Uint8Array(await readFile(join(directory, "apps/checklist-web.wasm")));
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  const f = await builtIn(t, { bytes, source, checklist: true,
    maxBytes: process.env.ID_BUILTIN_SOURCES === "1" ? 2 << 20 : 1 << 20, actions: [
    { op: "input", participant: 1, text: "add sample" },
    { op: "touch", participant: 1, text: "check sample" },
  ] });
  const release = await f.issue(row.version);
  const approvedSlot = review(f, row.id, release, row.version);
  if (process.env.ID_BUILTIN_SOURCES === "1") approvedSlot.inputs = await reviewedTree(f, "checklist", "../id");
  const host = { ...f.host, approveStage: approved(f, release, null, row.id, row.version) };
  const promote = stagedPlayer(directory, catalog);
  const selection = { revision, previous: null };
  const catalogSha256 = sha(await readFile(join(directory, "catalog.json")));
  const publish = () => publishReviewedCatalog(directory, { revision, catalogSha256,
    authorized: scope => scope.revision === revision && scope.catalogSha256 === catalogSha256,
    reviews: [approvedSlot] });
  const initial = await publish();
  t.after(initial.disconnect);
  assert.ok(initial.current());
  const receipt = await promote(row.id, release, f.index, host, selection);
  const reopened = builtInPublications(f.db);
  const full = await stageCatalog(directory, { revision, catalogSha256,
    authorized: scope => scope.revision === revision && scope.catalogSha256 === catalogSha256,
    resolve: entry => {
      assert.equal(entry.id, row.id);
      return { release, index: reopened, host, previous: null };
    } });
  assert.equal(full.entries.length, 1);
  assert.equal(full.entries[0].evidence, receipt.evidence);
  assert.ok(full.current());
  const handoff = await publish();
  assert.ok(handoff.current());
  assert.deepEqual(handoff.entries, full.entries);
  handoff.disconnect();
  assert.equal(handoff.current(), false);
  assert.deepEqual(await promote(row.id, release, reopened, host, selection), receipt);
  const { release: live, proof } = await reopened.latest(f.query, f.host);
  t.after(live.disconnect);
  assert.equal(live.buildSha256, row.wasmSha256);
  assert.equal(live.version, row.version);
  assert.equal(live.binding, receipt.binding);
  for (const { id } of approvedSlot.inputs) {
    assert.deepEqual((await proof.read(id)).bytes, f.graph.get(id).bytes);
  }
  assert.equal(new Set(f.transfers).size, f.transfers.length);
  assert.deepEqual((await proof.read(live.source)).bytes, source);
  assert.deepEqual((await proof.read(live.artifact)).bytes, bytes);
  assert.deepEqual((await proof.read(live.builtIn.platform)).bytes, f.platform.bytes);
  assert.ok((await live.checkDemo(live.demos[0])).summary.replayed);
  t.diagnostic(JSON.stringify({ build: live.buildSha256, size: bytes.length,
    version: live.version, inputs: approvedSlot.inputs.length, retained: f.transfers.length, demo: "replayed" }));
});

async function catalogFixture(t) {
  const directory = await mkdtemp(join(tmpdir(), "id-catalog-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  await mkdir(join(directory, "apps"));
  const rows = [{ id: "relay", service: true }];
  const bindings = new Map();
  const first = await builtIn(t), second = await builtIn(t);
  const path = id => join(directory, "apps", id + "-web.wasm");
  for (const [id, f] of [["first", first], ["second", second]]) {
    const entry = { ...pick(f).entry, id };
    await writeFile(path(id), f.wasm.bytes);
    rows.push(entry);
    const host = { ...f.host, approveStage: approved(f, f.first, null, id) };
    bindings.set(id, { release: f.first, previous: null, index: f.index, host });
  }
  const write = async entries => {
    const bytes = JSON.stringify(entries);
    await writeFile(join(directory, "catalog.json"), bytes);
    const catalogSha256 = sha(bytes);
    return { revision, catalogSha256, resolve: entry => bindings.get(entry.id),
      authorized: scope => Object.isFrozen(scope) && scope.revision === revision &&
        scope.catalogSha256 === catalogSha256 };
  };
  const options = await write(rows);
  const stage = changes => stageCatalog(directory, { ...options, ...changes });
  return { first, second, bindings, rows, write, stage, path, directory, options };
}

test("the catalog confirms every release, reopens retries and invalidates stale receipts", async t => {
  const { first, second, stage } = await catalogFixture(t);
  const receipt = await stage();
  assert.ok(receipt.current() && Object.isFrozen(receipt) && Object.isFrozen(receipt.entries));
  assert.equal(receipt.services, 1);
  assert.deepEqual(receipt.entries.map(item => [item.id, item.binding]),
    [["first", first.first.binding], ["second", second.first.binding]]);
  const counts = [first.transfers.length, second.transfers.length];
  assert.ok(counts.every(n => n > 0));
  const retry = await stage();
  assert.deepEqual(retry.entries, receipt.entries);
  assert.deepEqual([first.transfers.length, second.transfers.length], counts);
  first.stop();
  assert.equal(receipt.current(), false);
  assert.equal(retry.current(), false);
});

test("a bad final slot, ambiguous catalog or missing approval stops before any promotion", async t => {
  const { first, second, bindings, rows, write, stage, path } = await catalogFixture(t);
  await assert.rejects(stage({ catalogSha256: "9".repeat(64), authorized: () => true }), /builtin-catalog/);
  await assert.rejects(stage({ authorized: () => Promise.resolve(true) }), /builtin-catalog/);
  await assert.rejects(stage({ signal: AbortSignal.abort() }), /abort/i);
  for (const entries of [[...rows, rows[2]], [rows[0]], [...rows, { ...rows[1], id: "../third" }],
    [rows[1], { ...rows[2], service: true }], [...rows, { id: "other", service: false }]])
    await assert.rejects(stage(await write(entries)), /builtin-catalog/);
  await write(rows);
  await assert.rejects(stage({ resolve: () => { throw Error("unprovisioned"); } }), /unprovisioned/);
  const target = bindings.get("second");
  const check = target.host.approveStage;
  target.host.approveStage = () => false;
  await assert.rejects(stage(), /builtin-gate/);
  target.host.approveStage = check;
  const bad = new Uint8Array(second.wasm.bytes);
  bad[0] ^= 1;
  await writeFile(path("second"), bad);
  await assert.rejects(stage(), /builtin-artifact/);
  assert.equal(first.transfers.length + second.transfers.length, 0);
});

test("interrupted catalogs resume committed slots and reject changes during final readback", async t => {
  const { first, second, bindings, rows, write, stage } = await catalogFixture(t);
  const target = bindings.get("second"), index = target.index;
  target.index = { ...index, promoteStaged() { throw Error("interrupt"); } };
  await assert.rejects(stage(), /interrupt/);
  const count = first.transfers.length;
  assert.ok(count > 0);
  assert.equal(second.transfers.length, 0);
  target.index = { ...index, async open(...args) {
    const proof = await index.open(...args);
    await write(rows.slice(1));
    return proof;
  } };
  await assert.rejects(stage(), /builtin-catalog/);
  await write(rows);
  let valid = true;
  target.index = { ...index, async open(...args) {
    const proof = await index.open(...args);
    valid = false;
    return proof;
  } };
  await assert.rejects(stage({ authorized: () => valid }), /builtin-catalog/);
  target.index = index;
  assert.ok((await stage()).current());
  assert.equal(first.transfers.length, count);
});

test("the final scan checks the short tail of a large module and honors cancellation", async t => {
  const { directory, path, rows, write } = await catalogFixture(t);
  const bytes = new Uint8Array((128 << 10) + 3).fill(7);
  const options = await write([rows[0], { ...rows[1], wasmSha256: sha(bytes) }]);
  await writeFile(path("first"), bytes);
  const controller = new AbortController();
  const stage = await readStagedCatalog(directory, { ...options, signal: controller.signal });
  const sizes = [{ compiledBytes: bytes.length }];
  await stage.finish(sizes);
  bytes[bytes.length - 1] ^= 1;
  await writeFile(path("first"), bytes);
  await assert.rejects(stage.finish(sizes), /builtin-artifact/);
  await assert.rejects(stage.finish([{ compiledBytes: bytes.length + 1 }]), /builtin-artifact/);
  controller.abort();
  await assert.rejects(stage.finish(sizes), { name: "AbortError" });
});

test("changing an earlier module during the last proof read blocks the receipt without losing commits", async t => {
  const { first, second, bindings, stage, path } = await catalogFixture(t);
  const target = bindings.get("second"), index = target.index;
  const bad = new Uint8Array(first.wasm.bytes);
  bad[0] ^= 1;
  target.index = { ...index, async open(...args) {
    const proof = await index.open(...args);
    await writeFile(path("first"), bad);
    return proof;
  } };
  await assert.rejects(stage(), /builtin-artifact/);
  const counts = [first.transfers.length, second.transfers.length];
  assert.ok(counts.every(n => n > 0));
  target.index = index;
  await writeFile(path("first"), first.wasm.bytes);
  const retry = await stage();
  assert.ok(retry.current());
  assert.deepEqual([first.transfers.length, second.transfers.length], counts);
});

function review(f, id, release = f.first, version = release.version) {
  return { storage: f.db, host: f.host, current: (selection, inputs) => Object.isFrozen(selection) &&
    Object.isFrozen(inputs) && inputs.every(item => Object.isFrozen(item) && Object.isFrozen(item.dependencies)),
    inputs: [f.source, f.platform].map(({ id }) => ({ id, dependencies: [] })),
    selection: { revision, previous: null, id, version, wasmSha256: sha(f.wasm.bytes), scope: f.host.store.scope,
      namespace: f.query.namespace, name: f.query.name, binding: release.binding, manifest: release.manifest,
      artifact: f.wasm.id, app: f.app, publisher: release.publisher, source: f.source.id, platform: f.platform.id } };
}

test("the operator requires complete independent approvals before the first append", async t => {
  const { first, second, directory, options } = await catalogFixture(t);
  const a = review(first, "first"), b = review(second, "second");
  const publish = reviews => publishReviewedCatalog(directory, { ...options, reviews });
  await assert.rejects(publish([a]), /builtin-catalog/);
  await assert.rejects(publish([a, b, review(second, "extra")]), /builtin-catalog/);
  await assert.rejects(publish([a, a]), /builtin-inventory/);
  await assert.rejects(publish([a, { ...b, current: async () => true }]), /builtin-gate/);
  for (const key of ["app", "artifact", "scope", "publisher", "wasmSha256"]) {
    await assert.rejects(publish([a, { ...b, selection: { ...b.selection, [key]: "incorrect" } }]), /builtin-gate/);
  }
  for (const key of ["source", "platform"]) {
    await assert.rejects(publish([a, { ...b, selection: { ...b.selection, [key]: "incorrect" } }]), /builtin-inputs/);
  }
  assert.equal(first.transfers.length + second.transfers.length, 0);
  await assert.rejects(first.index.latest(first.query, first.host), /builtin-unknown/);
});

test("the operator reopens every head, honors withdrawal and releases the catalog handles", async t => {
  const { first, second, directory, options } = await catalogFixture(t);
  let active = true;
  const reviews = [review(first, "first"), { ...review(second, "second"), current: () => active }];
  const publish = () => publishReviewedCatalog(directory, { ...options, reviews });
  const firstReceipt = await publish();
  t.after(firstReceipt.disconnect);
  assert.equal(firstReceipt.services, 1);
  assert.deepEqual(firstReceipt.entries.map(row => row.id), ["first", "second"]);
  assert.ok(firstReceipt.current());
  const transfers = first.transfers.length + second.transfers.length;
  const again = await publish();
  assert.deepEqual(again.entries, firstReceipt.entries);
  assert.equal(first.transfers.length + second.transfers.length, transfers);
  again.disconnect();
  assert.equal(again.current(), false);
  assert.ok(firstReceipt.current());
  active = false;
  assert.equal(firstReceipt.current(), false);
  await assert.rejects(publish(), /builtin-gate/);
});

test("reviewed publication checks the stage after reopening promoted heads", async t => {
  const { first, second, directory, options, path } = await catalogFixture(t);
  const a = review(first, "first"), b = review(second, "second");
  const names = b.host.names, bad = new Uint8Array(first.wasm.bytes);
  bad[0] ^= 1;
  let manifests = 0;
  b.host = { ...b.host, names: { ...names, async read(id) {
    // The first resolve reads this manifest for admission. The second
    // reopens the promoted head, after both slots have been appended.
    if (id === second.first.manifest && ++manifests === 2) await writeFile(path("first"), bad);
    return names.read(id);
  } } };
  await assert.rejects(publishReviewedCatalog(directory, { ...options, reviews: [a, b] }), /builtin-artifact/);
  assert.equal(manifests, 2);
});

test("a thin entry point cannot substitute for the reviewed source tree", async t => {
  const { first, second, directory, options } = await catalogFixture(t);
  const a = review(first, "first"), b = review(second, "second");
  const publish = inputs => publishReviewedCatalog(directory, { ...options, reviews: [a, { ...b, inputs }] });
  const [source, platform] = b.inputs;
  const lib = { id: second.child.id, dependencies: [] };
  second.rows.get(lib.id).dependencies = [];
  const inputs = [{ ...source, dependencies: [lib.id] }, platform, lib];
  for (const bad of [undefined, [source], [source, source, platform], [source, platform, lib],
    inputs.slice(0, 2), inputs]) await assert.rejects(publish(bad), /builtin-inputs/);
  const row = second.rows.get(source.id);
  row.dependencies = [lib.id];
  await assert.rejects(publish(b.inputs), /builtin-inputs/);
  assert.equal(first.transfers.length + second.transfers.length, 0);
  const receipt = await publish(inputs);
  t.after(receipt.disconnect);
  assert.ok(receipt.current());
  assert.equal(second.transfers.filter(id => id === lib.id).length, 1);
  row.dependencies = [];
  await assert.rejects(publish(inputs), /builtin-inputs/);
});

async function notesWall(t) {
  const id = "notes-wall", base = "examples/tutorials/" + id, web = "examples/roc-web-wasm";
  const source = new TextEncoder().encode(
    'app [program] { pf: platform "../../../roc-web-wasm/platform.roc", core: "../core/main.roc" }');
  const f = await builtIn(t, { source, storeName: id });
  const tmp = await mkdtemp(join(tmpdir(), "id-rebuild-"));
  t.after(() => rm(tmp, { recursive: true, force: true }));
  const root = join(tmp, "independent"), directory = join(tmp, "stage");
  const put = async (name, data) => {
    const path = join(root, name);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, data);
  };
  const output = base + "/web/notes-wall-web.wasm";
  const manifest = '[app]\nid = "notes-wall"\nversion = "2"';
  const provenance = base + "/cartridges/manifest.json";
  const original = JSON.stringify({ upstreamRevision: revision, vendorRevision: revision });
  await put(provenance, original);
  await put(base + "/app.toml", manifest);
  await put(base + "/web/main.roc", source);
  await put(base + "/core/main.roc", "package [App] {}");
  await put(base + "/core/App.roc", "value = 1");
  await put(web + "/platform.roc", f.platform.bytes);
  for (const name of ["targets/wasm32/host.wasm", "build-host.sh", "host/build.zig", "host/build.zig.zon",
    "host/src/host.zig", "host/src/roc_platform_abi.zig"]) await put(web + "/" + name, name);
  for (const name of [base + "/web/build.sh", "nix/roc-version", "examples/roc-toolchain.sh"]) await put(name, name);
  const slot = review(f, id);
  slot.inputs = await reviewedTree(f, id, root);
  const entry = { id, service: false, version: slot.selection.version, sourcePath: "pkgs/id/" + base,
    sourceCommit: revision, permissions: [] };
  const catalog = JSON.stringify([{ ...entry, wasmSha256: sha(f.wasm.bytes) }]);
  await mkdir(join(directory, "apps"), { recursive: true });
  await writeFile(join(directory, "apps/notes-wall-web.wasm"), f.wasm.bytes);
  await writeFile(join(directory, "catalog.json"), catalog);
  return { f, directory, root, base, put, output, manifest, provenance, original, slot, entry, catalog };
}

test("Notes Wall requires matching independent metadata, module and complete build inputs before append", async t => {
  const { f, directory, root, base, put, output, manifest, provenance, original, slot, entry, catalog } = await notesWall(t);
  const publish = (row = entry) => publishReviewedCatalog(directory, { revision, catalogSha256: sha(catalog),
    authorized: () => true, reviews: [slot], rebuild: { root, registry: [{ id: "relay", service: true }, row] } });
  for (const change of [{ permissions: ["graph"] }, { sourceCommit: "b".repeat(40) },
    { sourcePath: "pkgs/id/apps/notes-wall" }, { wasmSha256: sha(f.wasm.bytes) }])
    await assert.rejects(publish({ ...entry, ...change }), /builtin-source: registry/);
  await put(output, "different build");
  await assert.rejects(publish(), /builtin-source: .*notes-wall-web.wasm/);
  await put(output, f.wasm.bytes);
  await put(base + "/app.toml", manifest + "\n# changed");
  await assert.rejects(publish(), /builtin-source: notes-wall/);
  assert.equal(f.transfers.length, 0);
  await put(base + "/app.toml", manifest);
  await put(provenance, JSON.stringify({ upstreamRevision: revision, vendorRevision: "f".repeat(40) }));
  await assert.rejects(publish(), /builtin-source: notes-wall/);
  await rm(join(root, provenance));
  await assert.rejects(publish(), /builtin-source: notes-wall/);
  await symlink(join(root, base, "app.toml"), join(root, provenance));
  await assert.rejects(publish(), /builtin-source: .*cartridges/);
  await rm(join(root, provenance));
  await put(provenance, original);
  assert.equal(f.transfers.length, 0);
  const receipt = await publish();
  t.after(receipt.disconnect);
  assert.ok(receipt.current());
  assert.equal(receipt.entries[0].source, f.source.id);
});

test("read-only audit requires approved rebuilt inputs and retained evidence without publishing", async t => {
  const { f, directory, root, put, output, slot, entry, catalog } = await notesWall(t);
  await put(output, f.wasm.bytes);
  // Set up a real, independently retained closure but do not promote it.
  const proof = await stageClosure(f.first, f.host);
  const selection = { ...slot.selection, evidence: proof.id };
  const workers = f.status.workers, transfers = f.transfers.length;
  const archived = f.bucket.data.size;
  const forbid = () => assert.fail("audit attempted a write or peer transfer");
  f.bucket.put = forbid;
  const { actor, scope } = f.host.signer;
  const host = { ...f.host, signer: { actor, scope }, obtain: forbid };
  const review = { ...slot, host, selection, storage: undefined, current: (pin, inputs) =>
    pin.evidence === proof.id && slot.current(pin, inputs) };
  const options = { revision, catalogSha256: sha(catalog), rebuild: { root, registry: [entry] },
    reviews: [review], authorized: pin => pin.revision === revision && pin.catalogSha256 === sha(catalog) };
  const audit = (changes = {}) => verifyReviewedCatalog(directory, { ...options, ...changes });
  const result = await audit();
  assert.ok(Object.isFrozen(result));
  assert.deepEqual(result, { revision, catalogSha256: sha(catalog), verifiedSlots: 1 });

  await assert.rejects(audit({ reviews: [] }), /builtin-catalog/);
  await assert.rejects(audit({ rebuild: undefined }), /builtin-rebuild/);
  await assert.rejects(audit({ authorized: async () => true }), /builtin-catalog/);
  await assert.rejects(audit({ reviews: [{ ...review, current: async () => true }] }), /builtin-gate/);
  await assert.rejects(audit({ reviews: [slot] }), /builtin-gate/);
  await assert.rejects(audit({ reviews: [{ ...review,
    selection: { ...selection, app: "wrong" } }] }), /builtin-source|builtin-release/);
  await assert.rejects(audit({ reviews: [{ ...review,
    selection: { ...selection, scope: f.source.id } }] }), /builtin-release/);
  await assert.rejects(audit({ reviews: [{ ...review, host: { ...host,
    plan: () => ({ ...f.plan, purpose: "rank" }) } }] }), /builtin-release/);
  await assert.rejects(audit({ signal: AbortSignal.abort() }), { name: "AbortError" });
  await put(output, "wrong independent build");
  await assert.rejects(audit(), /builtin-source/);
  await put(output, f.wasm.bytes);
  const staged = join(directory, "apps/notes-wall-web.wasm");
  const bad = new Uint8Array(f.wasm.bytes);
  bad[0] ^= 1;
  await writeFile(staged, bad);
  await assert.rejects(audit(), /builtin-artifact/);
  await writeFile(staged, f.wasm.bytes);

  const intercept = (read, current = review.current) => audit({ reviews: [{ ...review, current,
    host: { ...host, verifier: { scope, read } } }] });
  await assert.rejects(intercept((id, opts) =>
    id === f.platform.id ? null : host.verifier.read(id, opts)), /closure-unavailable/);
  await assert.rejects(intercept(async (id, opts) => {
    const item = await host.verifier.read(id, opts);
    if (id === f.platform.id) await writeFile(staged, bad);
    return item;
  }), /builtin-artifact/);
  await writeFile(staged, f.wasm.bytes);
  assert.deepEqual(await audit(), result);
  let active = true;
  await assert.rejects(intercept(async (id, opts) => {
    const item = await host.verifier.read(id, opts);
    if (id === f.source.id) active = false;
    return item;
  }, () => active), /builtin-gate/);
  assert.equal(active, false);
  await assert.rejects(intercept(async (id, opts) => {
    const item = await host.verifier.read(id, opts);
    if (id === f.platform.id) await writeFile(join(directory, "catalog.json"), catalog + "\n");
    return item;
  }), /builtin-catalog/);
  assert.equal(f.transfers.length, transfers);
  assert.equal(f.bucket.data.size, archived);
  assert.equal(f.status.workers, workers);
  await assert.rejects(f.index.latest(f.query, f.host), /builtin-unknown/);
});
