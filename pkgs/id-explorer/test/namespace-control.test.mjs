import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";

const id = n => digest(Uint8Array.of(n));
const [a, b, admin, reporter] = ["a","b","c","d"].map(s => "u-" + s.repeat(64));
const day = 86400000;
const path = "notes/page";
async function fixture(t) {
  const storage = catalogDb(), clock = { now: Date.UTC(2026, 1, 2) };
  t.after(storage.close);
  t.mock.method(Date, "now", () => clock.now);
  const authority = new NamespaceAuthority(storage);
  const keys = new Map(), pins = new Map();
  for (const actor of [a,b,admin,reporter]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign","verify"]);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    keys.set(actor, pair.privateKey);
    await authority.primary(actor);
  }
  const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() });
  const claims = new NamedClaims(authority, { normalize, evidence(actor, normalized, skeleton) {
    const stamp = { actor, normalized, skeleton, issued: clock.now, expires: clock.now + day };
    return { ...stamp, owner: actor, classification: "public", ceiling: "public", standing: "good",
      gate: "standard", verification: actor === a ? { ...stamp, kind: "project", reference: id(42) } : null,
      minAgeMs: 0, minActivity: 1 };
  } });
  const name = await claims.claim(a, "Studio");
  const ns = name.genesis.id;
  const trust = {
    key: actor => pins.get(actor), ceiling: actor => actor === admin ? "internal" : "public",
    operator: actor => actor === admin, exists: target => target === id(1),
    normalize, eligibleRename: (_, value) => value.normalized === "newstudio",
    disputeEvidence: (_, __, proof) => [id(3),id(4)].includes(proof),
    newEvidence: (_, proof) => proof === id(4), publicText: text => text === "Reviewed",
    merge: (proof, from, to) => proof === id(5) && from === a && to === b,
    mergeAppeal: (decision, _, from, to) => decision === id(6) && from === a && to === b,
  };
  const control = new NamespaceControl(authority, trust);
  const delegates = new NamespaceDelegates(authority, trust);
  function sign(actor, operation, data, namespace = ns, era = control.inspect(namespace, actor).era) {
    return signControl(keys.get(actor), { schema: "id.namespace.control/v1", actor, namespace, era,
      at: clock.now, nonce: crypto.randomUUID(), operation, data });
  }
  const submit = async (...args) => control.commit(await sign(...args));
  const act = async (actor, fields = { operation: "publish", path, version: "", target: id(1) }) => {
    const { owner, era } = control.inspect(ns, actor);
    return delegates.commit(await signNamespaceAction(keys.get(actor), {
      schema: "id.namespace.action/v1", actor, namespace: ns, owner, era, grant: null, at: clock.now,
      nonce: crypto.randomUUID(), ...fields,
    }));
  };
  return { authority, control, delegates, sign, submit, act, claims, name, ns, trust, clock };
}

test("signed acceptance keeps an exact historical binding and opens a clean ownership era", async t => {
  const { authority, control, delegates, submit, sign, act, claims, name, ns, clock } = await fixture(t);
  const bound = await act(a);
  assert.equal(control.inspect(ns, a).edits, 1);
  assert.equal(control.inspect(ns, a).claimClass, "verified");
  const offer = await submit(a, "offer", { recipient: b });
  await assert.rejects(submit(reporter, "accept", { offer: offer.id }));
  const acceptance = await sign(b, "accept", { offer: offer.id });
  const forged = { ...acceptance, signature: offer.signed.signature };
  await assert.rejects(control.commit(forged));
  const result = await control.commit(acceptance);
  assert.equal(result.outcome.offer, offer.id);
  assert.ok(await verifyActionReceipt(result.receipt, name.claim.event.home));
  assert.equal(authority.sql("SELECT count(*) AS n FROM namespace_controls")[0].n, 2);
  await assert.rejects(control.commit(acceptance));
  const resolved = await claims.resolve("studio", "public");
  assert.equal(resolved.current.owner, b);
  assert.equal(resolved.current.claimClass, "standard");
  assert.deepEqual(resolved.claim, name.claim);
  assert.equal(control.inspect(ns, a).edits, 0);
  assert.deepEqual(delegates.history(ns,path,"public")[0].id, bound.id);
  await assert.rejects(act(a));
  await act(b);
  assert.equal(control.inspect(ns, b).edits, 1);
  await assert.rejects(claims.claim(a, "STUDIO"));
  const pending = await submit(b, "offer", { recipient: a });
  clock.now += 30*day;
  await assert.rejects(submit(a, "accept", { offer: pending.id }));
  await submit(a, "expire", { offer: pending.id });
  assert.equal(control.inspect(ns, a).owner, b);
});

