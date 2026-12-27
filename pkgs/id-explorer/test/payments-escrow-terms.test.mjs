import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { EscrowEvidence } from "../src/payments/escrow-evidence.mjs";
import { escrowFundable, escrowResolution, escrowTermsObject, isEscrowTerms,
  verifyEscrowTerms } from "../src/payments/escrow-terms.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = value => commitment("terms-test", value);
const day = 86_400_000, unit = "credits", amount = "10";
const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });

async function fixture(t, options = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const [operator, buyer, seller, witness] = await Promise.all(Array.from({ length: 4 }, signer));
  const authority = new NamespaceAuthority(db);
  const { genesis, proof } = await authority.primary("u-" + seller.id);
  const at = Date.now(), state = { now: at, done: new Set() }, now = () => state.now;
  const registry = new CurrencyRegistry(db, { namespace: id("registry"), operator: operator.id, platform: unit,
    treasury: () => null, now });
  const register = { namespace: id("registry"), unit, kind: "platform", world: null, issuer: operator.id,
    label: "Credits", transferable: true, platform_functions: true, revocation: "operator", accepts: [unit],
    provisional_policy: null, rate_type: "fixed", at };
  await registry.register({ ...await signed(operator, "currency-registration", register), issuerSignature: null });
  const record = { buyer: options.publicListing ? null : buyer.id, seller: seller.id, unit, amount,
    deliver_by: at + 5 * day, expires: at + (options.days ?? 40) * day, on_expiry: options.expiry ?? "refund",
    confirmation_ms: options.window ?? 30 * day, milestones: options.parts ?? [{ name: "item", amount }] };
  const pair = { record, sellerSignature: await sign(seller.key, "escrow-terms", record),
    buyerSignature: record.buyer && await sign(options.forge ? seller.key : buyer.key, "escrow-terms", record) };
  const graph = escrowTermsObject(pair), thing = graphRecord({ schema: "test.gear/v1", title: "Boots" });
  const market = new MarketListings(db, { authority, registry, now, ceiling: () => "public",
    readable: key => ({ ...[graph, thing].find(object => object.id === key), classification: "public" }) });
  const valid_until = at + day;
  const listing = await market.publish(await signed(seller, "market-listing", {
    namespace: genesis.id, era: proof.id, seller: seller.id, title: "Boots", objects: [thing.id], good: null,
    terms: graph.id, fulfilment: options.fulfilment ?? "digital-on-delivery", purpose: "gear",
    classification: "public", unit, amount, nonce: "listing", at, valid_until,
  }));
  const offer = await market.offer(await signed(seller, "market-offer", { listing: listing.id,
    namespace: genesis.id, seller: seller.id, buyer: buyer.id, actor: seller.id, unit, amount,
    nonce: "offer", at, valid_until }));
  const fees = { flat: "0", bps: 0 };
  const orders = new MarketOrders(db, { operator: operator.id, now, fees: () => fees,
    active: order => market.active(order), authorize: () => true });
  const order = await orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "accept", at, fees }));
  const trust = { registry, confirmationMs: name => name === unit && record.confirmation_ms };
  const terms = await verifyEscrowTerms(order, pair, trust);
  const evidence = new EscrowEvidence(db, { terms: key => key === order.id && terms,
    open: (_, name) => !state.done.has(name), verify: () => true, authority: witness.id, now,
    sign: (domain, body) => sign(witness.key, domain, body) });
  const snapshot = () => evidence.snapshot(order.id);
  let nonce = 0;
  async function commit(actor, action, milestone, proof, extra = {}) {
    return evidence.commit(await signed(actor, "escrow-evidence", { agreement: terms.id, order: order.id,
      milestone, actor: actor.id, action, proof, previous: snapshot().head, nonce: "e" + ++nonce, at: now(), ...extra }));
  }
  const run = (remaining = amount, settled = []) =>
    escrowResolution(terms, { now: now(), remaining, settled, snapshot: snapshot() });
  return { at, state, order, terms, pair, trust, buyer, seller, operator, commit, snapshot, run };
}

test("#32540 the signed condition graph binds buyer, price, named principal, default and unit window", async t => {
  const { at, order, terms, pair, trust } = await fixture(t);
  assert.ok(isEscrowTerms(terms) && Object.isFrozen(terms.milestones[0]));
  assert.equal(isEscrowTerms(structuredClone(terms)), false);
  assert.equal(terms.terms, escrowTermsObject(pair).id);
  assert.equal(terms.id, commitment("escrow-agreement", { order: order.id, terms: order.terms }));
  assert.equal(terms.hold_id, "escrow-" + terms.id.split(".").at(-1));
  assert.ok(escrowFundable(terms, at));
  assert.equal(escrowFundable(terms, at - 1), false);
  assert.equal(escrowFundable(terms, order.valid_until), false);
  await assert.rejects(verifyEscrowTerms({ ...order }, pair, trust));
  await assert.rejects(verifyEscrowTerms(order, pair, { ...trust, confirmationMs: () => day }));
  const edit = values => ({ ...pair, record: { ...pair.record, ...values } });
  await assert.rejects(verifyEscrowTerms(order, edit({ expires: at + day }), trust));
  for (const patch of [{ on_expiry: null }, { on_expiry: "fees" }, { milestones: [] },
    { milestones: [{ name: "half", amount: "5" }] },
    { milestones: [{ name: "half", amount: "5" }, { name: "half", amount: "5" }] },
    { deliver_by: Number.MAX_SAFE_INTEGER }, { extra: true }]) {
    assert.throws(() => escrowTermsObject(edit(patch)));
  }
  await assert.rejects(fixture(t, { forge: true }), /invalid-escrow-terms/);
  await assert.rejects(fixture(t, { window: day }), /invalid-escrow-terms/);
  await assert.rejects(fixture(t, { fulfilment: "instant-digital" }), /invalid-escrow-terms/);
  const open = await fixture(t, { publicListing: true });
  assert.equal(open.pair.buyerSignature, null);
  assert.equal(open.terms.buyer, open.buyer.id);
});

