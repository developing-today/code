import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { NamespaceFederation } from "../src/namespace-federation.mjs";
import { GlobalRegistry } from "../src/namespace-global.mjs";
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
  const { authority, control, delegates, submit, sign, act, claims, name, ns, clock, trust } = await fixture(t);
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
  const catalog = catalogDb();
  t.after(catalog.close);
  const { normalize } = trust;
  const registry = new GlobalRegistry(new NamespaceAuthority(catalog), {
    registry: id(52), operators: [trust.key(a), trust.key(b)], normalize,
  });
  const federation = new NamespaceFederation(authority, { registry, normalize, pin: () => false });
  const alias = await federation.prepare("studio", "public");
  const current = await federation.prepare("NewStudio", "public");
  assert.equal(alias.root.namespace, ns);
  assert.equal(alias.current(), true);
  clock.now = decision.outcome.redirectUntil;
  assert.equal(alias.current(), false);
  assert.equal(current.current(), true);
  await assert.rejects(claims.resolve("studio","public"));
  const newer = await claims.claim(b,"Studio");
  assert.notEqual(newer.genesis.id, ns);
  assert.equal(alias.current(), false);
  assert.equal((await federation.resolve("studio", "public")).namespace, newer.genesis.id);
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

test("detection is advisory, owner approval moves only the named claim, succession requires operator evidence", async t => {
  const { authority, control, claims, ns, trust, submit, clock } = await fixture(t);
  const original = (await claims.resolve(ns, "public")).current;
  clock.now += 90 * day - 1;
  await assert.rejects(submit(admin, "detect", {}));
  clock.now++;
  const mark = await submit(admin, "detect", {});
  assert.equal(mark.outcome.reason, "unused");
  assert.equal(control.dormant(admin)[0].namespace, ns);
  assert.deepEqual((await claims.resolve("studio", "public")).current, original);
  const { id: request } = await submit(b, "request-claim", {});
  await assert.rejects(submit(b, "approve-claim", { request }));
  clock.now += 400 * day;
  await submit(admin, "notice", { detection: mark.id });
  assert.equal(control.inspect(ns,b).owner, a);
  await submit(a, "approve-claim", { request });
  assert.equal(control.inspect(ns,b).owner, b);
  assert.equal(control.dormant(admin).length, 0);
  const data = { recipient: a, conditions: id(8) };
  const first = await submit(b, "designate", data);
  await submit(b, "cancel-designation", { designation: first.id });
  const proof = id(9);
  await assert.rejects(submit(admin, "activate", { designation: first.id, proof }));
  const { id: designation } = await submit(b, "designate", data);
  await assert.rejects(submit(admin, "activate", { designation, proof }));
  trust.succession = (ref, terms) => ref === proof && terms.designation === designation &&
    terms.namespace === ns && terms.owner === b && terms.recipient === a && terms.conditions === data.conditions;
  await assert.rejects(submit(a, "activate", { designation, proof }));
  await submit(admin, "activate", { designation, proof });
  assert.equal((await claims.resolve("Studio","public")).current.owner, a);
  assert.equal((await authority.primary(b)).claim.event.actor, b);
  assert.equal(authority.sql("SELECT count(*) AS n FROM namespace_eras WHERE namespace=?", ns)[0].n, 2);
});

test("claim throttling charges only newly committed names and never becomes a holding quota", async t => {
  const { authority, claims, clock } = await fixture(t);
  const registry = new NamedClaims(authority, {
    normalize: claims.normalize, evidence: claims.evidence, bulkPolicy: { limit: 2, windowMs: 60000 },
  });
  const one = await registry.claim(b, "first");
  assert.equal((await registry.claim(b, "FIRST")).proof.id, one.proof.id);
  authority.sql(`CREATE TRIGGER fail_claim BEFORE INSERT ON namespace_spelling
    BEGIN SELECT RAISE(ABORT,'insert failed'); END`);
  await assert.rejects(registry.claim(b,"broken"), /insert failed/);
  authority.sql("DROP TRIGGER fail_claim");
  await registry.claim(b, "second");
  await assert.rejects(registry.claim(b,"third"), { code: "rate-limit" });
  clock.now += 60000;
  await registry.claim(b,"third");
  assert.equal(authority.sql("SELECT count(*) AS n FROM named_namespace_claims WHERE actor=?", b)[0].n, 3);
  assert.equal((await registry.resolve("first","public")).proof.id, one.proof.id);
});