test("freeze covers control, marks publication, preserves resolution until emergency, and applies combined remedies atomically", async t => {
  const { control, delegates, submit, sign, act, claims, name, ns, clock } = await fixture(t);
  const offer = await submit(a, "offer", { recipient: b });
  const { id: caseId } = await submit(reporter, "file", { ground: "abuse", evidence: id(3) });
  const rationale = "Reviewed";
  assert.equal(control.inspect(ns, a).freeze, "none");
  await submit(admin, "screen", { caseId, accepted: true, rationale });
  await assert.rejects(submit(b, "accept", { offer: offer.id }));
  await assert.rejects(act(a, { operation: "grant", area: {
    namespace: ns, prefix: "notes", role: "publish", recipient: b, start: clock.now,
  } }));
  const bound = await act(a);
  assert.equal(bound.receipt.event.underDispute, true);
  assert.ok(await verifyActionReceipt(bound.receipt, name.claim.event.home));
  assert.equal((await claims.resolve(ns,"public")).genesis.id, ns);
  const era = control.inspect(ns,a).era;
  await submit(admin, "emergency", { caseId, full: true, rationale });
  assert.throws(() => delegates.history(ns,path,"public"));
  await assert.rejects(claims.resolve("Studio","public"));
  assert.deepEqual(control.disputes(ns, reporter), []);
  assert.equal(control.disputes(ns, admin)[0].filer, reporter);
  await control.commit(await sign(admin, "emergency", { caseId, full: false, rationale }, ns, era));
  clock.now += 14*day;
  const transfer = { kind: "transfer", recipient: b };
  await assert.rejects(submit(admin, "decide", { caseId, rationale,
    remedies: [transfer, { kind: "rename", raw: "qotd" }] }));
  assert.equal(control.inspect(ns, a).owner, a);
  const decision = await submit(admin, "decide", { caseId, rationale,
    remedies: [transfer, { kind: "rename", raw: "NewStudio" }] });
  const after = await claims.resolve("studio","public");
  assert.equal(after.current.owner, b);
  assert.equal(after.current.normalized, "newstudio");
  assert.deepEqual(await claims.resolve("NewStudio","public"), after);
  const view = control.disputes(ns, reporter);
  assert.equal(view[0].rationale, rationale);
  for (const secret of [reporter, id(3)]) assert.ok(!JSON.stringify(view).includes(secret));
  await assert.rejects(claims.claim(b,"Studio"));
  clock.now = decision.outcome.redirectUntil;
  await assert.rejects(claims.resolve("studio","public"));
  const newer = await claims.claim(b,"Studio");
  assert.notEqual(newer.genesis.id, ns);
  assert.equal((await claims.resolve("NewStudio","public")).genesis.id, ns);
  assert.equal(delegates.history(ns,path,"public")[0].id, bound.id);
  t.diagnostic(JSON.stringify({ screened: 1, marked: 1, combinedRollback: true, redirectMonths: 12 }));
});

test("only explicit account consolidation moves the primary alias and an operator appeal can restore it", async t => {
  const { authority, control, submit, claims, ns } = await fixture(t);
  const primary = (await authority.primary(a)).genesis.id;
  await assert.rejects(submit(a, "offer", { recipient: b }, primary));
  await assert.rejects(submit(a, "merge", { from: a, to: b, proof: id(9) }, primary));
  const result = await submit(a, "merge", { from: a, to: b, proof: id(5) }, primary);
  for (const key of [ns,primary]) assert.equal(control.inspect(key, b).owner, b);
  assert.equal(control.inspect(primary,b).normalized, a);
  await assert.rejects(claims.claim(a, "merged-away"));
  const offer = await submit(b, "offer", { recipient: a });
  await assert.rejects(submit(a, "accept", { offer: offer.id }));
  const appeal = { merge: result.id, decision: id(6) };
  await assert.rejects(submit(a, "merge-appeal", appeal, primary));
  await submit(admin, "merge-appeal", appeal, primary);
  for (const key of [ns,primary]) assert.equal(control.inspect(key,a).owner, a);
  assert.equal((await authority.primary(a)).genesis.id, primary);
  assert.equal((await claims.claim(a, "restored")).current.owner, a);
});
