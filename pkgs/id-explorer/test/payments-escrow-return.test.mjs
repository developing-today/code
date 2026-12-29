import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { EscrowDelivery } from "../src/payments/escrow-delivery.mjs";
import { escrowTermsObject } from "../src/payments/escrow-terms.mjs";
import { marketEscrow } from "../src/payments/market-escrow.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { verifyPublicReturn } from "../src/payments/public-return.mjs";
import { sign, verifies } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });
const day = 86_400_000;

async function checkout(t, mixed) {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const fixture = await purchaseFixture(t);
  const { env, catalog, registry, names, policy, buyer, owner, ledger, host, actors, object, resolve, state } = fixture;
  const { unit } = ledger;
  // The Steam transport is the fixture's local double. Both purchases
  // traverse the hosted adapter, issuer, journal and recording publisher.
  const first = await fixture.begin();
  state.status = "Approved";
  const original = await host.service.returned(first.purchase_id, buyer.id);
  assert.equal(original.status, "issued");
  let target = original;
  if (mixed) {
    const orderid = state.orderid;
    state.status = "Init";
    state.transid = "18446744073709551599";
    const record = host.service.quote({ buyer: buyer.id, method: "steam", sku: "pack",
      idempotency_key: "second", valid_until: now + 300_000 });
    const second = await host.service.start(await signed(buyer, "purchase-intent", record));
    assert.notEqual(second.purchase_id, first.purchase_id);
    assert.notEqual(state.orderid, orderid);
    state.status = "Approved";
    target = await host.service.returned(second.purchase_id, buyer.id);
    assert.equal(target.status, "issued");
    assert.notEqual(target.tx_id, original.tx_id);
  }
  assert.equal(state.captures, mixed ? 2 : 1);
  assert.equal((await ledger.account(buyer.id)).available, mixed ? "60" : "30");

  const { genesis, proof } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const item = graphRecord({ schema: "test.gear/v1" });
  const amount = "20", fees = { bps: 1000, flat: "1" };
  const terms = { buyer: buyer.id, seller: owner.id, unit, amount, confirmation_ms: 30 * day,
    deliver_by: now + day, expires: now + 60 * day, on_expiry: "release",
    milestones: [{ name: "first", amount: "14" }, { name: "last", amount: "6" }] };
  const authorization = { record: terms, sellerSignature: await sign(owner.key, "escrow-terms", terms),
    buyerSignature: await sign(buyer.key, "escrow-terms", terms) };
  const agreement = escrowTermsObject(authorization);
  const readable = key => ({ ...[item, agreement].find(row => row.id === key), classification: "public" });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public", readable,
    provisional: () => policy, commerce: value => value.purpose === "gear" && value.objects[0] === item.id });
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees };
  const options = { env, actor: name => actors.get(name), operator: owner.id,
    sign: (domain, record) => sign(owner.key, domain, record) };
  function open() {
    const market = marketHost(catalog, { ...options, active: order => listings.active(order),
      eligible: grant => grant.object === item.id });
    env.MARKET_ORDERS = market.orders;
    state.entitlements = market.grants.entitlements;
    const delivery = new EscrowDelivery(catalog, { orders: market.orders, authority: owner.id,
      sign: options.sign, readable, ceiling: () => "public", evidence: () => escrow.evidence });
    const escrow = marketEscrow(catalog, { ...options, market, confirmationMs: () => 30 * day, object, resolve,
      verify: (contract, event) => delivery.verify(contract, event) });
    env.MARKET_ESCROW = escrow;
    return { market, delivery, escrow };
  }
  const services = open();
  const { market, escrow } = services;
  const fields = { namespace: genesis.id, seller: owner.id, unit, amount, at: now, valid_until: now + 60_000 };
  const listing = await listings.publish(await signed(owner, "market-listing", { ...fields, era: proof.id,
    title: "Gear", objects: [item.id], good: null, terms: agreement.id, fulfilment: "digital-on-delivery",
    purpose: "gear", classification: "public", nonce: "gear" }));
  const offer = await listings.offer(await signed(owner, "market-offer", { ...fields, listing: listing.id,
    actor: owner.id, buyer: buyer.id, nonce: "sell" }));
  const order = await market.orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "agree", at: now, fees }));
  const { id } = order, termsProof = await escrow.attach(id, authorization);
  const funding = await escrow.settle(id, { nonce: "fund",
    signature: await sign(buyer.key, "intent", escrow.funding(id, "fund")) });
  assert.equal(funding.order.state, "funded");
  assert.equal(funding.audit.pooled, "20");
  assert.equal(funding.audit.open, 1);
  async function deliver(milestone, current = services) {
    const transfer = { agreement: termsProof.id, order: id, terms: order.terms, funding: funding.order.funding,
      buyer: buyer.id, seller: owner.id, milestone, objects: order.objects, external: null,
      nonce: "transfer-" + milestone, at: now };
    const proof = await current.delivery.record(current.contract ?? termsProof,
      await signed(owner, "escrow-transfer", transfer));
    return current.escrow.evidence.commit(await signed(owner, "escrow-evidence", {
      agreement: termsProof.id, order: id, actor: owner.id, action: "deliver", proof, milestone, at: now,
      previous: current.escrow.evidence.snapshot(id).head, nonce: "deliver-" + milestone }));
  }
  async function reopen() {
    const fresh = open();
    fresh.contract = await fresh.escrow.attach(id, authorization);
    await fresh.escrow.verifyPool(unit);
    return { ...fresh, host: fixture.restart() };
  }
  return { ...fixture, ...services, id, termsProof, original, target, deliver, reopen,
    chargeback() {
      // Stay within normal checkpoint publication budgets, before all
      // delivery and provider deadlines, even in a busy purchase hour.
      now += 3_600_001;
      assert.ok(now < terms.deliver_by);
      state.status = "Chargedback";
    } };
}

