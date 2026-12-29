import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { entitlementRevocation, verifyEntitlementRevocation } from "../src/payments/entitlement-revocations.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { marketIntent } from "../src/payments/market-payment.mjs";
import { sign } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

async function fixture(t, amount = "10", fees = { bps: 1000, flat: "1" }) {
  const { buyer, owner, ledger, currency, host, begin, state, env, authority, names, registry,
    policy, actors, catalog } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  state.status = "Approved";
  assert.equal((await host.service.returned(purchase_id, buyer.id)).status, "issued");
  const unit = ledger.unit;
  const { genesis, proof } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const object = graphRecord({ schema: "test.gear/v1" });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public",
    readable: id => ({ ...[object, terms].find(item => item.id === id), classification: "public" }),
    provisional: () => policy, commerce: record => record.purpose === "gear" && record.objects[0] === object.id });
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees };
  const restart = () => {
    const market = marketHost(catalog, { env, actor: name => actors.get(name), operator: owner.id,
      sign: (domain, record) => sign(owner.key, domain, record), active: order => listings.active(order),
      eligible: grant => grant.object === object.id && !state.hidden });
    env.MARKET_ORDERS = market.orders;
    state.entitlements = market.grants.entitlements;
    return market;
  };
  const market = restart();
  const at = Date.now(), valid_until = at + 60_000;
  const signed = async (key, domain, record) => ({ record, signature: await sign(key.key, domain, record) });
  const fields = { namespace: genesis.id, seller: owner.id, unit, amount, at, valid_until };
  const listing = await listings.publish(await signed(owner, "market-listing", {
    ...fields, era: proof.id, title: "Gear", objects: [object.id], good: null, terms: terms.id,
    fulfilment: "instant-digital", purpose: "gear", classification: "public", nonce: "gear" }));
  const offer = await listings.offer(await signed(owner, "market-offer", {
    ...fields, listing: listing.id, actor: owner.id, buyer: buyer.id, nonce: "sell" }));
  const order = await market.orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "agree", at, fees }));
  const use = { buyer: buyer.id, object: object.id, operation: "use" };
  const payment = async nonce => ({ nonce, signature: await sign(buyer.key, "intent", marketIntent(order, nonce)) });
  const submit = async intent => ledger.submit({ intent,
    signatures: [{ signer: buyer.id, signature: await sign(buyer.key, "intent", intent) }] });
  return { buyer, owner, ledger, currency, host, state, unit, authority, actors, env, listings, listing, purchase_id,
    order, market, restart, signed, use, payment, submit };
}

test("instant purchase: fee snapshot, signed grant, graph authority, complete recorded chargeback", async t => {
  const { buyer, owner, ledger, currency, host, state, unit, authority, actors, env, listings, listing,
    purchase_id, order, market, restart, use, payment } = await fixture(t);
  assert.equal(order.fee, "2");
  assert.equal((await listings.page(null, { query: "gear" })).listings[0].id, listing.id);
  await assert.rejects(market.grants.issue(order.id));
  // A later price schedule is not retroactive.
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees: { bps: 0, flat: "0" } };
  const pay = await payment("buy");
  const [completed, retry] = await Promise.all([market.checkout(order.id, pay), market.checkout(order.id, pay)]);
  assert.equal(completed.state, "completed");
  assert.equal(completed.head, retry.head);
  assert.equal(completed.settlement, completed.funding);
  const tx = await ledger.transaction(completed.funding);
  assert.deepEqual(tx.outputs.map(line => [line.account, line.amount]),
    [[buyer.id, "-10"], [owner.id, "8"], ["fees", "2"]]);
  assert.deepEqual(tx.market.fees, order.fees);
  assert.equal(tx.market.listing, listing.id);
  const reopened = restart();
  assert.equal((await reopened.checkout(order.id)).head, retry.head);
  const [grant] = reopened.grants.ids(order.id);
  assert.ok(await reopened.grants.authorize(grant, use));
  assert.equal(await reopened.grants.authorize(grant, { ...use, operation: "transfer" }), false);
  state.hidden = true;
  assert.equal(await reopened.grants.authorize(grant, use), false);
  state.hidden = false;
  const { trace } = await host.history();
  assert.equal(trace.plan(purchase_id).entitlements[0].id, grant);
  state.status = "RefundedSuspectedFraud";
  const result = await host.service.refresh(purchase_id);
  assert.equal(result.status, "reversed");
  const revocation = await entitlementRevocation(actors.get(unit), grant);
  await verifyEntitlementRevocation(revocation, { authority: authority.id, unit, entitlement_id: grant,
    issuance: trace.byPurchase(purchase_id).recording, tx_id: result.reversal_tx_id, purchase_id });
  assert.equal(await reopened.grants.authorize(grant, use), false);
  for (const account of [buyer.id, owner.id, "fees"]) assert.equal((await ledger.account(account)).available, "0");
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await currency.account("issuance")).available, "0");
});

test("a posted payment survives a lost reply, bars cancellation and cannot debit twice under a new nonce", async t => {
  const { buyer, ledger, order, restart, market, signed, submit } = await fixture(t, "10", { bps: 0, flat: "0" });
  const tx = await submit(marketIntent(order, "pay"));
  assert.equal(tx.status, "settled", tx.reason);
  assert.equal(tx.outputs[2].amount, "0");
  assert.equal((await submit(marketIntent(order, "other"))).status, "failed");
  await assert.rejects(market.orders.commit(await signed(buyer, "market-order", {
    order: order.id, actor: buyer.id, previous: order.head, action: "cancel", at: Date.now(), evidence: order.terms })));
  const next = restart();
  const settled = await next.checkout(order.id);
  assert.equal(settled.settlement, tx.tx_id);
  assert.equal(next.grants.ids(order.id).length, 1);
  assert.equal((await ledger.account(buyer.id)).available, "20");
});

test("no partial funding, arbitrary fee discount, substitution, or purchase after withdrawal", async t => {
  const { order, buyer, owner, ledger, listing, listings, market, signed, payment, submit } = await fixture(t, "31");
  for (const patch of [{ amount: "1" }, { fee: "0" }, { to: buyer.id }, { order_id: order.terms }]) {
    const intent = marketIntent(order, "alter");
    Object.assign(intent.ops[0], patch);
    assert.equal((await submit(intent)).status, "failed");
  }
  await assert.rejects(market.checkout(order.id, await payment("short")));
  await listings.revoke(await signed(owner, "market-revoke", {
    target: listing.id, actor: owner.id, nonce: "remove", at: Date.now() }));
  assert.equal(market.orders.canFund(order), false);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.deepEqual(market.grants.ids(order.id), []);
  assert.equal(market.orders.head(order.id).state, "open");
});
