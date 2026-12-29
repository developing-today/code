import assert from "node:assert/strict";
import test from "node:test";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { PurchaseService } from "../src/payments/purchase-service.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const day = 86_400_000;
const unit = "platform-p", currency = "platform";
const graph = value => commitment("reversal-time-fixture", value);
const issuance = graph("issued");
const unavailable = /purchase-unavailable/;

// A hosted method and separately signed ledger responses allow interruptions
// on either side of observation without waiting on a live payment provider.
async function fixture(t, { lost = false } = {}) {
  const [owner, buyer, authority] = await Promise.all(Array.from({ length: 3 }, signer));
  const storage = catalogDb();
  t.after(() => storage.close());
  const issuedAt = Date.now();
  const state = { now: issuedAt, status: "confirmed", checks: 0, issues: 0, reversals: 0 };
  const now = () => state.now;
  const namespace = graph("owner");
  const pin = { namespace, owner: owner.id, currency, provisional: unit };
  const terms = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: 7 * day }, trusted: [] };
  const policy = await verifyProvisionalPolicy({ record: terms,
    signature: await sign(owner.key, "provisional-policy", terms) }, pin);
  const registry = new CurrencyRegistry(storage, { namespace, platform: currency, operator: owner.id,
    treasury: () => null, now });
  for (const name of [currency, unit]) {
    const main = name === currency;
    const record = { namespace, unit: name, issuer: owner.id, kind: main ? "platform" : "provisional",
      world: null, label: main ? policy.currencyLabel : policy.label, transferable: main, platform_functions: main,
      accepts: main ? [currency] : [], revocation: "operator", provisional_policy: main ? null : policy.id,
      rate_type: "fixed", at: issuedAt };
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: null });
  }
  const methods = { steam: {
    name: "steam",
    async begin() { return { url: "https://checkout.example/confirm", reference: "private-reference" }; },
    async check(intent, reference) {
      assert.equal(intent.buyer, buyer.id);
      assert.equal(reference, "private-reference");
      state.checks++;
      state.duringCheck?.();
      return { status: state.status, reason: "chargeback", at: issuedAt };
    },
  } };
  async function result(op, key, at = now()) {
    const ops = [op], caller = owner.id;
    const intent = { unit, caller, ops, valid_until: Number.MAX_SAFE_INTEGER, submission_id: key,
      idempotency_key: key };
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller, nonce: key, intentHash: intent_hash });
    const record = { unit, tx_id, intent_hash, submission_id: key, at, authority: authority.id,
      status: "settled", reason: null, outputs: [
        { kind: op.kind, account: op.from, amount: "-" + op.amount, balance: "available" },
        { kind: op.kind, account: op.to, amount: op.amount, balance: "available" },
      ] };
    return { ...record, signature: await sign(authority.key, "outputs", record), ops };
  }
  let minted;
  function restart() {
    const service = new PurchaseService(storage, {
      registry, policy, methods, now, authority: authority.id,
      catalog: () => ({ amount: "30", price: "499", currency: "USD", minor_units: 2 }),
      async issue(op, key) {
        state.issues++;
        minted = await result(op, key);
        if (lost) throw Error("lost acknowledgement");
        return minted;
      },
      async issued(id) {
        if (state.offline) throw Error("lookup interrupted");
        assert.equal(id, minted.ops[0].purchase_id);
        return minted;
      },
      async recording(id, tx) {
        if (state.unpublished) throw Error("checkpoint pending");
        assert.equal(id, minted.ops[0].purchase_id);
        assert.equal(tx, minted.tx_id);
        return issuance;
      },
      async reverse(purchase_id, key) {
        state.reversals++;
        assert.equal(service.reversed(purchase_id, issuance), true);
        if (state.blocked) throw Error("screened dispute");
        return result({ kind: "revocation", from: buyer.id, to: "revoked", amount: "30",
          purchase_id, issuance: state.link ?? issuance, actor: { mode: "direct", principal: owner.id,
            signer: owner.id, capability_id: "admin", admin_id: owner.id } }, key, state.signedAt);
      },
    });
    return service;
  }
  const service = restart();
  const record = service.quote({ buyer: buyer.id, method: "steam", sku: "pack", valid_until: issuedAt + 60_000,
    idempotency_key: "approval" });
  const { purchase_id: id } = await service.start({ record, signature: await sign(buyer.key, "purchase-intent", record) });
  assert.equal(service.exchangeable(id), false);
  await assert.rejects(service.returned(id, owner.id), unavailable);
  assert.equal(state.checks, 0);
  if (lost) await assert.rejects(service.refresh(id), unavailable);
  else assert.equal((await service.refresh(id)).status, "issued");
  assert.equal(service.exchangeable(id), !lost);
  state.status = "reversed";
  state.now = issuedAt + 7 * day - 1;
  return { state, storage, service, restart, id, methods };
}

