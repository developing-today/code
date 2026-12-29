import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { signer } from "./payments/conformance.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";

const app = commitment("app", "drawing"), other = commitment("app", "other");
const namespace = commitment("namespace", "publisher"), world = commitment("world", "craft");
const proof = async (who, record) => ({ record, signature: await sign(who.key, "app-binding", record) });

async function fixture(t) {
  const { ctx, db, setExecHook } = makeSuperWorldCtx();
  t.after(() => db.close());
  const [operator, publisher, first, second, stranger] = await Promise.all(Array.from({ length: 5 }, signer));
  const trust = { at: 100, publisher: publisher.id };
  const open = () => new AppBindings(ctx.storage, { operator: operator.id, now: () => trust.at,
    publisher: (ns, id) => ns === namespace && [app, other].includes(id) ? trust.publisher : null });
  const registry = open();
  const bind = { action: "bind", app, namespace, world, publisher: publisher.id, path: ["media", "draw"],
    custody: "hosted", key: first.id, version: 1, at: trust.at, previous: null };
  const rotate = (previous, fields = {}) => ({ ...bind, action: "rotate", version: 2,
    key: second.id, previous, at: trust.at, custody: "self-hosted", ...fields });
  const control = (action, previous, at = trust.at) => ({ action, app, previous, at, rationale: "review" });
  return { registry, open, db, setExecHook, trust, operator, publisher, first, second, stranger,
    bind, rotate, control };
}

test("#32555 signed binding rotation retains resolvable provenance and old signatures across restart", async t => {
  const { registry, open, db, trust, publisher, first, second, bind, rotate } = await fixture(t);
  const request = await proof(publisher, bind);
  const one = await registry.commit(request);
  assert.equal(one.key, first.id);
  assert.equal(one.version, 1);
  assert.equal(one.status, "active");
  assert.ok(Object.isFrozen(one) && Object.isFrozen(one.path) && Object.isFrozen(one.record.path));
  assert.deepEqual(await registry.commit(request), one);
  const statement = { app, binding: one.id, at: 104, description: "sample" };
  const oldSignature = await sign(first.key, "app-record", statement);
  trust.at = 110;
  const two = await registry.commit(await proof(publisher, rotate(one.id, { at: 101 })));
  assert.equal(two.key, second.id);
  assert.equal(two.custody, "self-hosted");
  assert.equal(two.record.previous, one.id);
  assert.equal(two.at, 110);
  assert.equal(two.record.at, 101);
  const restored = open();
  assert.deepEqual(restored.resolve(app, "sign"), two);
  assert.equal(restored.asOfTime(app, 99, one.id), null);
  assert.equal(restored.asOfTime(app, 109, two.id), null);
  assert.equal(restored.asOfTime(app, 111, one.id), null);
  assert.deepEqual(restored.asOfTime(app, 110, two.id), two);
  assert.deepEqual(restored.byKey(first.id), one);
  assert.equal(restored.asOf(other, one.id), null);
  const then = restored.asOfTime(app, statement.at, statement.binding);
  assert.ok(await verifies(then.key, oldSignature, "app-record", statement));
  assert.equal(await verifies(two.key, oldSignature, "app-record", statement), false);
  assert.deepEqual(restored.history(app, 0, 1), [one]);
  assert.deepEqual(restored.history(app, one.seq), [two]);
  for (const snapshot of restored.history(app)) {
    const { id, file, bytes } = restored.provenance(snapshot.id);
    assert.equal(digest(bytes), file.hash);
    assert.equal(descriptor(file), id);
    assert.equal(id, snapshot.id);
    const event = JSON.parse(new TextDecoder().decode(bytes));
    assert.equal(event.issuer, publisher.id);
    assert.ok(await verifies(publisher.id, event.signature, "app-binding", event.record));
  }
  assert.throws(() => db.exec("UPDATE app_binding_log SET accepted=0"), /immutable/);
  assert.throws(() => db.exec("DELETE FROM app_binding_log"), /immutable/);
  await assert.rejects(restored.commit(request), /stale-binding/);
});

test("#32555 authenticated head IDs distinguish rotations in the same Worker clock tick", async t => {
  const { registry, trust, publisher, operator, bind, rotate, control } = await fixture(t);
  const one = await registry.commit(await proof(publisher, bind));
  const receipt = { app, at: trust.at, binding: one.id };
  const signature = await sign(operator.key, "outputs", receipt);
  const two = await registry.commit(await proof(publisher, rotate(one.id)));
  assert.equal(one.at, two.at);
  assert.ok(await verifies(operator.id, signature, "outputs", receipt));
  assert.equal(await verifies(operator.id, signature, "outputs", { ...receipt, binding: two.id }), false);
  assert.deepEqual(registry.asOfTime(app, receipt.at, receipt.binding), one);
  assert.deepEqual(registry.asOfTime(app, receipt.at, two.id), two);
  assert.deepEqual(registry.resolve(app), two);
  assert.equal(registry.asOfTime(app, receipt.at + 1, one.id), null);
  await registry.commit(await proof(operator, control("suspend", two.id)));
  assert.equal(registry.resolve(app), null);
  assert.deepEqual(registry.asOfTime(app, receipt.at, receipt.binding), one);
});

