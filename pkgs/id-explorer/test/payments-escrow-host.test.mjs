import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { EscrowDelivery } from "../src/payments/escrow-delivery.mjs";
import { escrowTermsObject } from "../src/payments/escrow-terms.mjs";
import { marketEscrow } from "../src/payments/market-escrow.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const window = 30 * 86_400_000;
const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });

async function fixture(t, { split = false, expiry = 2 * window, fallback = "refund" } = {}) {
  const at = Date.now(), amount = "20", fees = { bps: 1000, flat: "1" };
  let now = at;
  t.mock.method(Date, "now", () => now);
  const { buyer, owner, ledger, currency, host, begin, state, env, names, registry, object, resolve,
    policy, actors, catalog } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  state.status = "Approved";
  assert.equal((await host.service.returned(purchase_id, buyer.id)).status, "issued");
  const unit = ledger.unit;
  const { genesis, proof } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const item = graphRecord({ schema: "test.gear/v1" });
  const conditions = { buyer: buyer.id, seller: owner.id, unit, amount, confirmation_ms: window,
    deliver_by: at + 1000, expires: at + expiry, on_expiry: fallback,
    milestones: split ? [{ name: "first", amount: "14" }, { name: "last", amount: "6" }] : [{ name: "first", amount }] };
  const authorization = { record: conditions, sellerSignature: await sign(owner.key, "escrow-terms", conditions),
    buyerSignature: await sign(buyer.key, "escrow-terms", conditions) };
  const terms = escrowTermsObject(authorization);
  const readable = id => ({ ...[item, terms].find(entry => entry.id === id), classification: "public" });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public", readable,
    provisional: () => policy, commerce: record => record.purpose === "gear" && record.objects[0] === item.id });
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees };
  const prove = (domain, record) => sign(owner.key, domain, record);
  const accepted = new Set();
  const restart = () => {
    const options = { env, actor: name => actors.get(name), operator: owner.id, sign: prove };
    const market = marketHost(catalog, { ...options, active: order => listings.active(order),
      eligible: grant => grant.object === item.id });
    env.MARKET_ORDERS = market.orders;
    state.entitlements = market.grants.entitlements;
    const delivery = new EscrowDelivery(catalog, { orders: market.orders, authority: owner.id, sign: prove,
      readable, ceiling: () => "public", evidence: () => escrow.evidence });
    const escrow = marketEscrow(catalog, { ...options, market, confirmationMs: () => window, object, resolve,
      verify: (agreement, event) => event.action === "deliver" ?
        delivery.verify(agreement, event) : accepted.has(event.proof) });
    env.MARKET_ESCROW = escrow;
    return { market, escrow, delivery };
  };
  const { market, escrow, delivery } = restart();
  const fields = { namespace: genesis.id, seller: owner.id, unit, amount, at, valid_until: at + 300 };
  const listing = await listings.publish(await signed(owner, "market-listing", {
    ...fields, era: proof.id, title: "Gear", objects: [item.id], good: null, terms: terms.id,
    fulfilment: "digital-on-delivery", purpose: "gear", classification: "public", nonce: "gear" }));
  const offer = await listings.offer(await signed(owner, "market-offer", {
    ...fields, listing: listing.id, actor: owner.id, buyer: buyer.id, nonce: "sell" }));
  const order = await market.orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "agree", at, fees }));
  const id = order.id, contract = await escrow.attach(id, authorization);
  const intent = escrow.funding(id, "fund");
  const result = await escrow.settle(id, { nonce: "fund", signature: await sign(buyer.key, "intent", intent) });
  assert.equal(result.order.state, "funded");
  assert.equal(result.audit.pooled, amount);
  assert.equal(result.audit.open, 1);
  assert.equal((await ledger.account("escrow")).held, amount);
  assert.equal((await ledger.account(buyer.id)).available, "10");
  await assert.rejects(market.grants.issue(id));
  assert.equal((await host.history()).trace.plan(purchase_id).held[0].amount, amount);
  let index = 0;
  async function event(action, actor, proof, milestone = "first", extra = {}) {
    const record = { agreement: contract.id, order: id, actor: actor.id, action, proof, milestone,
      previous: escrow.evidence.snapshot(id).head, nonce: "event-" + ++index, at: now, ...extra };
    return escrow.evidence.commit(await signed(actor, "escrow-evidence", record));
  }
  async function deliver(milestone = "first") {
    const transfer = { agreement: contract.id, order: id, terms: order.terms, funding: result.order.funding,
      buyer: buyer.id, seller: owner.id, milestone, objects: order.objects, external: null,
      nonce: "transfer-" + milestone, at: now };
    const proof = await delivery.record(contract, await signed(owner, "escrow-transfer", transfer));
    return event("deliver", owner, proof, milestone);
  }
  return { market, escrow, contract, id, buyer, owner, event, deliver, restart, ledger, currency, state, host, purchase_id,
    item, accepted, authorization, advance: ms => { now += ms; } };
}

