import assert from "node:assert/strict";
import test from "node:test";
import { entitlementRevocation, verifyEntitlementRevocation } from "../src/payments/entitlement-revocations.mjs";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { marketIntent } from "../src/payments/market-payment.mjs";
import { reviewedMarket } from "../src/payments/market-review.mjs";
import { sign } from "../src/payments/signing.mjs";
import { origin } from "./payments/checkout-fixture.mjs";
import { marketFixture, shopURL } from "./payments/market-fixture.mjs";

const search = { namespace: null, query: "maple", cursor: null };

async function buyerWallet(t) {
  const f = await marketFixture(t);
  const { ledger, buyer, state, registry, listing, cookie, home, owner } = f;
  let shop = f.shop();
  async function post(action, input, expected = 200, extra = {}) {
    const response = await shop.fetch(new Request(shopURL, { method: "POST", headers: {
      "content-type": "application/json", origin, cookie, ...extra }, body: JSON.stringify({ action, input }) }));
    assert.equal(response.status, expected);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    const value = await response.json();
    if (expected !== 200) assert.deepEqual(value, { error: "market-unavailable" });
    return value;
  }
  const trust = { buyer: buyer.id, operator: owner.id, home, currency: unit => registry.resolve(unit) };
  async function openOrder() {
    const quote = await post("review", listing.id);
    const { record } = await reviewedMarket(quote, listing.id, trust);
    const acceptance = { record, signature: await sign(buyer.key, "market-accept", record) };
    return { listing: listing.id, acceptance };
  }
  async function payment(id, nonce = "checkout") {
    const intent = marketIntent(shop.orders.head(id), nonce);
    return { order: id, nonce, signature: await sign(buyer.key, "intent", intent) };
  }
  const { purchase_id } = await f.begin();
  state.status = "Approved";
  assert.equal((await f.host.service.returned(purchase_id, buyer.id)).status, "issued");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  return { ...f, post, trust, purchase_id, openOrder, payment, shop,
    restart: () => { shop = f.shop(); return shop; } };
}

test("oracle: catalog visibility, session, addressed offers, live fees and signatures gate separate purchase steps", async t => {
  const { post, state, listings, listing, proposal, owner, trust, buyer, openOrder, payment, ledger,
    propose, env, registry, shop } = await buyerWallet(t);
  await post("catalog", search, 403, { cookie: "" });
  await post("catalog", search, 403, { origin: "https://unrelated.test" });
  await post("catalog", { ...search, buyer: buyer.id }, 403);
  assert.equal((await listings.page()).listings.length, 0);
  assert.deepEqual((await post("catalog", search)).listings, [listing]);
  state.hidden = true;
  assert.deepEqual((await post("catalog", search)).listings, []);
  await post("review", listing.id, 403);
  state.hidden = false;
  const first = await post("review", listing.id);
  assert.equal(first.offer.id, proposal.id);
  const review = (input, override = {}) => reviewedMarket(input, listing.id, { ...trust, ...override });
  await assert.rejects(review(first, { home: buyer.id }));
  await assert.rejects(review(first, { buyer: owner.id }));
  await assert.rejects(review({ ...first, fee: "0" }));
  await assert.rejects(review({ ...first, currency_id: registry.head("credits").id }));
  const changed = structuredClone(first);
  changed.offer.record.amount = "1";
  await assert.rejects(review(changed));
  const stale = await openOrder();
  await propose("replacement", "11");
  await post("accept", stale, 403);
  assert.equal(shop.orders.byOffer(proposal.id), null);
  const updated = await openOrder();
  const configured = env.LEDGER_UNITS[ledger.unit];
  env.LEDGER_UNITS[ledger.unit] = { ...configured, fees: { bps: 0, flat: "0" } };
  await post("accept", updated, 403);
  env.LEDGER_UNITS[ledger.unit] = configured;
  const { order } = await post("accept", updated);
  const reviewed = await post("review", listing.id);
  assert.equal((await review(reviewed)).order, order);
  await assert.rejects(review({ ...reviewed, order: listing.id }));
  assert.equal((await ledger.account(buyer.id)).available, "30");
  const proof = await payment(order);
  await post("pay", { ...proof, nonce: "wrong" }, 403);
  state.wallet = owner.id;
  await post("pay", proof, 403);
  await post("receipt", order, 403);
  state.wallet = buyer.id;
  state.removed = true;
  await post("pay", proof, 403);
  assert.equal((await ledger.account(buyer.id)).available, "30");
});

