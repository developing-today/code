import assert from "node:assert/strict";
import test from "node:test";
import { PURCHASE_NOTICE } from "../player/isolation/purchase-view.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { PurchaseService } from "../src/payments/purchase-service.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const unit = "platform-p", currency = "platform";
const reference = "private-provider-reference";
const url = "https://checkout.example/confirm";
const unavailable = /purchase-unavailable/;
const graph = value => commitment("purchase-fixture", value);

// A private hosted adapter and independently signed ledger responses
// exercise retries without a provider or a live balance. Full settlement
// and publication run in the host integration suite.
async function fixture(t) {
  const [owner, buyer, other, authority] = await Promise.all(Array.from({ length: 4 }, signer));
  const storage = catalogDb();
  t.after(() => storage.close());
  let now = Date.now();
  const namespace = graph("owner");
  const pin = { namespace, owner: owner.id, currency, provisional: unit };
  const record = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: 1000, other: 60_000 }, trusted: [] };
  const policy = await verifyProvisionalPolicy({ record,
    signature: await sign(owner.key, "provisional-policy", record) }, pin);
  const registry = new CurrencyRegistry(storage, { namespace, platform: currency, operator: owner.id,
    treasury: () => null, now: () => now });
  for (const name of [currency, unit]) {
    const main = name === currency;
    const record = { namespace, unit: name, issuer: owner.id, kind: main ? "platform" : "provisional",
      world: null, label: main ? policy.currencyLabel : policy.label, transferable: main, platform_functions: main,
      accepts: main ? [currency] : [], revocation: "operator", provisional_policy: main ? null : policy.id,
      rate_type: "fixed", at: now };
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: null });
  }
  const product = { amount: "30", price: "750", currency: "JPY", minor_units: 0 };
  const calls = { begin: [], check: [], issue: [], reverse: [] };
  const state = { status: "pending", reason: "chargeback" };
  const method = name => ({ name, async begin(intent) {
    calls.begin.push(intent);
    if (state.beginTimeout) throw Error(reference);
    return { reference, url };
  }, async check(intent, ref, flags) {
    assert.equal(ref, reference);
    calls.check.push({ intent, flags });
    return { status: state.status, reason: state.reason };
  } });
  async function result(op, key) {
    const ops = [op], caller = owner.id;
    const intent = { unit, caller, ops, valid_until: Number.MAX_SAFE_INTEGER, submission_id: key,
      idempotency_key: key };
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller, nonce: key, intentHash: intent_hash });
    const record = { unit, tx_id, intent_hash, submission_id: key, at: now, authority: authority.id,
      status: "settled", reason: null, outputs: [
        { kind: op.kind, account: op.from, amount: "-" + op.amount, balance: "available" },
        { kind: op.kind, account: op.to, amount: op.amount, balance: "available" },
      ] };
    return { ...record, signature: await sign(authority.key, "outputs", record), ops };
  }

  let service, minted, reversed;
  const restart = () => {
    service = new PurchaseService(storage, {
      registry, policy, methods: { steam: method("steam"), other: method("other") },
      catalog: (name, sku) => sku === "bundle" ? product : null, authority: authority.id, now: () => now,
      issued: async id => minted?.ops[0].purchase_id === id ? minted : null,
      async issue(op, key) {
        const { confirmed } = service;
        assert.equal(confirmed(op), true);
        assert.equal(confirmed({ ...op, amount: "31" }), false);
        const intent = { unit, caller: owner.id, idempotency_key: key, valid_until: Number.MAX_SAFE_INTEGER, ops: [op] };
        assert.equal(confirmed(op, intent), true);
        assert.equal(confirmed(op, { ...intent, idempotency_key: "other" }), false);
        calls.issue.push({ op, key });
        if (state.offline) throw Error(reference);
        minted = await result(op, key);
        if (state.issueTimeout) throw Error(reference);
        if (state.badSignature) return { ...minted, signature: "0".repeat(128) };
        return minted;
      },
      async reverse(purchase_id, key) {
        calls.reverse.push({ purchase_id, key });
        if (!reversed) {
          const issuance = graph("issuance");
          assert.equal(service.reversed(purchase_id, issuance), true);
          reversed = await result({ kind: "revocation", from: buyer.id, to: "revoked",
            amount: "30", purchase_id, issuance, actor: { mode: "direct", principal: owner.id,
              signer: owner.id, capability_id: "admin", admin_id: owner.id } }, key);
        }
        if (state.reverseTimeout) throw Error(reference);
        return reversed;
      },
    });
    return service;
  };
  const query = { buyer: buyer.id, method: "steam", sku: "bundle", valid_until: now + 100,
    idempotency_key: "once" };
  const signed = async (record, who = buyer) => ({ record, signature: await sign(who.key, "purchase-intent", record) });
  restart();
  const original = await signed(service.quote(query));
  const id = commitment("purchase-intent", original.record);
  return { service, restart, buyer, other, signed, query, original, id, product, calls, state,
    advance: ms => { now += ms; } };
}

