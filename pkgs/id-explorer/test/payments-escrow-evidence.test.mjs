import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { EscrowEvidence, isEscrowEvidence } from "../src/payments/escrow-evidence.mjs";
import { escrowResolution, escrowTermsObject, verifyEscrowTerms } from "../src/payments/escrow-terms.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const unit = "credits", amount = "100", confirmation_ms = 30 * 86_400_000;
const fees = { bps: 0, flat: "0" };
const signed = async (key, domain, record) => ({ record, signature: await sign(key.key, domain, record) });

async function fixture(t, split = false) {
  const db = catalogDb();
  t.after(() => db.close());
  const [authority, operator, buyer, seller, outsider] = await Promise.all(Array.from({ length: 5 }, signer));
  const names = new NamespaceAuthority(db);
  const { genesis, proof } = await names.primary("u-" + seller.id);
  const at = Date.now(), valid_until = at + 1000;
  const state = { time: at, closed: new Set(), verified: new Map() };
  const now = () => state.time;
  const namespace = commitment("namespace", operator.id);
  const registry = new CurrencyRegistry(db, { namespace, operator: operator.id, platform: unit,
    treasury: () => null, now });
  const registration = { namespace, unit, kind: "platform", issuer: operator.id, world: null, at,
    label: "Credits", platform_functions: true, transferable: true, revocation: "operator", accepts: [unit],
    provisional_policy: null, rate_type: "fixed" };
  await registry.register({ ...await signed(operator, "currency-registration", registration), issuerSignature: null });
  const record = { buyer: buyer.id, seller: seller.id, unit, amount, confirmation_ms, deliver_by: at + 5000,
    expires: at + 2 * confirmation_ms, on_expiry: "refund",
    milestones: split ? [{ name: "first", amount: "40" }, { name: "last", amount: "60" }] : [{ name: "first", amount }] };
  const conditions = { record, sellerSignature: await sign(seller.key, "escrow-terms", record),
    buyerSignature: await sign(buyer.key, "escrow-terms", record) };
  const termsObject = escrowTermsObject(conditions);
  const content = graphRecord({ schema: "test.asset/v1", name: "score" });
  const catalog = new MarketListings(db, { authority: names, registry, now, ceiling: () => "public",
    readable: id => ({ ...[termsObject, content].find(obj => obj.id === id), classification: "public" }) });
  const fields = { namespace: genesis.id, seller: seller.id, amount, unit, at, valid_until };
  const listing = await catalog.publish(await signed(seller, "market-listing", { ...fields, era: proof.id,
    title: "Score", objects: [content.id], good: null, terms: termsObject.id, fulfilment: "digital-on-delivery",
    purpose: "other", classification: "public", nonce: "listing" }));
  const orders = new MarketOrders(db, { operator: operator.id, fees: () => fees, now,
    active: order => catalog.active(order), authorize: () => true });
  const agreements = new Map();
  async function contract(nonce) {
    const offer = await catalog.offer(await signed(seller, "market-offer", { ...fields,
      actor: seller.id, buyer: buyer.id, listing: listing.id, nonce }));
    const order = await orders.open(offer, await signed(buyer, "market-accept",
      { offer: offer.id, actor: buyer.id, at, nonce, fees }));
    const terms = await verifyEscrowTerms(order, conditions, { registry, confirmationMs: () => confirmation_ms });
    agreements.set(order.id, terms);
    return terms;
  }
  const terms = await contract("sale");
  const options = { terms: id => agreements.get(id), operator: operator.id, authority: authority.id, now,
    open: (agreement, milestone) => !state.closed.has(milestone),
    verify: (agreement, action) => {
      const proof = state.verified.get(action.proof);
      return proof?.order === agreement.order && proof.action === action.action && proof.milestone === action.milestone;
    },
    sign: async (domain, body) => {
      state.duringSign?.();
      return sign(authority.key, domain, body);
    } };
  const restart = () => new EscrowEvidence(db, options);
  const journal = restart();
  const snap = () => journal.snapshot(terms.order);
  let i = 0;
  const event = (action, key, proof, patch = {}) => signed(key, "escrow-evidence", {
    order: terms.order, agreement: terms.id, previous: snap().head, actor: key.id, action, at: now(),
    milestone: ["dispute", "decide"].includes(action) ? null : "first", nonce: "n-" + (++i), proof, ...patch });
  async function attest(action, milestone = "first", agreement = terms) {
    const evidence = { order: agreement.order, buyer: buyer.id, object: content.id, action, milestone, at: now() };
    const claim = await signed(operator, "delivery-test", evidence);
    const object = graphRecord({ schema: "test.graph-transfer/v1", ...claim });
    assert.ok(await verifies(operator.id, claim.signature, "delivery-test", evidence));
    state.verified.set(object.id, evidence);
    return object.id;
  }
  return { at, now, state, db, authority, buyer, seller, operator, outsider, terms, contract,
    event, journal, restart, snap, attest };
}