async function unchanged(currency, buyer, owner) {
  assert.deepEqual(await currency.log(0, 100), []);
  for (const account of [buyer.id, owner.id, "issuance", "revoked", "fees", "escrow"]) {
    const row = await currency.account(account);
    assert.equal(row.available, "0");
    assert.equal(row.held, "0");
  }
}

test("chargeback closes a mixed partial hold and compensates only the affected purchase", async t => {
  const { buyer, owner, authority, original, target, ledger, currency, host, escrow, market, id, termsProof,
    state, object, resolve, policy, steamId, deliver, chargeback, reopen } = await checkout(t, true);
  const purchase = target.purchase_id;
  await deliver("first");
  const partial = await escrow.settle(id);
  assert.equal(partial.proof.remaining, "6");
  assert.equal(partial.proof.released, "14");
  assert.equal(partial.proof.fee, "2");
  const { trace } = await host.history();
  const issuance = trace.byPurchase(purchase).recording;
  for (const source of [original.purchase_id, purchase]) {
    assert.deepEqual(trace.plan(source).held, [{ account: buyer.id, hold_id: termsProof.hold_id, amount: "3" }]);
  }
  chargeback();
  const receipt = await host.service.refresh(purchase);
  assert.equal(receipt.status, "reversed");
  assert.equal(receipt.tx_id, target.tx_id);
  assert.equal(host.service.status(original.purchase_id, buyer.id).status, "issued");
  assert.equal((await ledger.account("escrow")).held, "0");
  assert.equal((await ledger.hold(termsProof.hold_id)).remaining, "0");
  const audit = await escrow.verifyPool(ledger.unit);
  assert.equal(audit.pooled, "0");
  assert.equal(audit.open, 0);
  const row = audit.order(id);
  assert.equal(row.state, "closed");
  assert.equal(row.refunded, "6");
  assert.equal(row.released, "14");
  assert.equal(row.fee, "2");
  assert.deepEqual(row.entries.map(entry => entry.kind), ["hold", "release", "refund"]);
  const end = row.entries.at(-1);
  assert.equal(end.reason, "purchase-reversal");
  assert.equal(end.milestone, "order-return");
  assert.equal(end.evidence, issuance);
  assert.equal(end.fee, "0");
  assert.equal(market.orders.head(id).state, "refunded");
  assert.equal(market.orders.head(id).refund, end.tx_id);
  assert.equal(await market.orders.verify(id), true);
  assert.deepEqual(market.grants.ids(id), []);
  await assert.rejects(market.grants.issue(id));

  const compensation = await ledger.verify(end.tx_id);
  assert.equal(await verifies(authority.id, compensation.signature, "outputs", compensation.record), true);
  assert.equal(compensation.recording, end.recording);
  const proof = compensation.record.escrow;
  assert.equal(proof.agreement, termsProof.id);
  assert.equal(proof.purchase_id, purchase);
  assert.equal(proof.exposure, "3");
  assert.equal(proof.checkpoint, trace.checkpoint);
  assert.equal(proof.evidence, issuance);
  assert.deepEqual(compensation.record.outputs, [
    { kind: "refund", account: "escrow", balance: "held", amount: "-6" },
    { kind: "refund", account: buyer.id, balance: "available", amount: "6" },
  ]);
  const bytes = new TextDecoder().decode((await object(end.recording)).bytes);
  for (const secret of [steamId, state.transid, state.orderid, state.url])
    assert.equal((bytes + JSON.stringify(compensation.record)).includes(secret), false);

  // Both purchases supplied half the principal, proceeds and fee. After
  // refunding all six remaining units, only three of them are recalled.
  const expected = { [buyer.id]: "23", [owner.id]: "6", fees: "1" };
  const revoked = await ledger.transaction(receipt.reversal_tx_id);
  assert.equal(revoked.status, "settled");
  assert.ok(revoked.ops.every(op => op.kind === "revocation" && op.purchase_id === purchase &&
    op.issuance === issuance && op.to === "revoked"));
  assert.deepEqual(Object.fromEntries(revoked.ops.map(op => [op.from, op.amount])), expected);
  const inputs = { policy, purchase_id: purchase, buyer: buyer.id, issuance: target.tx_id,
    revocations: [receipt.reversal_tx_id], lookup: (_, tx) => ledger.verify(tx),
    resolveName: async name => (await resolve(name)).binding, readBlob: async ref => (await object(ref)).bytes };
  const report = await verifyPublicReturn(inputs);
  assert.equal(report.verified, true);
  assert.equal(report.amount, "30");
  // A second real issuance to the same buyer is not interchangeable.
  const mismatch = await verifyPublicReturn({ ...inputs, purchase_id: original.purchase_id, issuance: original.tx_id });
  assert.equal(mismatch.verified, false);
  assert.equal(mismatch.linkage, "broken");
  assert.equal(mismatch.issuance.verified, true);
  assert.equal(mismatch.revocations[0].verified, true);
  for (const [account, amount] of Object.entries({ ...expected, revoked: "30", issuance: "-60" }))
    assert.equal((await ledger.account(account)).available, amount);
  const settled = await host.history();
  assert.deepEqual(settled.settlements.slice(-2), [end.tx_id, receipt.reversal_tx_id]);
  const cancelled = settled.trace.plan(purchase), kept = settled.trace.plan(original.purchase_id);
  assert.equal(cancelled.revoked, "30");
  assert.deepEqual(cancelled.held, []);
  assert.deepEqual(cancelled.balances, []);
  assert.equal(kept.revoked, "0");
  assert.deepEqual(kept.held, []);
  assert.deepEqual(Object.fromEntries(kept.balances.map(x => [x.account, x.amount])), expected);
  const cold = await reopen();
  assert.deepEqual(await cold.host.service.refresh(purchase), receipt);
  assert.deepEqual((await cold.host.history()).settlements, settled.settlements);
  assert.equal(state.captures, 2);
  await unchanged(currency, buyer, owner);
});