test("#32555 suspension, publisher appeal and operator reinstatement never bypass permanent revocation", async t => {
  const { registry, open, trust, operator, publisher, bind, rotate, control } = await fixture(t);
  const one = await registry.commit(await proof(publisher, bind));
  trust.at = 120;
  const suspend = control("suspend", one.id);
  await assert.rejects(registry.commit(await proof(publisher, suspend)), /bad-binding-signature/);
  const blocked = await registry.commit(await proof(operator, suspend));
  assert.equal(blocked.status, "suspended");
  for (const purpose of ["currency", "sign", "secrets", "ops"]) assert.equal(open().resolve(app, purpose), null);
  assert.equal(registry.asOfTime(app, trust.at + 1, one.id), null);
  await assert.rejects(registry.commit(await proof(publisher, rotate(blocked.id))), /wrong-rotation/);
  await assert.rejects(registry.commit(await proof(operator, control("appeal", blocked.id))), /bad-binding-signature/);
  const appeal = await registry.commit(await proof(publisher, control("appeal", blocked.id)));
  assert.equal(registry.resolve(app), null);
  await assert.rejects(registry.commit(await proof(publisher, control("reinstate", appeal.id))),
    /bad-binding-signature/);
  trust.at = 130;
  const restored = await registry.commit(await proof(operator, control("reinstate", appeal.id)));
  assert.equal(registry.resolve(app).key, one.key);
  assert.equal(restored.version, 1);
  assert.equal(registry.asOfTime(app, 125, appeal.id), null);
  trust.at = 140;
  const again = await registry.commit(await proof(operator, control("suspend", restored.id)));
  const second = await registry.commit(await proof(publisher, control("appeal", again.id)));
  const denied = await registry.commit(await proof(operator, control("deny", second.id)));
  assert.equal(registry.resolve(app), null);
  const revoke = control("revoke", denied.id);
  await assert.rejects(registry.commit(await proof(operator, revoke)), /bad-binding-signature/);
  const revoked = await registry.commit(await proof(publisher, revoke));
  assert.equal(open().head(app).status, "revoked");
  assert.equal(open().resolve(app), null);
  await assert.rejects(registry.commit(await proof(operator, control("reinstate", revoked.id))), /binding-revoked/);
  await assert.rejects(registry.commit(await proof(publisher, rotate(revoked.id))), /binding-revoked/);
  assert.deepEqual(registry.asOfTime(app, 139, restored.id), restored);
  assert.deepEqual(registry.asOf(app, one.id), one);
});

test("#32555 bind and rotation require exact publisher, app, namespace, scope, version and unused key", async t => {
  const { registry, trust, publisher, operator, first, stranger, bind, rotate, control } = await fixture(t);
  await assert.rejects(registry.commit(await proof(stranger, { ...bind, publisher: stranger.id })), /wrong-publisher/);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, namespace: world })), /wrong-publisher/);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, key: operator.id })), /key-in-use/);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, at: 101 })), /bad-binding-time/);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, path: [".."] })), /bad-binding/);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, secret: "never" })), /bad-binding/);
  const request = await proof(publisher, bind);
  await assert.rejects(registry.commit({ ...request, record: { ...bind, app: other } }), /bad-binding-signature/);
  const pending = registry.commit(request);
  trust.publisher = stranger.id;
  await assert.rejects(pending, /wrong-publisher/);
  trust.publisher = publisher.id;
  const one = await registry.commit(request);
  await assert.rejects(registry.commit(await proof(publisher, { ...bind, app: other })), /key-in-use/);
  for (const change of [{ world: namespace }, { path: ["music"] }, { namespace: world }])
    await assert.rejects(registry.commit(await proof(publisher, rotate(one.id, change))), /wrong-rotation/);
  await assert.rejects(registry.commit(await proof(publisher, rotate(one.id, { version: 3 }))), /wrong-key-version/);
  await assert.rejects(registry.commit(await proof(publisher, rotate(one.id, { key: first.id }))), /key-in-use/);
  trust.publisher = null;
  assert.equal(registry.resolve(app), null);
  await assert.rejects(registry.commit(await proof(publisher, rotate(one.id))), /wrong-publisher/);
  const revoked = await registry.commit(await proof(publisher, control("revoke", one.id)));
  assert.equal(revoked.status, "revoked");
});

test("#32555 signature verification has a single commit point under races, mutation and SQLite faults", async t => {
  const { registry, open, setExecHook, publisher, stranger, bind, rotate } = await fixture(t);
  const request = await proof(publisher, bind);
  const pending = registry.commit(request);
  request.record.path[1] = "changed";
  const one = await pending;
  assert.deepEqual(one.path, ["media", "draw"]);
  bind.path[1] = "draw";
  const a = await proof(publisher, rotate(one.id));
  const b = await proof(publisher, rotate(one.id, { key: stranger.id }));
  setExecHook(sql => { if (sql.includes("INSERT INTO app_binding_log")) throw Error("write fault"); });
  await assert.rejects(registry.commit(a), /write fault/);
  setExecHook(null);
  assert.deepEqual(open().head(app), one);
  const results = await Promise.allSettled([registry.commit(a), open().commit(b)]);
  assert.equal(results.filter(r => r.status === "fulfilled").length, 1);
  assert.match(results.find(r => r.status === "rejected").reason.message, /stale-binding/);
  assert.equal(open().history(app).length, 2);
});
