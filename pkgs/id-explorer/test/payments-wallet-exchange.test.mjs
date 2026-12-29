import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { marketIntent } from "../src/payments/market-payment.mjs";
import { ownerHoldIntent, reviewedOrder } from "../src/payments/owner-wallet-intent.mjs";
import { circulation } from "../src/payments/registered-unit.mjs";
import { sign } from "../src/payments/signing.mjs";
import { checkoutFixture, endpoint, origin } from "./payments/checkout-fixture.mjs";

async function wallet(t) {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const f = await checkoutFixture(t, { exchangeWindow: 30_000 });
  const { open, offer, buyer, state, cookie } = f;
  let host = await open();
  async function call(action, input, status = 200) {
    const response = await host.fetch(new Request(endpoint, { method: "POST",
      headers: { origin, cookie, "content-type": "application/json" }, body: JSON.stringify({ action, input }) }));
    assert.equal(response.status, status);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    const payload = await response.json();
    if (status !== 200) assert.deepEqual(payload, { error: "purchase-unavailable" });
    return payload;
  }
  const purchase = await call("quote", { ...offer, method: "steam", buyer: buyer.id });
  const { purchase_id } = await call("start", { record: purchase,
    signature: await sign(buyer.key, "purchase-intent", purchase) });
  state.status = "Approved";
  assert.equal((await call("returned", purchase_id)).status, "issued");
  const review = status => call("exchange-review", purchase_id, status);
  const accept = (input, status) => call("exchange-accept", input, status);
  async function approval(quote) {
    const { order_id, record } = quote;
    return { purchase_id, order_id, buyerSignature: await sign(buyer.key, "currency-exchange", record),
      holdSignature: await sign(buyer.key, "intent", ownerHoldIntent(record)) };
  }
  return { ...f, purchase_id, purchase, review, accept, approval, call, advance: ms => { now += ms; },
    restart: async () => { host = await open(); return host; } };
}

test("wallet owner exchange needs both holder signatures, a live account and a current method window", async t => {
  const { buyer, owner, ledger, currency, state, policy, purchase, purchase_id, review, accept, approval,
    advance, restart, call, env, resolve } = await wallet(t);
  advance(29_999);
  assert.deepEqual(await review(), { state: "unavailable" });
  advance(1);
  const quote = await review();
  assert.equal(quote.state, "offered");
  assert.deepEqual(reviewedOrder(quote, purchase, policy), quote.record);
  assert.throws(() => reviewedOrder(quote, purchase, { ...policy, owner: buyer.id }));
  assert.throws(() => reviewedOrder({ ...quote, currencyLabel: "Other" }, purchase, policy));
  const input = await approval(quote);
  await accept({ ...input, amount: "60" }, 403);
  await accept({ ...input, buyerSignature: input.holdSignature }, 403);
  const wrong = ownerHoldIntent(quote.record);
  wrong.ops[0].amount = "1";
  await accept({ ...input, holdSignature: await sign(buyer.key, "intent", wrong) }, 403);
  state.wallet = owner.id;
  await review(403);
  await accept(input, 403);
  assert.equal(state.approvals, undefined);
  state.wallet = buyer.id;
  state.beforeOwner = () => { state.wallet = owner.id; };
  await accept(input, 403);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await currency.account("issuance")).available, "0");
  state.wallet = buyer.id;
  state.beforeOwner = undefined;
  advance(30_000);
  await accept(input, 403);
  const next = await review();
  assert.notEqual(next.order_id, quote.order_id);
  await accept(input, 403);
  const current = await approval(next);
  const receipts = await Promise.all([accept(current), accept(current)]);
  assert.equal(receipts[0].state, "released");
  assert.deepEqual(receipts[0], receipts[1]);
  assert.equal(state.approvals, 2); // revoked in flight, then approved once
  const fresh = await restart();
  assert.deepEqual(await review(), receipts[0]);
  assert.deepEqual(await accept(current), receipts[0]);
  const balances = await call("balances", buyer.id);
  assert.deepEqual(balances.map(row => [row.unit, row.available, row.held]),
    [[policy.currency, "30", "0"], [policy.provisional, "0", "0"]]);
  const summary = await circulation(env, currency.unit, await currency.checkpoint(), resolve);
  assert.equal(summary.issued, "30");
  assert.equal(summary.circulating, "30");
  assert.equal((await fresh.history()).trace.plan(purchase_id).exchanged, "30");
  const original = await circulation(env, ledger.unit, await ledger.checkpoint(), resolve);
  assert.equal(original.revoked, "30");
  assert.equal(original.circulating, "0");
  assert.equal(state.captures, 1);
});

