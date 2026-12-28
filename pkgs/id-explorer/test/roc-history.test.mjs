import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import test from "node:test";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { replaySubmittedRoc } from "../scripts/roc-submission.mjs";
import { Catalog } from "../src/catalog.mjs";
import { releaseNames } from "../src/named-release.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { graph, reviewFixture } from "./roc-review-fixture.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { intakeFor } from "./takedown-accounts.mjs";

const unavailable = /history-unavailable/;

// Signed ABI vectors over real private archives, SQL name receipts and
// metered workers. The owned compiler proof is roc-supervisor-smoke.mjs.
async function replaced(t) {
  const dir = await mkdtemp("/tmp/roc-history-");
  t.after(() => rm(dir, { recursive: true, force: true }));
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const f = await reviewFixture(t, { first: true, keys, filename: dir + "/private.sqlite" });
  const { host, accounts, publisher, post, rows, stage } = f;
  const authority = accounts.namespaces;
  const primary = await authority.primary(publisher);
  const home = primary.claim.event.home;
  const namespace = primary.genesis.id;
  const name = "apps/checklist";
  const ceiling = () => "private";
  const delegates = new NamespaceDelegates(authority, {
    key: id => id === publisher ? publisher.slice(2) : null, ceiling,
    exists(id) {
      const row = host.catalog.one("SELECT record FROM roc_reviews WHERE state='published'");
      return !!row && JSON.parse(row.record).manifest === id;
    },
  });
  const names = releaseNames(delegates, { home, ceiling, eligible: () => true });
  async function publish(version) {
    const draft = await stage();
    await draft.submit(post(), draft.id);
    const result = await draft.publish(post(), draft.id);
    const receipt = await delegates.commit(await signNamespaceAction(keys.privateKey, {
      schema: "id.namespace.action/v1", namespace, era: primary.proof.id, owner: publisher,
      actor: publisher, grant: null, at: Date.now(), nonce: crypto.randomUUID(),
      operation: "publish", path: name, version, target: draft.manifest,
    }));
    const row = (await rows())[0];
    return { ...result, review: draft.id, record: row.record, binding: receipt.id };
  }
  const original = await publish("1");
  const selection = { id: original.review, demo: original.record.demos[0] };
  const history = {
    namespace, home, ceiling, version: "1", binding: original.binding,
    reference: original.reference, readDemo: host.readDemo,
    authorize: pin => pin.actor === publisher && pin.id === selection.id && pin.demo === selection.demo,
  };
  const profile = { ...host.profile };
  delete host.draft;
  // A changed compiler pin and signed result replace both the manifest
  // and the executable. Replaying the current bytes could never pass.
  f.service.compiler = host.profile.compiler = "f".repeat(64);
  const next = await f.warm(buildSyntheticRocWasmBytes({ revision: 2 }, { wants: "{}" }));
  const { object } = await captureDemo(next, host.runtime, { seed: "23",
    actions: [{ op: "touch", participant: 1, text: "tap" }] });
  host.review = { listing: { ...original.record.listing, version: "2" }, services: [], demos: [object.id] };
  host.readDemo = id => id === object.id ? object.bytes : undefined;
  const replacement = await publish("2");
  assert.notEqual(original.record.buildSha256, replacement.record.buildSha256);
  assert.notEqual(original.record.artifact, replacement.record.artifact);
  assert.notEqual(original.reference.key, replacement.reference.key);
  host.storage.reopen();
  const current = () => names.resolve({ namespace, name }).id;
  assert.equal(current(), replacement.binding);
  const trusted = { ...host, profile, history, archives: f.ledger.open() };
  const replay = (request = post(), input = selection) => replaySubmittedRoc(request, trusted, input);
  return { ...f, original, replacement, trusted, history, selection, replay, current };
}