test("escrow: verified delivery and signed confirmation publish one receipt and a revocable graph grant", async t => {
  const { market, escrow, id, owner, buyer, deliver, event, ledger, state, host, item, purchase_id } = await fixture(t);
  await assert.rejects(event("deliver", owner, item.id));
  const delivered = await deliver();
  const pending = await escrow.settle(id);
  assert.equal(pending.order.state, "delivered");
  assert.equal(pending.audit.pooled, "20");
  await assert.rejects(event("confirm", buyer, item.id));
  await event("confirm", buyer, delivered.id);
  const result = await escrow.settle(id);
  assert.equal(result.order.state, "completed");
  assert.equal(result.audit.pooled, "0");
  assert.equal(result.proof.fee, "3");
  assert.equal((await ledger.account(owner.id)).available, "17");
  const [grant] = market.grants.ids(id);
  const use = { buyer: buyer.id, object: item.id, operation: "use" };
  assert.equal(await market.grants.authorize(grant, use), true);
  assert.equal((await host.history()).trace.plan(purchase_id).entitlements[0].id, grant);
  state.status = "Chargedback";
  assert.equal((await host.service.refresh(purchase_id)).status, "reversed");
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal(await market.grants.authorize(grant, use), false);
});

test("escrow: milestone releases debit only the remaining allocation and pin cumulative fees", async t => {
  const { escrow, deliver, market, ledger, id, host, purchase_id } = await fixture(t, { split: true });
  await deliver();
  const first = await escrow.settle(id);
  assert.equal(first.audit.pooled, "6");
  assert.equal(first.proof.fee, "2");
  assert.deepEqual(market.grants.ids(id), []);
  assert.equal((await ledger.account("fees")).available, "2");
  await deliver("last");
  const last = await escrow.settle(id);
  assert.equal(last.order.state, "completed");
  assert.equal(last.proof.released, "20");
  assert.equal(last.proof.fee, "3");
  assert.equal(last.audit.open, 0);
  assert.equal((await host.history()).trace.plan(purchase_id).entitlements.length, 1);
  assert.deepEqual((await escrow.settle(id)).proof, last.proof);
});

test("escrow: exact 30 day confirmation boundary survives a cold restart and the listing expiry", async t => {
  const { deliver, id, escrow, advance, restart, authorization } = await fixture(t);
  await deliver();
  advance(window - 1);
  assert.equal((await escrow.settle(id)).audit.pooled, "20");
  const cold = restart();
  await cold.escrow.attach(id, authorization);
  advance(1);
  const result = await cold.escrow.settle(id);
  assert.equal(result.order.state, "completed");
  assert.equal(result.proof.entries.at(-1).reason, "timeout");
});

for (const scenario of ["voluntary", "non-delivery", "expiry", "late split"]) {
  test("escrow: " + scenario + " disposition is conserved and expiry cannot generate fees", async t => {
    const expire = ["expiry", "late split"].includes(scenario);
    const { owner, buyer, id, escrow, ledger, advance, market, event, deliver } =
      await fixture(t, expire ? { expiry: 500, fallback: "release", split: scenario === "late split" } : {});
    if (scenario === "voluntary") await event("refund", owner, null);
    if (scenario === "late split") await deliver("last");
    advance(expire ? 500 : 1000);
    const result = await escrow.settle(id);
    assert.equal(result.order.state, expire ? "completed" : "refunded");
    assert.equal(result.audit.pooled, "0");
    assert.equal(result.proof.fee, scenario === "late split" ? "1" : "0");
    assert.equal((await ledger.account(buyer.id)).available, expire ? "10" : "30");
    assert.deepEqual(market.grants.ids(id), []);
  });
}

test("escrow: dispute stays the balance past expiry then releases and refunds the recorded split", async t => {
  const { owner, buyer, escrow, event, accepted, id, advance, ledger } = await fixture(t);
  const proof = commitment("case", id), decision = commitment("decision", id);
  await assert.rejects(event("dispute", owner, proof, null));
  accepted.add(proof);
  await event("dispute", owner, proof, null);
  advance(3 * window);
  assert.equal((await escrow.settle(id)).proof.remaining, "20");
  accepted.add(decision);
  await event("decide", owner, decision, null, { release: "8", refund: "12" });
  const result = await escrow.settle(id);
  assert.equal(result.proof.refunded, "12");
  assert.equal(result.proof.released, "8");
  assert.equal(result.audit.pooled, "0");
  assert.equal((await ledger.account(buyer.id)).available, "22");
  assert.equal((await ledger.account(owner.id)).available, "7");
});