test("oracle: seller replacement during acceptance blocks the old price, withdrawal never falls back", async t => {
  const { listings, listing, buyer, seller, openOrder, shop, propose, owner, post } = await buyerWallet(t);
  const selected = await listings.forBuyer(listing.id, buyer.id);
  const { acceptance } = await openOrder();
  assert.equal(selected.current(), true);
  const replacement = await propose("other", "9");
  assert.equal(selected.current(), false);
  await assert.rejects(shop.orders.open(selected, acceptance));
  assert.equal(shop.orders.byOffer(selected.id), null);
  assert.equal((await post("review", listing.id)).offer.id, replacement.id);
  await listings.revoke(await seller("market-revoke", {
    actor: owner.id, target: replacement.id, nonce: "withdraw", at: Date.now() }));
  await post("review", listing.id, 403);
  assert.equal((await listings.resolveOffer(selected.id)).id, selected.id);
});

test("seller cancellation keeps an unpaid receipt through restart and rejects an earlier payment approval", async t => {
  const { post, openOrder, payment, shop, cancelOrder, restart, listing, trust, gear, buyer, owner, ledger } =
    await buyerWallet(t);
  const { order } = await post("accept", await openOrder());
  const stale = await payment(order);
  const cancelled = await cancelOrder(shop.orders, shop.orders.head(order));
  assert.equal(cancelled.state, "cancelled");
  const receipt = await post("receipt", order);
  assert.equal(receipt.state, "cancelled");
  assert.equal(receipt.tx_id, null);
  const restored = restart();
  assert.ok(await restored.orders.verify(order));
  const quote = await post("review", listing.id);
  assert.equal((await reviewedMarket(quote, listing.id, trust)).order, order);
  await post("pay", stale, 403);
  await post("recover", { order, tx_id: listing.id }, 403);
  await post("access", { order, object: gear.id }, 403);
  assert.deepEqual(await post("receipt", order), receipt);
  assert.deepEqual(restored.grants.ids(order), []);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  for (const id of [owner.id, "fees"]) assert.equal((await ledger.account(id)).available, "0");
});

test("oracle: loss of wallet during the commit turn cannot debit or issue a grant", async t => {
  const { post, openOrder, payment, shop, state, actors, buyer, ledger } = await buyerWallet(t);
  const { order } = await post("accept", await openOrder());
  const actor = actors.get(ledger.unit);
  const schedule = actor.schedule.bind(actor);
  actor.schedule = async at => {
    actor.schedule = schedule;
    state.wallet = null;
    await schedule(at);
  };
  await post("pay", await payment(order), 403);
  assert.equal(state.wallet, null);
  assert.deepEqual(shop.grants.ids(order), []);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await ledger.account("fees")).available, "0");
});

test("oracle: exactly one signed payment, grant authorization at use and a recorded hosted reversal", async t => {
  const { post, openOrder, payment, state, buyer, owner, ledger, gear, restart, purchase_id, open,
    currency, host, listing, object, resolve, steamId, transid, actors, authority } = await buyerWallet(t);
  const { order } = await post("accept", await openOrder());
  const proof = await payment(order);
  const receipts = await Promise.all([post("pay", proof), post("pay", proof)]);
  assert.deepEqual(receipts[0], receipts[1]);
  assert.equal(receipts[0].state, "completed");
  const { tx_id } = receipts[0];
  const tx = await ledger.transaction(tx_id);
  assert.deepEqual(tx.outputs.map(line => [line.account, line.amount]),
    [[buyer.id, "-10"], [owner.id, "8"], ["fees", "2"]]);
  const { unit } = ledger;
  const verified = await verifyPublicPayment({ operator: owner.id, unit, tx_id,
    lookup: (_, tx) => ledger.verify(tx), readBlob: async id => (await object(id)).bytes,
    resolveName: async name => (await resolve(name)).binding });
  assert.ok(verified.verified);
  assert.equal(verified.elements.amounts, "verified");
  const evidence = await ledger.verify(tx_id);
  const published = new TextDecoder().decode((await object(evidence.recording)).bytes);
  const [leg] = JSON.parse(published).record.legs;
  assert.equal(leg.kind, "marketplace-order");
  assert.equal(leg.order_id, order);
  assert.equal(leg.listing_id, listing.id);
  for (const secret of [steamId, transid, state.orderid, listing.record.title, gear.id]) {
    assert.equal(published.includes(secret), false);
  }
  const shop = restart();
  assert.deepEqual(await post("receipt", order), receipts[0]);
  const use = { order, object: gear.id };
  const { grant } = await post("access", use);
  assert.deepEqual(shop.grants.ids(order), [grant]);
  await post("access", { ...use, operation: "transfer" }, 403);
  await post("access", { order, object: order }, 403);
  state.hidden = true;
  await post("access", use, 403);
  await post("receipt", order, 403);
  state.hidden = false;
  assert.equal((await post("access", use)).grant, grant);
  const service = await open();
  state.status = "Chargedback";
  // Wait until the durable wakeup rather than changing the purchase journal.
  await new Promise(resolve => setTimeout(resolve, 5));
  await service.alarm();
  const { trace } = await service.history();
  assert.equal(trace.plan(purchase_id).revoked, "30");
  const result = host.service.status(purchase_id, buyer.id);
  assert.equal(result.status, "reversed");
  const revocation = await entitlementRevocation(actors.get(unit), grant);
  await verifyEntitlementRevocation(revocation, { authority: authority.id, unit, entitlement_id: grant,
    issuance: trace.byPurchase(purchase_id).recording, tx_id: result.reversal_tx_id, purchase_id });
  await post("access", use, 403);
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await currency.account("issuance")).available, "0");
  assert.equal(state.captures, 1);
});