test("a confirmed provider reversal blocks delivery across an interrupted unwind and recovers on retry", async t => {
  const { buyer, owner, id, target, env, host, escrow, market, ledger, currency, termsProof,
    deliver, chargeback, reopen } = await checkout(t, false);
  const purchase = target.purchase_id;
  chargeback();
  let attempt;
  env.MARKET_ESCROW = { ...escrow, async unwind(...args) {
    attempt = args;
    throw Error("interrupted before escrow refund");
  } };
  await assert.rejects(host.service.refresh(purchase));
  env.MARKET_ESCROW = escrow;
  assert.deepEqual(attempt, [purchase, termsProof.hold_id, ledger.unit]);
  assert.equal(host.service.status(purchase, buyer.id).status, "reversing");
  assert.equal(market.orders.head(id).state, "funded");
  assert.equal((await ledger.account("revoked")).available, "0");
  assert.equal((await ledger.account("escrow")).held, "20");
  await assert.rejects(deliver("first"));
  assert.deepEqual(escrow.evidence.snapshot(id).delivery, []);
  const cold = await reopen();
  const reversed = await cold.host.service.refresh(purchase);
  assert.equal(reversed.status, "reversed");
  assert.equal(cold.market.orders.head(id).state, "refunded");
  assert.deepEqual(cold.market.grants.ids(id), []);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await ledger.account("escrow")).held, "0");
  const row = (await cold.escrow.verifyPool(ledger.unit)).order(id);
  assert.equal(row.refunded, "20");
  assert.equal(row.released, "0");
  assert.equal(row.fee, "0");
  assert.deepEqual((await cold.host.history()).settlements,
    [target.tx_id, row.funding, row.settlement, reversed.reversal_tx_id]);
  await unchanged(currency, buyer, owner);
});

test("a lost acknowledgment after refund resumes once and the delivery stop also covers reads", async t => {
  const { id, target, env, host, escrow, buyer, delivery, deliver, ledger, chargeback, reopen } = await checkout(t, false);
  const { record } = await deliver("first");
  assert.ok(await delivery.read(record.proof, buyer.id));
  chargeback();
  const unwind = escrow.unwind;
  let closed;
  env.MARKET_ESCROW = { ...escrow, async unwind(...args) {
    env.MARKET_ESCROW = escrow;
    await assert.rejects(delivery.read(record.proof, buyer.id));
    closed = await unwind(...args);
    throw Error("lost refund acknowledgment");
  } };
  await assert.rejects(host.service.refresh(target.purchase_id), /^Error: purchase-unavailable$/);
  assert.equal(closed?.order.state, "refunded");
  assert.equal(closed.proof.refunded, "20");
  assert.equal((await ledger.account("escrow")).held, "0");
  const cold = await reopen();
  assert.equal((await cold.host.service.refresh(target.purchase_id)).status, "reversed");
  const outcome = (await cold.escrow.verifyPool(ledger.unit)).order(id);
  assert.deepEqual(outcome.entries.map(row => row.kind), ["hold", "refund"]);
  assert.equal((await ledger.account("revoked")).available, "30");
});
