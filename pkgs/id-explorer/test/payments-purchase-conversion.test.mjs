import assert from "node:assert/strict";
import test from "node:test";
import { ExchangeDecision } from "../src/payments/exchange-decision.mjs";
import { ExchangeSettlement } from "../src/payments/exchange.mjs";
import { verifyPublicConversion } from "../src/payments/public-conversion.mjs";
import { sign } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

test("private hosted conversion recovers signed decisions and waits for both public recordings", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { buyer, owner, authority, ledger, currency, host, restart, state, begin, env, actors,
    windowMs, journal, policy, object, resolve } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  state.status = "Approved";
  const paid = await host.service.returned(purchase_id, buyer.id);
  assert.equal(paid.status, "issued");
  const { recording } = (await host.history()).trace.byPurchase(purchase_id);
  const coordinator = await signer();
  let authorized = true;
  function open() {
    const decisions = new ExchangeDecision(journal, { authority: coordinator.id,
      sign: (domain, record) => sign(coordinator.key, domain, record),
      unitAuthority: unit => authorized && actors.has(unit) ? authority.id : null });
    env.EXCHANGE = { authority: coordinator.id, decisions };
    const settlement = new ExchangeSettlement({ ...env.EXCHANGE, ledger: name => actors.get(name),
      sign(key, domain, record) {
        assert.ok(key === owner.id || key === buyer.id);
        return sign(key === owner.id ? owner.key : buyer.key, domain, record);
      } });
    return { decisions, settlement, checkout: restart() };
  }
  async function terms() {
    const record = { desk: currency.unit, issuer: owner.id, buyer: buyer.id, offer: null,
      idempotency_key: "private-order", valid_until: now + 60_000,
      give: { unit: currency.unit, amount: "30", funding: "issuance" },
      take: { unit: ledger.unit, amount: "30" }, purchase_id, issuance: recording, policy_id: policy.id };
    return { record, issuerSignature: await sign(owner.key, "currency-exchange", record),
      buyerSignature: await sign(buyer.key, "currency-exchange", record) };
  }
  const { decisions, settlement, checkout } = open();
  now += windowMs - 1;
  await assert.rejects(checkout.ownerOrder(await terms()));
  ++now;
  const signed = await terms();
  await assert.rejects(checkout.ownerOrder({ ...signed, buyerSignature: signed.issuerSignature }));
  const order = await checkout.ownerOrder(signed);
  const take = await settlement.prepare(order, "take");
  const give = await settlement.prepare(order, "give");
  const decision = await decisions.decide(order.id, [give, take], "release");
  assert.equal(await decisions.completedRelease(order.id), null);
  await settlement.apply(order.id, ledger.unit, "take");
  assert.equal(await decisions.completedRelease(order.id), null);
  await assert.rejects(checkout.history());
  // A crash after applying one side cannot release the other twice or
  // substitute a refund, even when the original terms have expired.
  now += 120_000;
  const resumed = open();
  assert.deepEqual(await resumed.settlement.settle(order), decision);
  const { proof } = await resumed.decisions.completedRelease(order.id);
  assert.equal(proof.decision.signature, decision.signature);
  assert.equal(proof.take.record.unit, ledger.unit);
  assert.equal(proof.give.record.unit, currency.unit);
  assert.equal(JSON.stringify(proof).includes("private-order"), false);
  await assert.rejects(resumed.checkout.history()); // the second book is still unpublished
  await currency.checkpoint();
  const { trace } = await resumed.checkout.history();
  const plan = trace.plan(purchase_id);
  assert.equal(plan.exchanged, "30");
  assert.equal(plan.revoked, "0");
  assert.deepEqual(plan.balances, []);
  const inputs = { policy, issuance: paid.tx_id, conversion: proof.take.record.tx_id,
    release: proof.give.record.tx_id, coordinator: coordinator.id, proof,
    resolveName: async path => (await resolve(path)).binding,
    readBlob: async id => (await object(id)).bytes,
    lookup: (name, tx) => (name === ledger.unit ? ledger : currency).verify(tx) };
  const report = await verifyPublicConversion(inputs);
  assert.equal(report.pair, "verified");
  assert.equal(report.verified, true);
  // The clocks differ by two minutes. Public objects alone cannot prove
  // the release time. Neither can altered or incomplete attestation.
  for (const changes of [{ coordinator: undefined, proof: undefined }, { coordinator: owner.id },
    { proof: { ...proof, take: proof.give } },
    { proof: { ...proof, decision: { ...proof.decision, signature: proof.take.signature } } },
    { proof: { ...proof, give: { ...proof.give, signature: proof.take.signature } } }]) {
    const invalid = await verifyPublicConversion({ ...inputs, ...changes });
    assert.equal(invalid.verified, false);
    assert.equal(invalid.pair, "broken");
    assert.equal(invalid.conversion.verified, true);
    assert.equal(invalid.release.verified, true);
  }

  authorized = false;
  await assert.rejects(resumed.decisions.completedRelease(order.id));
  await assert.rejects(resumed.checkout.history());
  authorized = true;
  env.EXCHANGE.authority = buyer.id;
  await assert.rejects(resumed.checkout.history());
  const restored = open();
  state.status = "Chargedback";
  assert.deepEqual(await restored.checkout.service.refresh(purchase_id), paid);
  assert.deepEqual((await restored.checkout.history()).trace.plan(purchase_id), plan);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await currency.account(buyer.id)).available, "30");
  assert.equal((await currency.account("issuance")).available, "-30");
  assert.equal(state.captures, 1);
});