test("oracle: opaque discovery pages stay bound to the buyer, search and original catalog instance", async t => {
  const { list, post, state, restart } = await buyerWallet(t);
  for (let i = 0; i < 12; ++i) await list("item-" + i, "Maple " + i);
  const first = await post("catalog", search);
  assert.equal(first.listings.length, 12);
  assert.equal(typeof first.next, "string");
  await post("catalog", { ...search, query: "other", cursor: first.next }, 403);
  const second = await post("catalog", { ...search, cursor: first.next });
  assert.equal(second.listings.length, 1);
  assert.equal(second.next, null);
  const { next } = await post("catalog", search);
  restart();
  await post("catalog", { ...search, cursor: next }, 403);
  state.hidden = true;
  assert.deepEqual((await post("catalog", search)).listings, []);
});

for (const [action, stage] of [["fund", "open"], ["deliver", "funded"], ["complete", "delivered"]]) {
  test("a lost " + action + " event recovers from the settled receipt after restart and withdrawal", async t => {
    const { post, openOrder, payment, ledger, owner, buyer, state, listing, seller,
      listings, proposal, restart, gear } = await buyerWallet(t);
    const { order } = await post("accept", await openOrder());
    assert.equal((await post("receipt", order)).tx_id, null);
    await post("recover", { order, tx_id: listing.id }, 403);
    assert.equal((await ledger.account(buyer.id)).available, "30");
    state.interruptMarket = action;
    await post("pay", await payment(order), 403);
    assert.equal(state.interruptMarket, null);
    const shop = restart();
    const status = await post("receipt", order);
    assert.equal(status.state, stage);
    const { tx_id } = status;
    assert.equal((await ledger.transaction(tx_id)).market.order, order);
    assert.equal((await ledger.account(buyer.id)).available, "20");
    const retry = { order, tx_id };
    await post("recover", { order, tx_id: listing.id }, 403);
    await post("recover", { ...retry, nonce: "extra" }, 403);
    state.wallet = owner.id;
    await post("recover", retry, 403);
    state.wallet = buyer.id;
    state.hidden = true;
    await post("recover", retry, 403);
    state.hidden = false;
    await listings.revoke(await seller("market-revoke", {
      actor: owner.id, target: proposal.id, nonce: "remove", at: Date.now() }));
    await post("review", listing.id, 403);
    assert.equal(shop.orders.head(order).state, stage);
    assert.deepEqual(await post("receipt", order), status);
    const done = await post("recover", retry);
    assert.equal(done.state, "completed");
    assert.equal(done.tx_id, tx_id);
    assert.deepEqual(await post("recover", retry), done);
    assert.deepEqual(shop.orders.history(order).map(event => event.record.action), ["fund", "deliver", "complete"]);
    const { grant } = await post("access", { order, object: gear.id });
    assert.deepEqual(shop.grants.ids(order), [grant]);
    assert.equal((await ledger.account(buyer.id)).available, "20");
    assert.equal((await ledger.account(owner.id)).available, "8");
    assert.equal((await ledger.account("fees")).available, "2");
  });
}
