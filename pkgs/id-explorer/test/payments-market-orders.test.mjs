import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { isMarketOrder, MarketOrders } from "../src/payments/market-orders.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = value => commitment("market-test", value);
const unit = "credits";
const amount = "1001";
const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });

async function fixture(t, fulfilment = "instant-digital") {
  const db = catalogDb();
  t.after(() => db.close());
  const [operator, buyer, seller, outsider] = await Promise.all(Array.from({ length: 4 }, signer));
  const authority = new NamespaceAuthority(db);
  const { genesis, proof } = await authority.primary("u-" + seller.id);
  const state = { now: Date.now(), fees: { bps: 275, flat: "5" }, active: true, authorize: () => true };
  const at = state.now, now = () => state.now;
  const registry = new CurrencyRegistry(db, { namespace: id("platform"), operator: operator.id, platform: unit,
    treasury: () => null, now });
  const register = { namespace: id("platform"), unit, kind: "platform", world: null, issuer: operator.id,
    label: "Credits", transferable: true, platform_functions: true, revocation: "operator", accepts: [unit],
    provisional_policy: null, rate_type: "fixed", at };
  await registry.register({ ...await signed(operator, "currency-registration", register), issuerSignature: null });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const thing = graphRecord({ schema: "test.gear/v1", title: "Boots" });
  const market = new MarketListings(db, { authority, registry, now, ceiling: () => "public",
    readable: key => ({ ...[terms, thing].find(object => object.id === key), classification: "public" }) });
  const valid_until = at + 100_000;
  const listing = await market.publish(await signed(seller, "market-listing", {
    namespace: genesis.id, era: proof.id, seller: seller.id, title: "Boots", objects: [thing.id], good: null,
    terms: terms.id, fulfilment, purpose: "gear", classification: "public", unit, amount,
    nonce: "listing", at, valid_until,
  }));
  async function offer(actor = seller, nonce = "offer", direct = false) {
    const item = direct ? { listing: null, era: proof.id, good: "boots", terms: terms.id,
      purpose: "other", classification: "public" } : { listing: listing.id };
    return market.offer(await signed(actor, "market-offer", { ...item, namespace: genesis.id,
      seller: seller.id, buyer: buyer.id, actor: actor.id, unit, amount, nonce, at, valid_until }));
  }
  const trust = { operator: operator.id, now, fees: () => state.fees, active: order => state.active && market.active(order),
    authorize: (order, event) => state.authorize(order, event) };
  const restart = () => new MarketOrders(db, trust);
  const orders = restart();
  const accept = (offer, actor = buyer, nonce = "accept", fees = state.fees) =>
    signed(actor, "market-accept", { offer: offer.id, actor: actor.id, nonce, at: now(), fees: { ...fees } });
  const commit = (order, action, actor = operator, evidence = id(action), time = now()) =>
    signed(actor, "market-order", { order: order.id, previous: order.head, actor: actor.id, action, evidence, at: time });
  async function open() {
    const selected = await offer();
    return orders.open(selected, await accept(selected));
  }
  return { at, db, state, market, orders, offer, accept, commit, open, restart, buyer, seller, operator, outsider,
    listing, thing, terms, valid_until };
}