test("oracle: host signs exact current terms before checkout and reserves buyer nonce and method reference", async t => {
  const { service, signed, original, query, id, product, other, state, calls, restart, advance } = await fixture(t);
  const { record } = original;
  assert.equal(record.notice, PURCHASE_NOTICE);
  assert.equal(record.label, "Pending credits");
  assert.throws(() => service.quote({ ...query, method: "unknown" }));
  for (const patch of [{ amount: "31" }, { notice: "" }, { label: "Replacement" }, { unit: currency },
    { policy_id: graph("wrong") }, { minor_units: 2 }, { extra: "data" }, { buyer: other.id }]) {
    await assert.rejects(service.start(await signed({ ...record, ...patch })));
  }
  await assert.rejects(service.start(await signed(record, other)));
  product.price = "751";
  await assert.rejects(service.start(original));
  product.price = "750";
  assert.equal(calls.begin.length, 0);
  state.beginTimeout = true;
  await assert.rejects(service.start(original), unavailable);
  state.beginTimeout = false;
  const resumed = restart();
  const [first, duplicate] = await Promise.all([resumed.start(original), resumed.start(original)]);
  assert.deepEqual(first, { purchase_id: id, status: "pending", url });
  assert.deepEqual(first, duplicate);
  assert.deepEqual(calls.begin, Array(2).fill({ purchase_id: id, buyer: query.buyer, sku: "bundle", ...product }));
  await assert.rejects(resumed.start(await signed({ ...record, valid_until: record.valid_until + 1 })));
  assert.equal(calls.begin.length, 2);
  await assert.rejects(resumed.start(await signed({ ...record, idempotency_key: "same-reference" })));
  assert.equal(calls.issue.length, 0);
  advance(100);
  await assert.rejects(resumed.start(original));
});

test("oracle: only a verified method confirmation issues once, after a buyer-bound return or server check", async t => {
  const { service, original, id, buyer, other, calls, state, restart, advance } = await fixture(t);
  await service.start(original);
  assert.equal(service.status(id, other.id), null);
  await assert.rejects(service.returned(id, other.id));
  assert.equal(calls.check.length, 0);
  const pending = { purchase_id: id, status: "pending" };
  assert.deepEqual(await service.refresh(id, { status: "confirmed" }), pending);
  assert.deepEqual(await service.returned(id, buyer.id), pending);
  assert.deepEqual(calls.check[0].flags, {});
  assert.equal(calls.check[1].flags.returned, true);
  assert.equal(calls.check[1].flags.canCapture(), true);
  assert.equal(calls.issue.length, 0);
  state.status = "confirmed";
  advance(101); // An already accepted checkout may settle after quote expiry.
  assert.equal(calls.check[1].flags.canCapture(), false);
  const [first, duplicate] = await Promise.all([service.refresh(id), service.refresh(id)]);
  assert.equal(first.status, "issued");
  assert.deepEqual(duplicate, first);
  assert.deepEqual(restart().status(id, buyer.id), first);
  assert.equal(calls.issue.length, 1);
  const { op, key } = calls.issue[0];
  assert.equal(key, "purchase-" + id.split(".").at(-1));
  assert.equal(op.purchase_id, id);
  assert.equal(op.method, "steam");
  assert.equal(op.policy_id, original.record.policy_id);
  assert.equal(op.to, buyer.id);
  assert.equal(op.amount, "30");
  assert.equal(service.confirmed(op), false);
  assert.deepEqual(Object.keys(op).sort(),
    ["actor", "amount", "from", "kind", "method", "policy_id", "purchase_id", "to"]);
  assert.ok(!JSON.stringify({ op, first }).includes(reference));
  assert.deepEqual(Object.keys(first).sort(), ["purchase_id", "status", "tx_id"]);
});