test("#32540 signed confirmation references delivery and seller can still refund before posting", async t => {
  const { run, state, terms, commit, buyer, seller, snapshot } = await fixture(t);
  const delivered = await commit(seller, "deliver", "item", id("entitlement"));
  assert.deepEqual(run(), []);
  const confirmed = await commit(buyer, "confirm", "item", delivered.id);
  const stale = snapshot();
  assert.deepEqual(run(), [{ kind: "release", amount, milestone: "item",
    reason: "confirmation", evidence: confirmed.id }]);
  const waived = await commit(seller, "refund", "item", null);
  for (const invalid of [stale, { ...snapshot() }]) {
    assert.throws(() => escrowResolution(terms, { now: state.now, remaining: amount, settled: [], snapshot: invalid }));
  }
  assert.deepEqual(run(), [{ kind: "refund", amount, milestone: "item", reason: "voluntary", evidence: waived.id }]);
});

test("#32540 release timeout uses 30 days from recorded delivery, never listing or polling time", async t => {
  const { state, run, commit, seller, terms } = await fixture(t);
  state.now += day;
  const delivery = await commit(seller, "deliver", "item", id("grant"));
  state.now += 30 * day - 1;
  assert.deepEqual(run(), []);
  state.now++;
  const due = run();
  assert.deepEqual(due, [{ kind: "release", amount, milestone: "item", reason: "timeout", evidence: delivery.id }]);
  state.now = terms.expires + day;
  assert.deepEqual(run(), due);
  assert.deepEqual(run("0", due), []);
});

test("#32540 first deadline governs no delivery and both signed outer defaults", async t => {
  const late = await fixture(t, { expiry: "release" });
  late.state.now = late.terms.deliver_by - 1;
  assert.deepEqual(late.run(), []);
  late.state.now = late.terms.expires + 1;
  assert.deepEqual(late.run(), [{ kind: "refund", amount, milestone: "item",
    evidence: late.terms.id, reason: "non-delivery" }]);
  for (const expiry of ["refund", "release"]) {
    const { state, terms, run } = await fixture(t, { days: 3, expiry });
    state.now = terms.expires;
    assert.deepEqual(run(), [{ kind: expiry, amount, milestone: "item", evidence: terms.id, reason: "expiry" }]);
  }
});

test("#32540 completed milestone survives dispute and signed split resumes after expiry without double release", async t => {
  const parts = [{ name: "first", amount: "3" }, { name: "second", amount: "7" }];
  const { run, state, terms, commit, seller, operator } = await fixture(t, { parts });
  const delivered = await commit(seller, "deliver", "first", id("grant"));
  const paid = run();
  assert.deepEqual(paid, [{ kind: "release", amount: "3", milestone: "first", reason: "delivery", evidence: delivered.id }]);
  const settled = [{ ...paid[0], tx_id: id("posted") }];
  state.done.add("first");
  assert.deepEqual(run("7", settled), []);
  assert.throws(() => run("6", settled));
  assert.throws(() => run("7", [{ ...settled[0], milestone: "second" }]));
  await commit(operator, "dispute", null, id("case"));
  state.now = terms.expires + 1;
  assert.deepEqual(run("7", settled), []);
  await commit(operator, "decide", null, id("ruling"), { release: "2", refund: "5" });
  const result = run("7", settled);
  assert.deepEqual(result, [
    { kind: "release", amount: "2", milestone: "second", reason: "decision", evidence: id("ruling") },
    { kind: "refund", amount: "5", milestone: "second", reason: "decision", evidence: id("ruling") },
  ]);
  assert.throws(() => run("2", [...settled, result[1]]));
  assert.deepEqual(run("5", [...settled, result[0]]), result.slice(1));
  assert.deepEqual(run("0", [...settled, ...result]), []);
});

test("#32540 late poll posts earlier milestone delivery before the fee-exempt outer default", async t => {
  const parts = [{ name: "first", amount: "9" }, { name: "second", amount: "1" }];
  const { run, state, terms, commit, seller } = await fixture(t, { parts, days: 3, expiry: "release" });
  const early = await commit(seller, "deliver", "second", id("partial"));
  state.now = terms.expires + 1;
  const due = run();
  assert.deepEqual(due, [
    { kind: "release", amount: "1", milestone: "second", reason: "delivery", evidence: early.id },
    { kind: "release", amount: "9", milestone: "first", reason: "expiry", evidence: terms.id },
  ]);
  assert.deepEqual(run("9", [due[0]]), due.slice(1));
});

test("#32540 equal allocations cannot be swapped under the operator's signed case", async t => {
  const parts = [{ name: "left", amount: "5" }, { name: "right", amount: "5" }];
  const { run, state, commit, seller, operator } = await fixture(t, { parts });
  await commit(seller, "deliver", "left", id("left"));
  await commit(seller, "deliver", "right", id("right"));
  const [left, right] = run();
  state.done.add("left");
  await commit(operator, "dispute", null, id("stay"));
  await commit(operator, "decide", null, id("refund"), { release: "0", refund: "5" });
  assert.throws(() => run("5", [right]));
  assert.deepEqual(run("5", [left]), [
    { kind: "refund", amount: "5", milestone: "right", reason: "decision", evidence: id("refund") },
  ]);
});