test("#32539 acceptance in either direction preserves the exact pricing and unique order after restart", async t => {
  const { state, market, orders, offer, accept, restart, buyer, seller, outsider, listing, thing, terms } = await fixture(t);
  const ask = await offer();
  await assert.rejects(orders.open(ask, await accept(ask, seller)));
  await assert.rejects(orders.open(ask, await accept(ask, outsider)));
  await assert.rejects(orders.open(ask, await accept(ask, buyer, "bad", { bps: 0, flat: "0" })));
  const ack = await accept(ask);
  const [first, retry] = await Promise.all([orders.open(ask, ack), restart().open(ask, ack)]);
  assert.deepEqual(first, retry);
  assert.equal(first.state, "open");
  assert.equal(first.id, first.head);
  assert.equal(first.amount, amount);
  assert.equal(first.fee, "32");
  assert.equal(first.listing_id, listing.id);
  assert.equal(first.terms, terms.id);
  assert.deepEqual(first.objects, [thing.id]);
  assert.ok(isMarketOrder(first));
  assert.equal(isMarketOrder(structuredClone(first)), false);
  assert.equal(orders.current({ ...first }), false);
  assert.throws(() => { first.fees.bps = 0; });
  assert.throws(() => first.objects.pop());
  state.fees = { bps: 0, flat: "0" };
  const restored = restart();
  assert.deepEqual(await restored.open(await market.resolveOffer(ask.id), ack), first);
  assert.deepEqual(restored.byOffer(ask.id), first);
  await assert.rejects(orders.open(ask, await accept(ask, buyer, "new")));
  const bid = await offer(buyer, "bid");
  const second = await orders.open(bid, await accept(bid, seller, "accepted"));
  assert.equal(second.fee, "0");
  assert.equal(second.seller, seller.id);
  assert.equal(second.buyer, buyer.id);
  assert.notEqual(second.id, first.id);
  const direct = await offer(buyer, "direct", true);
  const third = await orders.open(direct, await accept(direct, seller, "off-graph"));
  assert.equal(third.listing, null);
  assert.equal(third.listing_id, direct.id);
  assert.equal(third.fulfilment, "off-graph");
  assert.deepEqual(third.objects, []);
  assert.equal(third.good, "boots");
  assert.ok(await restored.verify(third.id));
  const other = await offer(seller, "other");
  await assert.rejects(orders.open(other, await accept(other)), /nonce-conflict/);
});

test("#32539 signed instant order events pin the full transaction, delivery and settlement chain", async t => {
  const { db, orders, open, state, commit, operator, outsider, buyer, seller, restart } = await fixture(t);
  const first = await open();
  assert.ok(orders.canFund(first));
  const tx = id("transaction");
  const funded = await commit(first, "fund", operator, tx);
  await assert.rejects(orders.commit(await commit(first, "deliver", seller)));
  await assert.rejects(orders.commit(await commit(first, "fund", outsider, tx)));
  await assert.rejects(orders.commit({ ...funded, record: { ...funded.record, evidence: id("forged") } }));
  state.authorize = (order, event) => event.action !== "fund" ||
    (order.amount === amount && order.fee === "32" && event.evidence === tx);
  await assert.rejects(orders.commit(await commit(first, "fund", buyer, id("partial"))));
  const paid = await orders.commit(funded);
  assert.equal(paid.state, "funded");
  assert.equal(paid.funding, tx);
  assert.equal(orders.current(first), false);
  assert.equal(orders.canFund(paid), false);
  await assert.rejects(orders.commit(await commit(first, "cancel", seller)), /stale-market-order/);
  await assert.rejects(orders.commit(await commit(paid, "cancel", buyer)));
  await assert.rejects(orders.commit(await commit(paid, "deliver", buyer)));
  const delivered = await orders.commit(await commit(paid, "deliver", seller));
  await assert.rejects(orders.commit(await commit(delivered, "complete", buyer, id("different"))));
  const complete = await orders.commit(await commit(delivered, "complete", operator, tx));
  assert.equal(complete.settlement, complete.funding);
  assert.equal(complete.delivery, id("deliver"));
  assert.deepEqual(await restart().commit(funded), complete);
  const page = orders.history(first.id, 0, 1);
  const events = [...page, ...orders.history(first.id, page.at(-1).seq)];
  let previous = first.id;
  for (const { id, record, signature } of events) {
    assert.ok(await verifies(record.actor, signature, "market-order", record));
    assert.equal(record.previous, previous);
    const graph = orders.provenance(id);
    assert.equal(graph.file.hash, digest(graph.bytes));
    assert.equal(id, descriptor(graph.file));
    previous = id;
  }
  assert.equal(events.length, 3);
  assert.equal(previous, complete.head);
  const disputed = await orders.commit(await commit(complete, "dispute", buyer));
  await assert.rejects(orders.commit(await commit(disputed, "refund", seller)));
  const dismissed = await orders.commit(await commit(disputed, "dismiss", operator));
  assert.equal(dismissed.state, "completed");
  assert.ok(await restart().verify(first.id));
  assert.throws(() => db.sql.exec("DELETE FROM market_orders"));
  assert.throws(() => db.sql.exec("UPDATE market_order_events SET data='{}'"));
});

