import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { marketCases } from "../src/payments/market-cases.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { marketIntent } from "../src/payments/market-payment.mjs";
import { sign } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const signed = async (key, domain, record) => ({ record, signature: await sign(key.key, domain, record) });

async function fixture(t) {
  const { buyer, owner, ledger, currency, host, begin, state, env, names, registry,
    policy, actors, catalog } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  state.status = "Approved";
  assert.equal((await host.service.returned(purchase_id, buyer.id)).status, "issued");
  const unit = ledger.unit;
  const { genesis, proof } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const object = graphRecord({ schema: "test.gear/v1" });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const evidence = graphRecord({ schema: "test.case/v1", subject: object.id });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public",
    readable: id => ({ ...[object, terms].find(item => item.id === id), classification: "public" }),
    provisional: () => policy, commerce: record => record.purpose === "gear" && record.objects[0] === object.id });
  const fees = { bps: 1000, flat: "1" };
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees };
  const trusted = { env, actor: name => actors.get(name), operator: owner.id,
    sign: (domain, record) => sign(owner.key, domain, record) };
  const restart = () => {
    const market = marketHost(catalog, { ...trusted, active: order => listings.active(order),
      eligible: grant => grant.object === object.id });
    env.MARKET_ORDERS = market.orders;
    state.entitlements = market.grants.entitlements;
    const service = marketCases(catalog, { ...trusted, market, worldOf: () => null, administrator: () => false,
      evidence: () => true, newEvidence: () => true, now: () => state.caseAt ?? Date.now() });
    return { market, service };
  };
  const { market, service } = restart();
  const at = Date.now();
  const fields = { namespace: genesis.id, seller: owner.id, unit, amount: "10", at, valid_until: at + 60_000 };
  const listing = await listings.publish(await signed(owner, "market-listing", {
    ...fields, era: proof.id, title: "Gear", objects: [object.id], good: null, terms: terms.id,
    fulfilment: "instant-digital", purpose: "gear", classification: "public", nonce: "gear" }));
  async function checkout(nonce) {
    const offer = await listings.offer(await signed(owner, "market-offer", {
      ...fields, listing: listing.id, actor: owner.id, buyer: buyer.id, nonce: "sell-" + nonce }));
    const open = await market.orders.open(offer, await signed(buyer, "market-accept", {
      offer: offer.id, actor: buyer.id, nonce: "agree-" + nonce, at, fees }));
    const payment = { nonce, signature: await sign(buyer.key, "intent", marketIntent(open, nonce)) };
    const order = await market.checkout(open.id, payment);
    assert.equal(order.state, "completed");
    assert.equal(order.settlement, order.funding);
    const ids = market.grants.ids(order.id);
    assert.equal(ids.length, 1);
    return { order, grant: ids[0] };
  }
  // Same product, seller, buyer and source purchase. Only one order is disputed.
  const { order, grant } = await checkout("one");
  const another = await checkout("two");
  assert.notEqual(grant, another.grant);
  state.caseAt = Date.now();
  const use = { buyer: buyer.id, object: object.id, operation: "use" };
  let nonce = 0;
  const commit = async (key, action, extra = {}) => service.commit(await signed(key, "order-case", {
    order: order.id, actor: key.id, nonce: "event-" + ++nonce, previous: service.cases.snapshot(order.id)?.head ?? null,
    at: state.caseAt, action, ...extra }));
  return { owner, buyer, ledger, currency, state, market, service, order, grant, another, use, restart, commit, evidence };
}

for (const rescind of [false, true]) {
  test("#32541 an instant case can " + (rescind ? "rescind" : "uphold") +
    " the exact grant without reversing the completed payment", async t => {
    const { owner, buyer, ledger, currency, state, market, service, order, grant, another, use, restart, commit,
      evidence } = await fixture(t);
    const before = await ledger.transaction(order.funding);
    assert.deepEqual(before.outputs.map(line => [line.account, line.amount]),
      [[buyer.id, "-10"], [owner.id, "8"], ["fees", "2"]]);
    const log = await ledger.log(0, 100);
    const snapshot = () => service.cases.snapshot(order.id);
    async function access(host, allowed) {
      assert.equal(await host.grants.authorize(grant, use), allowed);
      assert.equal(await host.grants.authorize(another.grant, use), true);
    }
    await access(market, true);
    const filed = await commit(buyer, "file", { ground: "incorrect-item", evidence: evidence.id });
    assert.equal(snapshot().id, filed.id);
    assert.equal(snapshot().blocked, false);
    assert.deepEqual(snapshot().entitlements, [grant]);
    assert.equal(snapshot().buyer, buyer.id);
    assert.equal(snapshot().seller, owner.id);
    assert.equal(snapshot().funding, order.funding);
    await access(market, true);
    await commit(owner, "screen", { accepted: true, rationale: "Receipt and product differ" });
    assert.equal(snapshot().blocked, true);
    await access(market, false);
    state.caseAt = snapshot().deadline;
    await assert.rejects(commit(owner, "decide", { release: "4", refund: "6", rationale: "Split" }));
    const decision = await commit(owner, "decide", rescind ?
      { release: "0", refund: "10", rationale: "Incorrect item" } :
      { release: "10", refund: "0", rationale: "Correct delivery verified" });
    assert.equal(snapshot().decision.id, decision.id);
    assert.equal(snapshot().final, false);
    await access(market, false);
    state.caseAt = snapshot().deadline;
    await commit(owner, "finalize");
    assert.ok(snapshot().final);
    await access(market, !rescind);

    const restored = restart();
    await restored.service.sync(order.id);
    await restored.service.sync(order.id);
    await access(restored.market, !rescind);
    const cases = restored.service.cases;
    assert.equal(await cases.verify(order.id), true);
    assert.equal(cases.snapshot(another.order.id), null);
    assert.deepEqual(cases.filing(filed.id).entitlements, [grant]);
    assert.deepEqual(cases.history(order.id).map(event => event.record.action),
      ["file", "screen", "decide", "finalize"]);
    assert.deepEqual(restored.market.orders.head(order.id), order);
    assert.deepEqual(restored.market.grants.ids(order.id), [grant]);
    assert.deepEqual(await ledger.transaction(order.funding), before);
    assert.deepEqual(await ledger.log(0, 100), log);
    for (const [key, balance] of [[buyer.id, "10"], [owner.id, "16"], ["fees", "4"],
      ["escrow", "0"], ["revoked", "0"]]) {
      const account = await ledger.account(key);
      assert.equal(account.available, balance);
      assert.equal(account.held, "0");
    }
    assert.equal((await currency.account("issuance")).available, "0");
  });
}