test("the first authenticated reversal survives a 28-day case and remains auditable after completion", async t => {
  const { state, storage, service, restart, id } = await fixture(t);
  const observed = state.now;
  state.blocked = true;
  await assert.rejects(service.refresh(id), unavailable);
  assert.equal(service.reversalTime(id, issuance), observed);
  assert.equal(service.exchangeable(id), false);
  assert.throws(() => storage.sql.exec("UPDATE hosted_reversals SET confirmed_at=1"), /immutable/);
  assert.throws(() => storage.sql.exec("DELETE FROM hosted_reversals"), /immutable/);
  state.now += 28 * day;
  const resumed = restart();
  const { reversed, reversalTime, exchangeable } = resumed;
  assert.equal(reversalTime(id, issuance), observed);
  assert.equal(reversalTime(id, graph("other")), null);
  assert.equal(reversalTime(graph("other"), issuance), null);
  assert.equal(reversed(id, issuance), true);
  assert.equal(reversed(id, graph("other")), false);
  assert.equal(exchangeable(id), false);
  state.blocked = false;
  const receipt = await resumed.refresh(id);
  assert.equal(receipt.status, "reversed");
  assert.deepEqual(Object.keys(receipt).sort(), ["purchase_id", "reversal_tx_id", "status", "tx_id"]);
  assert.equal(reversed(id, issuance), false);
  assert.equal(exchangeable(id), false);
  assert.equal(restart().reversalTime(id, issuance), observed);
  assert.deepEqual(await restart().refresh(id), receipt);
  assert.equal(state.checks, 2);
  assert.equal(state.reversals, 2);
});

test("a response at the exact deadline cannot backdate authority or disable exchange", async t => {
  const { state, service, restart, id } = await fixture(t);
  state.duringCheck = () => { state.now++; };
  const receipt = await service.refresh(id, { confirmed_at: state.now, status: "reversed" });
  assert.equal(receipt.status, "issued");
  const resumed = restart();
  assert.equal(resumed.reversalTime(id, issuance), null);
  assert.equal(resumed.reversed(id, issuance), false);
  assert.equal(resumed.exchangeable(id), true);
  assert.deepEqual(await resumed.refresh(id), receipt);
  assert.equal(state.reversals, 0);
});

test("confirmation precedes lost issuance recovery and recording publication", async t => {
  const { state, service, restart, id } = await fixture(t, { lost: true });
  const observed = state.now;
  state.offline = true;
  await assert.rejects(service.refresh(id), unavailable);
  state.now += 28 * day;
  state.offline = false;
  state.unpublished = true;
  const recovering = restart();
  await assert.rejects(recovering.refresh(id), unavailable);
  assert.equal(recovering.reversalTime(id, issuance), null);
  assert.equal(recovering.exchangeable(id), false);
  assert.equal(state.reversals, 0);
  state.unpublished = false;
  const resumed = restart();
  assert.equal((await resumed.refresh(id)).status, "reversed");
  assert.equal(resumed.reversalTime(id, issuance), observed);
  assert.equal(state.issues, 1);
  assert.equal(state.checks, 2);
});

test("late completion rejects signed receipts for another issuance or predating the confirmation", async t => {
  const { state, service, restart, id } = await fixture(t);
  const observed = state.now;
  state.blocked = true;
  await assert.rejects(service.refresh(id), unavailable);
  state.blocked = false;
  state.now += 28 * day;
  state.link = graph("unrelated");
  await assert.rejects(restart().refresh(id), unavailable);
  state.link = issuance;
  state.signedAt = observed - 1;
  await assert.rejects(restart().refresh(id), unavailable);
  state.signedAt = state.now;
  assert.equal((await restart().refresh(id)).status, "reversed");
});

test("a method replaced during the provider query cannot authorize an early reversal", async t => {
  const { state, service, methods, id } = await fixture(t);
  state.duringCheck = () => { methods.steam = { ...methods.steam }; };
  await assert.rejects(service.refresh(id), unavailable);
  state.duringCheck = null;
  state.now++;
  assert.equal((await service.refresh(id)).status, "issued");
  assert.equal(service.reversalTime(id, issuance), null);
  assert.equal(service.exchangeable(id), true);
  assert.equal(state.reversals, 0);
});
