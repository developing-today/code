import assert from "node:assert/strict";
import test from "node:test";
import { reviewObservations } from "../src/graph-provenance.mjs";
import { releaseBindingEvidence } from "../src/named-release.mjs";
import { hash, scenario } from "./closure-fixture.mjs";
import { intakeFor } from "./takedown-accounts.mjs";

const mark = (scope, state = "annotated") => ({
  scope, state, rationale: scope === "namespace-resolution" && state === "annotated" ? "impersonation" : "abusive-content",
  ...(state === "annotated" ? { label: "under takedown review" } : {}),
});

function audit(f) {
  const { store, policy } = f.host;
  const { id: object, file } = f.manifest;
  const subject = { object, hash: file.hash, scope: store.scope };
  const upload = f.rows.get(object).upload;
  return (source = store, roots = [upload]) => reviewObservations(subject, roots, source, policy);
}

test("current marks follow the exact binding, name and namespace without changing signed observations", async t => {
  const f = await scenario(t);
  const binding = query => releaseBindingEvidence(query ?? f.query, f.host.names);
  const original = await binding();
  const observations = audit(f);
  const before = await observations();
  const report = await intakeFor(f);
  const rule = await report(f.manifest.id);
  await report(f.pin.binding, "binding");
  const name = await report(hash(f.query.name), "name");
  await report(f.query.namespace, "namespace-resolution");
  const expected = [mark("object"), mark("binding"), mark("name"), mark("namespace-resolution")];
  assert.deepEqual(await binding(), { ...original, takedowns: expected });
  assert.deepEqual(await observations(), { ...before, takedowns: [mark("object")] });
  const moved = await f.publish(f.source);
  const latest = await binding();
  assert.equal(latest.binding, moved.id);
  assert.deepEqual(latest.takedowns, expected.slice(2));
  await name.suspend();
  expected[2] = mark("name", "suspended");
  assert.deepEqual((await binding()).takedowns, expected.slice(2));
  const pin = { ...f.query, pin: f.pin };
  assert.deepEqual(await binding(pin), { ...original, takedowns: expected });
  await name.clear();
  await rule.clear();
  assert.deepEqual((await binding(pin)).takedowns, [mark("binding"), mark("namespace-resolution")]);
  assert.deepEqual(await observations(), before);
  f.host.names.auditAllowed = () => false;
  assert.deepEqual(await binding(pin), { status: "withheld" });
  f.host.names.auditAllowed = () => true;
  f.status.eligible = false;
  assert.deepEqual(await binding(pin), { status: "unavailable" });
});

test("verified byte history refreshes after a signed appeal without erasing the original upload", async t => {
  const f = await scenario(t);
  const observations = audit(f);
  const original = await observations();
  const report = await intakeFor(f);
  const rule = await report(f.manifest.file.hash);
  const snapshot = await observations();
  assert.deepEqual(snapshot, { ...original, takedowns: [mark("object")] });
  const { store } = f.host;
  const latest = await observations({ ...store, async load(id) {
    const bytes = await store.load(id);
    await rule.suspend();
    return bytes;
  } });
  const suspended = { ...original, takedowns: [mark("object", "suspended")] };
  assert.deepEqual(latest, suspended);
  const restore = await rule.appeal();
  assert.deepEqual(await observations(), suspended);
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  t.mock.timers.tick(15 * 86400000);
  await restore();
  assert.deepEqual(await observations(), original);
  assert.deepEqual(snapshot.takedowns, [mark("object")]);
});

test("an unverified history or a withdrawn reader never learns marks", async t => {
  const f = await scenario(t);
  const observations = audit(f);
  const report = await intakeFor(f);
  await report(f.manifest.file.hash);
  const { store, policy } = f.host;
  for (const [source, status] of [
    [{ ...store, load: () => null }, "missing"],
    [{ ...store, load: () => Uint8Array.of(1) }, "broken"],
    [{ ...store, load() { throw Error("offline"); } }, "unavailable"],
  ]) {
    const result = await observations(source);
    assert.equal(result.status, status);
    assert.equal(Object.hasOwn(result, "takedowns"), false);
  }
  assert.deepEqual(await observations(store, []), { status: "unsigned" });
  assert.deepEqual(await observations({ ...store, async load(id) {
    const bytes = await store.load(id);
    policy.visible = () => false;
    return bytes;
  } }), { status: "withheld" });
});