test("oracle: stale quotes become query-only before or during a hosted return", async t => {
  const { service, original, buyer, id, product, calls, advance } = await fixture(t);
  await service.start(original);
  await service.returned(id, buyer.id);
  const { canCapture } = calls.check[0].flags;
  assert.equal(canCapture(), true);
  product.amount = "50";
  assert.equal(canCapture(), false);
  await service.returned(id, buyer.id);
  assert.deepEqual(calls.check[1].flags, {});
  product.amount = "30";
  advance(100);
  await service.returned(id, buyer.id);
  assert.deepEqual(calls.check[2].flags, {});
  assert.equal(calls.issue.length, 0);
});

test("oracle: lost issuance and reversal acknowledgments recover even if the last retry crosses the window", async t => {
  const { service, original, id, buyer, calls, state, restart, advance } = await fixture(t);
  await service.start(original);
  state.status = "confirmed";
  state.issueTimeout = true;
  await assert.rejects(service.returned(id, buyer.id), unavailable);
  assert.equal(service.status(id, buyer.id).status, "confirmed");
  state.status = "reversed";
  state.reverseTimeout = true;
  advance(999);
  await assert.rejects(restart().refresh(id), unavailable);
  assert.equal(calls.issue.length, 1);
  const reversing = service.status(id, buyer.id);
  assert.equal(reversing.status, "reversing");
  state.reverseTimeout = false;
  advance(1);
  const restored = restart();
  const final = await restored.refresh(id);
  assert.equal(final.status, "reversed");
  assert.equal(final.tx_id, reversing.tx_id);
  assert.notEqual(final.tx_id, final.reversal_tx_id);
  assert.deepEqual(await restored.refresh(id), final);
  assert.deepEqual(await restored.start(original), final);
  assert.equal(calls.reverse.length, 2);
  assert.deepEqual(calls.reverse[0], calls.reverse[1]);
  assert.equal(restored.reversed(id, graph("issuance")), false);
});

test("oracle: refund prior to issuance cannot cause new minting under a lost reply", async t => {
  const { service, original, id, state, restart, calls } = await fixture(t);
  await service.start(original);
  state.status = "confirmed";
  state.offline = true;
  await assert.rejects(service.refresh(id), unavailable);
  state.status = "reversed";
  state.reason = "refund";
  state.offline = false;
  const saved = restart();
  assert.deepEqual(await saved.refresh(id), { purchase_id: id, status: "failed" });
  state.status = "confirmed";
  assert.equal((await saved.refresh(id)).status, "failed");
  assert.equal(calls.issue.length, 1);
  assert.equal(calls.reverse.length, 0);
});

test("oracle: forged result denied, signed issuance recovered, late reversal cannot reach true funds", async t => {
  const { service, original, id, state, restart, calls, advance } = await fixture(t);
  await service.start(original);
  state.status = "confirmed";
  state.badSignature = true;
  await assert.rejects(service.refresh(id), unavailable);
  assert.equal(service.status(id, original.record.buyer).tx_id, undefined);
  const saved = restart();
  const issued = await saved.refresh(id);
  assert.equal(issued.status, "issued");
  assert.equal(calls.issue.length, 1);
  advance(1000);
  state.status = "reversed";
  assert.deepEqual(await saved.refresh(id), issued);
  assert.equal(calls.reverse.length, 0);
});

test("oracle: a second adapter uses the same boundary and its own method window", async t => {
  const { service, signed, query, state, advance, calls } = await fixture(t);
  const original = await signed(service.quote({ ...query, method: "other" }));
  const { purchase_id } = await service.start(original);
  state.status = "confirmed";
  assert.equal((await service.refresh(purchase_id)).status, "issued");
  assert.equal(calls.issue[0].op.method, "other");
  advance(1000);
  state.status = "reversed";
  state.reason = "fraud";
  assert.equal((await service.refresh(purchase_id)).status, "reversed");
  assert.equal(calls.reverse.length, 1);
});