test("a private alarm completes a durable release after a crash without a wallet or another signature", async t => {
  const { buyer, ledger, currency, env, review, accept, approval, state, advance, restart, purchase_id } = await wallet(t);
  advance(30_000);
  const terms = await review(), input = await approval(terms);
  const { decisions } = env.EXCHANGE;
  const acknowledge = decisions.acknowledge.bind(decisions);
  t.mock.method(decisions, "acknowledge", async receipt => {
    await acknowledge(receipt);
    throw Error("interruption after first application");
  });
  await accept(input, 403);
  assert.equal(decisions.decision(input.order_id).record.action, "release");
  assert.equal(decisions.complete(input.order_id), false);
  assert.equal((await review()).state, "settling");
  await assert.rejects(ledger.account(buyer.id));
  await assert.rejects(currency.account(buyer.id));
  state.wallet = null;
  advance(31_000);
  const fresh = await restart();
  await fresh.alarm();
  await fresh.alarm();
  assert.equal(env.EXCHANGE.decisions.complete(input.order_id), true);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await currency.account(buyer.id)).available, "30");
  assert.equal((await currency.account("issuance")).available, "-30");
  await currency.checkpoint();
  assert.equal((await fresh.history()).trace.plan(purchase_id).exchanged, "30");
  state.wallet = buyer.id;
  assert.equal((await review()).state, "released");
  assert.equal(state.approvals, 1);
});

test("recovery before a decision unwinds both holds and unused issuance without converting", async t => {
  const { buyer, ledger, currency, review, env, advance, approval, accept, restart, state } = await wallet(t);
  advance(30_000);
  const input = await approval(await review());
  t.mock.method(env.EXCHANGE.decisions, "decide", async () => { throw Error("decision service unavailable"); });
  await accept(input, 403);
  assert.equal(env.EXCHANGE.decisions.decision(input.order_id), null);
  assert.equal((await ledger.account("escrow")).held, "30");
  assert.equal((await currency.account("escrow")).held, "30");
  const fresh = await restart();
  advance(31_000);
  await fresh.alarm();
  const { decisions } = env.EXCHANGE;
  assert.equal(decisions.complete(input.order_id), true);
  assert.equal(decisions.decision(input.order_id).record.action, "refund");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await ledger.account("revoked")).available, "0");
  assert.equal((await currency.account(buyer.id)).available, "0");
  assert.equal((await currency.account("issuance")).available, "0");
  assert.equal((await accept(input)).state, "refunded");
  assert.notEqual((await review()).order_id, input.order_id);
  assert.equal(state.approvals, 1);
});

test("a signed gear purchase reduces the exposed amount before explicit holder exchange", async t => {
  const { buyer, owner, ledger, currency, actors, env, catalog, names, registry, state, policy,
    purchase_id, review, accept, approval, advance, restart } = await wallet(t);
  advance(30_000);
  const stale = await approval(await review());
  const { genesis, proof } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const gear = graphRecord({ schema: "test.private-gear/v1" });
  const terms = graphRecord({ schema: "test.private-terms/v1", grant: "use" });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public",
    readable: id => ({ ...[gear, terms].find(item => item.id === id), classification: "public" }),
    provisional: () => policy, commerce: sale => sale.purpose === "gear" && sale.objects[0] === gear.id });
  const market = marketHost(catalog, { env, actor: unit => actors.get(unit), operator: owner.id,
    sign: (domain, record) => sign(owner.key, domain, record), active: order => listings.active(order),
    eligible: grant => grant.object === gear.id });
  env.MARKET_ORDERS = market.orders;
  state.entitlements = market.grants.entitlements;
  const at = Date.now();
  const fields = { namespace: genesis.id, seller: owner.id, unit: ledger.unit, amount: "10",
    at, valid_until: at + 60_000 };
  const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });
  const listing = await listings.publish(await signed(owner, "market-listing", {
    ...fields, era: proof.id, title: "Gear", objects: [gear.id], good: null, terms: terms.id,
    fulfilment: "instant-digital", purpose: "gear", classification: "public", nonce: "item" }));
  const offer = await listings.offer(await signed(owner, "market-offer", {
    ...fields, listing: listing.id, actor: owner.id, buyer: buyer.id, nonce: "sell" }));
  const order = await market.orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "accept", at, fees: { bps: 0, flat: "0" } }));
  const signature = await sign(buyer.key, "intent", marketIntent(order, "purchase-item"));
  assert.equal((await market.checkout(order.id, { nonce: "purchase-item", signature })).state, "completed");
  await accept(stale, 403);
  assert.equal(state.approvals, undefined);
  const next = await review();
  assert.equal(next.record.take.amount, "20");
  assert.equal(next.record.give.amount, "20");
  assert.equal((await accept(await approval(next))).state, "released");
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await ledger.account(owner.id)).available, "10");
  assert.equal((await currency.account(buyer.id)).available, "20");
  await currency.checkpoint();
  const fresh = await restart();
  const plan = (await fresh.history()).trace.plan(purchase_id);
  assert.equal(plan.exchanged, "20");
  assert.deepEqual(plan.balances, [{ account: owner.id, amount: "10" }]);
  const [grant] = market.grants.ids(order.id);
  assert.ok(await market.grants.authorize(grant, { buyer: buyer.id, object: gear.id, operation: "use" }));
});
