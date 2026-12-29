import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { stageClosure, verifyClosure } from "../src/public-closure.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { hash, scenario } from "./closure-fixture.mjs";
import { intakeFor } from "./takedown-accounts.mjs";

async function transitive(t, owned) {
  const f = await builtIn(t, owned);
  const report = await intakeFor(f);
  const byHash = await report(f.child.file.hash), byObject = await report(f.child.id);
  const promote = () => f.index.promote(f.first, f.host, null);
  const before = f.status.workers;
  await byHash.suspend();
  await assert.rejects(promote(), /closure-stale/);
  const row = f.rows.get(f.child.id);
  row.file = f.art.file;
  await assert.rejects(promote(), /closure-stale/);
  delete row.file;
  await assert.rejects(promote(), /closure-stale/);
  row.file = f.child.file;
  await byObject.suspend();
  await byHash.clear();
  await assert.rejects(promote(), /closure-stale/);
  assert.deepEqual(f.transfers, []);
  assert.equal(f.status.workers, before);
  await byObject.temporaryLift();
  await promote();
  assert.ok(f.status.workers > before);
  const proof = await f.index.open(f.first, f.host);
  assert.deepEqual((await proof.read(f.wasm.id)).bytes, f.wasm.bytes);
  const direct = await report(f.wasm.id);
  assert.equal(proof.current(), true, "a report alone does not suspend");
  await direct.suspend();
  assert.equal(proof.current(), false);
  await assert.rejects(f.index.open(f.first, f.host), /closure-stale/);
}

test("a signed transitive byte or descriptor suspension stops promotion before replay and transfer", t => transitive(t));
if (process.env.ID_OWNED_PLAYER) test("compiled Checklist observes independent decisions and a signed lift", async t => {
  const bytes = new Uint8Array(await readFile(join(process.env.ID_OWNED_PLAYER, "apps/checklist-web.wasm")));
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  await transitive(t, { bytes, source, checklist: true, actions: [
    { op: "input", participant: 1, text: "add sample" }, { op: "touch", participant: 1, text: "check sample" },
  ] });
});

test("late intake gates an in-flight read, pins, members and latest until independent re-verification", async t => {
  const f = await builtIn(t);
  const { evidence } = await f.index.promote(f.first, f.host, null);
  const proof = await f.index.open(f.first, f.host, { pinned: true });
  const report = await intakeFor(f);
  const unrelated = await report(f.plan.ledger);
  await unrelated.suspend();
  assert.equal(proof.current(), true);
  const decision = await report(f.art.file.hash);
  assert.deepEqual(proof.member(f.art.id), f.art.file);
  const original = f.host.verifier;
  f.host.verifier = { ...original, async read(id) {
    const held = await original.read(id);
    await decision.suspend();
    return held;
  } };
  await assert.rejects(proof.read(f.art.id), /closure-stale|builtin-stale/);
  f.host.verifier = original;
  assert.equal(proof.current(), false);
  assert.throws(() => proof.member(f.art.id), /builtin-stale/);
  await assert.rejects(f.index.latest(f.query, f.host), /closure-stale/);
  const reopen = () => f.index.open(f.first, f.host, { pinned: true });
  await assert.rejects(reopen(), /closure-stale/);
  await decision.clear();
  assert.equal(proof.current(), false);
  const fresh = await reopen();
  assert.equal(fresh.evidence, evidence);
  assert.deepEqual((await fresh.read(f.art.id)).bytes, f.art.bytes);
});

test("the exact signed binding is narrower than the name and namespace", async t => {
  const f = await builtIn(t);
  const report = await intakeFor(f);
  const { binding, name, namespace } = f.first;
  const previous = await f.index.promote(f.first, f.host, null);
  const other = await f.issue("3");
  assert.equal(f.first.manifest, other.manifest);
  const rule = await report(binding, "binding");
  await rule.suspend();
  await assert.rejects(f.index.open(f.first, f.host), /closure-stale/);
  await f.index.promote(other, f.host, previous.binding);
  const open = () => f.index.open(other, f.host);
  for (const [id, scope] of [[hash(name), "name"], [namespace, "namespace-resolution"]]) {
    const proof = await open();
    const restriction = await report(id, scope);
    await restriction.suspend();
    assert.equal(proof.current(), false);
    await assert.rejects(open(), /closure-stale/);
    await restriction.clear();
  }
  assert.equal((await open()).current(), true);
  await assert.rejects(f.index.open(f.first, f.host, { pinned: true }), /closure-stale/);
});

test("rank proof, held validator and verification all consult the original account catalog", async t => {
  const f = await scenario(t);
  const report = await intakeFor(f);
  const rule = await report(f.verifierFile.id);
  const proof = await f.stage();
  assert.equal(proof.current(), true);
  await rule.suspend();
  assert.equal(proof.current(), false);
  await assert.rejects(proof.read(f.verifierFile.id), /closure-stale/);
  await assert.rejects(verifyClosure(f.release, proof.id, f.host), /closure-stale/);
  await rule.clear();
  assert.equal((await verifyClosure(f.release, proof.id, f.host)).current(), true);
  const wrapped = await f.open({}, { resolve: query => f.namesHost.resolve(query) });
  await assert.rejects(stageClosure(wrapped, f.host), /closure-stale/);
});

test("a decision while obtaining a dependency prevents promotion or retaining the transfer", async t => {
  const f = await builtIn(t);
  const report = await intakeFor(f);
  const decision = await report(f.shared.file.hash);
  f.host.obtain = async id => {
    await decision.suspend();
    return f.graph.get(id);
  };
  await assert.rejects(f.index.promote(f.first, f.host, null), /closure-stale/);
  assert.equal(await f.host.archive.read(f.first.manifest), null);
  await assert.rejects(f.index.latest(f.query, f.host), /builtin-unknown/);
});