test("#32539 expired or withdrawn offers block fresh payment, a verified prior posting still recovers", async t => {
  const { orders, buyer, seller, operator, at, valid_until, state, offer, accept, commit, market } = await fixture(t);
  const posted = await offer();
  const open = await orders.open(posted, await accept(posted));
  const pending = await offer(seller, "pending");
  const ack = await accept(pending, buyer, "pending");
  const revoked = await offer(buyer, "withdrawn");
  const signedBefore = await accept(revoked, seller, "withdrawn");
  await market.revoke(await signed(buyer, "market-revoke", { target: revoked.id, actor: buyer.id,
    nonce: "withdraw", at }));
  await assert.rejects(orders.open(revoked, signedBefore));
  assert.ok(orders.canFund(open));
  state.now = valid_until;
  await assert.rejects(orders.open(pending, ack));
  assert.equal(orders.canFund(open), false);
  const late = await commit(open, "fund", operator, id("late"), valid_until);
  await assert.rejects(orders.commit(late));
  const evidence = id("settled");
  state.authorize = (_, event) => event.action === "fund" && event.at === at && event.evidence === evidence;
  await assert.rejects(orders.commit(await commit(open, "cancel", buyer)));
  await assert.rejects(orders.commit(await commit(open, "fund", operator, evidence, at + 1)));
  const paid = await orders.commit(await commit(open, "fund", operator, evidence, at));
  assert.equal(paid.funding, evidence);
  assert.ok(await orders.verify(open.id));
});

test("#32539 competing cancellation and funding cannot fork an order or reuse another funding receipt", async t => {
  const { orders, open, buyer, operator, seller, restart, offer, accept, commit, state } = await fixture(t);
  const first = await open();
  const [cancel, fund] = await Promise.all([commit(first, "cancel", seller), commit(first, "fund", operator)]);
  const race = await Promise.allSettled([orders.commit(cancel), restart().commit(fund)]);
  assert.equal(race.filter(result => result.status === "fulfilled").length, 1);
  const terminal = orders.head(first.id);
  assert.ok(["cancelled", "funded"].includes(terminal.state));
  assert.equal(orders.history(first.id).length, 1);
  assert.equal(orders.canFund(terminal), false);
  const selected = await offer(seller, "another");
  const next = await orders.open(selected, await accept(selected, buyer, "another"));
  const tx = id("another");
  const evidence = await commit(next, "fund", operator, tx);
  state.authorize = async () => true;
  await assert.rejects(orders.commit(evidence));
  state.authorize = () => true;
  const paid = await orders.commit(evidence);
  assert.equal(paid.funding, tx);
  const third = await offer(seller, "third");
  const collision = await orders.open(third, await accept(third, buyer, "third"));
  await assert.rejects(orders.commit(await commit(collision, "fund", operator, tx)));
  assert.equal(orders.head(collision.id).state, "open");
});

test("#32539 escrow branches guard voluntary refund, case hold and operator decision evidence", async t => {
  const { orders, open, offer, accept, seller, buyer, operator, commit } = await fixture(t, "digital-on-delivery");
  const first = await open();
  const held = await orders.commit(await commit(first, "fund", operator, id("hold")));
  await assert.rejects(orders.commit(await commit(held, "refund", buyer)));
  const refunded = await orders.commit(await commit(held, "refund", seller, id("return")));
  assert.equal(refunded.state, "refunded");
  assert.equal(refunded.refund, id("return"));
  const next = await offer(buyer, "bid");
  const agreed = await orders.open(next, await accept(next, seller));
  const payment = await orders.commit(await commit(agreed, "fund", buyer, id("escrow")));
  const disputed = await orders.commit(await commit(payment, "dispute", seller));
  assert.equal(disputed.dispute, id("dispute"));
  await assert.rejects(orders.commit(await commit(disputed, "complete", buyer)));
  await assert.rejects(orders.commit(await commit(disputed, "deliver", seller)));
  const resolved = await orders.commit(await commit(disputed, "refund", operator, id("decision-refund")));
  assert.equal(resolved.state, "refunded");
  assert.equal(resolved.dispute, disputed.dispute);
  assert.ok(await orders.verify(resolved.id));
});