test("#32540 only verified delivery starts the window and only the funder can confirm the exact event", async t => {
  const { at, state, db, authority, buyer, seller, outsider, terms, event, journal, restart, snap, attest } = await fixture(t);
  const empty = snap();
  assert.ok(isEscrowEvidence(empty));
  assert.equal(isEscrowEvidence({ ...empty }), false);
  assert.equal(empty.head, null);
  await assert.rejects(journal.commit(await event("deliver", seller, commitment("unknown", 1))));
  const proof = await attest("deliver");
  await assert.rejects(journal.commit(await event("deliver", outsider, proof)));
  const proposal = await event("deliver", seller, proof);
  state.time += 100;
  const [sent, retry] = await Promise.all([journal.commit(proposal), restart().commit(proposal)]);
  assert.deepEqual(sent, retry);
  assert.equal(isEscrowEvidence(empty), false);
  assert.equal(sent.at, at + 100);
  assert.equal(sent.record.at, at);
  const graph = restart().object(sent.id);
  assert.equal(descriptor(graph.file), sent.id);
  assert.equal(digest(graph.bytes), graph.file.hash);
  const { schema, attestation, ...stamp } = JSON.parse(new TextDecoder().decode(graph.bytes));
  assert.equal(schema, "id.escrow-evidence/v1");
  assert.ok(await verifies(authority.id, attestation, "escrow-attestation", stamp));
  const resolve = now => escrowResolution(terms, { snapshot: snap(), settled: [], remaining: amount, now });
  assert.deepEqual(resolve(at + confirmation_ms), []);
  assert.equal(resolve(sent.at + confirmation_ms)[0].reason, "timeout");
  await assert.rejects(journal.commit(await event("confirm", seller, sent.id)));
  await assert.rejects(journal.commit(await event("confirm", buyer, proof)));
  await assert.rejects(journal.commit(await event("confirm", buyer, sent.id, { previous: null })));
  const ack = await journal.commit(await event("confirm", buyer, sent.id));
  assert.equal(resolve(state.time)[0].evidence, ack.id);
  assert.throws(() => { snap().confirmation[0].at = 1; });
  const waived = await journal.commit(await event("refund", seller, null));
  assert.equal(resolve(state.time)[0].evidence, waived.id);
  assert.equal(resolve(state.time)[0].kind, "refund");
  assert.deepEqual(restart().history(terms.order, 1, 1), [ack]);
  assert.ok(await restart().verify(terms.order));
  assert.throws(() => db.sql.exec("UPDATE escrow_evidence SET data='{}'"));
  assert.throws(() => db.sql.exec("DELETE FROM escrow_evidence"));
});

test("#32540 dispute lock protects every remaining milestone and a final adjudication conserves the held amount", async t => {
  const { operator, seller, buyer, state, terms, event, journal, restart, snap, attest } = await fixture(t, true);
  const sent = await journal.commit(await event("deliver", seller, await attest("deliver")));
  const settled = escrowResolution(terms, { now: state.time, snapshot: snap(), settled: [], remaining: amount });
  assert.equal(settled[0].evidence, sent.id);
  state.closed.add("first");
  await assert.rejects(journal.commit(await event("refund", seller, null)));
  const caseId = await attest("dispute", null);
  await assert.rejects(journal.commit(await event("dispute", buyer, caseId)));
  await journal.commit(await event("dispute", operator, caseId));
  const locked = snap();
  assert.equal(locked.dispute, caseId);
  assert.ok(locked.disputed);
  state.time = terms.expires + 1;
  assert.deepEqual(escrowResolution(terms, { now: state.time, snapshot: locked, settled, remaining: "60" }), []);
  await assert.rejects(journal.commit(await event("refund", seller, null, { milestone: "last" })));
  const proof = await attest("decide", null);
  const split = { release: "13", refund: "47" };
  await assert.rejects(journal.commit(await event("decide", operator, proof, { ...split, refund: "87" })));
  await assert.rejects(journal.commit(await event("decide", seller, proof, split)));
  const disposition = await journal.commit(await event("decide", operator, proof, split));
  assert.deepEqual(disposition.held, ["last"]);
  assert.equal(isEscrowEvidence(locked), false);
  const snapshot = restart().snapshot(terms.order);
  assert.equal(snapshot.decision.case_id, caseId);
  assert.equal(snapshot.disputed, false);
  const due = escrowResolution(terms, { now: state.time, snapshot, settled, remaining: "60" });
  assert.deepEqual(due.map(row => [row.kind, row.amount, row.evidence]),
    [["release", "13", proof], ["refund", "47", proof]]);
  await assert.rejects(journal.commit(await event("decide", operator, proof, split)));
  assert.ok(await restart().verify(terms.order));
});

test("#32540 one terms graph can back independent orders, while delay, proof withdrawal and closed holds fail", async t => {
  const { at, state, terms, seller, event, journal, contract, snap, attest } = await fixture(t);
  const second = await contract("second");
  assert.equal(second.terms, terms.terms);
  assert.notEqual(second.id, terms.id);
  const first = await event("deliver", seller, await attest("deliver"));
  await assert.rejects(journal.commit(await event("deliver", seller, first.record.proof, {
    order: second.order, agreement: second.id })));
  const alternate = await event("deliver", seller, await attest("deliver", "first", second), {
    order: second.order, agreement: second.id, nonce: first.record.nonce });
  await journal.commit(alternate);
  assert.equal(snap().head, null);
  state.duringSign = () => state.closed.add("first");
  await assert.rejects(journal.commit(first));
  state.closed.clear();
  state.duringSign = () => { state.time = terms.deliver_by; };
  await assert.rejects(journal.commit(first));
  state.time = at;
  state.duringSign = () => state.verified.delete(first.record.proof);
  await assert.rejects(journal.commit(first));
  assert.equal(snap().head, null);
  assert.equal(journal.history(second.order).length, 1);
});