test("an exact signed prior binding replays its own retained build without reopening distribution", async t => {
  const { original, replacement, trusted, catalog, current, replay, cache } = await replaced(t);
  const { app, buildSha256, publisher, manifest, demos } = original.record;
  const live = () => {
    assert.equal(current(), replacement.binding);
    assert.equal(catalog.published(app, publisher, buildSha256), false);
    assert.equal(catalog.published(app, publisher, replacement.record.buildSha256), true);
    assert.equal(cache.size, 2);
  };
  live();
  await assert.rejects(original.openArchive({ allowed: () => true }), /publication-unavailable/);
  const receipts = [];
  trusted.runtime.observe = (receipt, scope) => receipts.push({ receipt, scope });
  assert.deepEqual(await replay(), { binding: original.binding, manifest, buildSha256, demo: demos[0],
    steps: 1, touchCommands: 0, started: true, restored: true, replayed: true });
  assert.deepEqual(receipts.map(r => r.scope.demoPass), ["run", "reload", "replay"]);
  assert.ok(receipts.every(r => r.scope.buildSha256 === buildSha256 && r.receipt.bandwidthBytes === 0));
  live();
});

test("history rejects another reader, an unpinned name, a substitute archive or a revoked policy", async t => {
  const { trusted, history, post, outsider, reviewer, replacement, selection, replay, ledger,
    files, dep, hide, logout } = await replaced(t);
  let workers = 0;
  trusted.runtime.createWorker = () => { workers++; throw Error("unexpected worker"); };
  for (const user of [outsider, reviewer]) await assert.rejects(replay(post(user.request)), unavailable);
  await assert.rejects(replay(post(), { ...selection, demo: graph("unknown") }), unavailable);
  await assert.rejects(replay(post(), { ...selection, id: replacement.review }), unavailable);
  for (const fields of [{ binding: null }, { binding: replacement.binding }, { version: null }, { version: "2" },
    { reference: replacement.reference }, { readDemo: () => trusted.readDemo(replacement.record.demos[0]) },
    { authorize: () => false }, { home: "e".repeat(64) }]) {
    trusted.history = { ...history, ...fields };
    await assert.rejects(replay(), unavailable);
  }
  trusted.history = history;
  hide(true);
  await assert.rejects(replay(), unavailable);
  hide(false);
  ledger.state.allowed = false;
  await assert.rejects(replay(), unavailable);
  ledger.state.allowed = true;
  files.get(dep).allowed = false;
  await assert.rejects(replay(), unavailable);
  files.get(dep).allowed = true;
  const readDemo = history.readDemo;
  let active = true;
  trusted.profile.status = () => active ? "active" : "revoked";
  history.readDemo = id => { active = false; return readDemo(id); };
  await assert.rejects(replay(), unavailable);
  active = true;
  history.readDemo = id => { trusted.profile.status = () => "active"; return readDemo(id); };
  await assert.rejects(replay(), unavailable);
  history.readDemo = readDemo;
  await logout();
  await assert.rejects(replay(), unavailable);
  assert.equal(workers, 0);
});

test("withdrawal and restoration during a private replay invalidate that attempt", async t => {
  const { trusted, replay, hide } = await replaced(t);
  const createWorker = trusted.runtime.createWorker;
  let workers = 0;
  trusted.runtime.createWorker = () => {
    const worker = createWorker();
    workers++;
    queueMicrotask(() => { hide(true); hide(false); });
    return worker;
  };
  await assert.rejects(replay(), unavailable);
  assert.equal(workers, 1);
  trusted.runtime.createWorker = createWorker;
  assert.equal((await replay()).replayed, true);
});

test("independent old-package and signed dependency holds deny replay without hiding the replacement", async t => {
  const { trusted, history, original, replacement, catalog, reviewer, files, dep, replay } = await replaced(t);
  const { app, publisher, buildSha256 } = original.record;
  const db = trusted.storage;
  const decisions = new Map();
  const writer = new Catalog(db.sql, [], { localPackageDecision: id => decisions.get(id) });
  const decide = (action, previous = null) => {
    const id = graph(action);
    decisions.set(id, { id, previous, local: true, scope: "object", operator: reviewer.reader,
      rationale: "abusive-content", sha256: buildSha256, action });
    assert.equal(db.transactionSync(() => writer.applyPackageDecision(id)), true);
    return id;
  };
  const revision = catalog.publicationRevision(app);
  const denied = decide("suspend");
  await assert.rejects(replay(), unavailable);
  decide("restore", denied);
  const report = await intakeFor({ db, query: history });
  const hold = await report(files.get(dep).file.hash);
  await hold.suspend();
  await assert.rejects(replay(), unavailable);
  await hold.clear();
  assert.equal((await replay()).replayed, true);
  assert.equal(catalog.published(app, publisher, replacement.record.buildSha256, revision), true);
});
