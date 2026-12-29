import assert from "node:assert/strict";
import test from "node:test";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = p => ({ mode: "direct", signer: p.id, principal: p.id });

async function fixture(t) {
  const { owner, buyer, currency, actors, env, authority, object, resolve } = await purchaseFixture(t);
  const { unit } = currency;
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], receipt_ms: 1 };
  const seller = await signer();
  const actor = actors.get(unit);
  const issue = { kind: "issuance", actor: direct(owner), from: "issuance", to: buyer.id, amount: "9" };
  assert.equal((await currency.submit(await proposal(unit, "fund", [issue], [owner]))).status, "settled");
  const hold = { kind: "hold", hold_id: "package", custodian: "escrow", conditions: "private-delivery",
    expires: Date.now() + 60_000, on_expiry: "refund", from: buyer.id, to: seller.id, amount: "9", actor: direct(buyer) };
  const funding = await currency.submit(await proposal(unit, "hold", [hold], [buyer]));
  assert.equal(funding.status, "settled", funding.reason);
  const release = (n, amount) => proposal(unit, n, [{ kind: "release", actor: { ...direct(owner), capability_id: "admin" },
    rationale: "delivery", from: buyer.id, to: seller.id, hold_id: hold.hold_id, amount }], [owner]);
  async function evidence(p, tx, action, idempotency_key, more) {
    const record = { unit, tx_id: tx.tx_id, account: p.id, idempotency_key, valid_until: Date.now() + 60_000,
      digest: (await currency.verify(tx.tx_id)).digest, ...more };
    return { record, signature: await sign(p.key, action, record) };
  }
  const confirm = async (tx, next, p = buyer) => currency.after(await evidence(p, tx, "after",
    "confirm-" + next.intent.idempotency_key, { next_intent: commitment("intent", next.intent) }));
  return { buyer, owner, seller, currency, funding, actor, authority, object, resolve, release, evidence, confirm };
}

test("#32569 a second escrow phase requires the exact prior owner receipt and whole next intent", async t => {
  const { buyer, owner, seller, currency, funding, authority, object, resolve, release, confirm } = await fixture(t);
  const next = await release("first", "4");
  const missing = await currency.submit(next);
  assert.equal(missing.reason, "missing-phase-confirmation");
  await confirm(funding, next, seller);
  assert.deepEqual(await currency.submit(next), missing);
  assert.equal((await currency.hold("package")).remaining, "9");
  assert.equal((await currency.account(seller.id)).available, "0");
  const first = await confirm(funding, next);
  assert.equal(first.record.detail.late, true);
  assert.equal((await currency.submit(await release("other", "4"))).reason, "missing-phase-confirmation");
  const partial = await currency.submit(next);
  assert.equal(partial.status, "settled", partial.reason);
  assert.deepEqual(partial.phases, [{ hold_id: "package", previous: funding.tx_id, after: first.hash }]);
  assert.equal(partial.receipt.class, "B");
  const last = await release("second", "5");
  assert.equal((await currency.submit(last)).reason, "missing-phase-confirmation");
  const second = await confirm(partial, last);
  const paid = await currency.submit(last);
  assert.deepEqual(paid.phases, [{ hold_id: "package", previous: partial.tx_id, after: second.hash }]);
  assert.deepEqual(await currency.submit(last), paid);
  assert.equal((await currency.account(seller.id)).available, "9");
  assert.equal((await currency.account(buyer.id)).available, "0");
  assert.equal((await currency.hold("package")).remaining, "0");
  await currency.checkpoint();
  const graph = await object((await currency.verify(paid.tx_id)).recording);
  const options = { unit: currency.unit, operator: owner.id, authority: authority.id, tx_id: paid.tx_id, resolve };
  const valid = await verifyRecording(graph, { ...options, lookup: (_, tx) => currency.verify(tx) });
  assert.equal(valid.verified, true, JSON.stringify(valid.elements));
  const broken = await verifyRecording(graph, { ...options, lookup: async (_, tx) => {
    const proof = await currency.verify(tx);
    if (tx === partial.tx_id) proof.receipts = [];
    return proof;
  } });
  assert.equal(broken.verified, false);
});

test("#32569 receipt evidence cannot occupy the nonce of any system settlement", async t => {
  const { buyer, funding, actor, evidence } = await fixture(t);
  const prior = actor.tip();
  for (const prefix of ["ctr", "cyc", "purchase", "reverse", "fx-give", "fx-take", "marketesc"]) {
    const nonce = prefix + "-" + "f".repeat(64);
    for (const [action, fields] of [["after", { next_intent: commitment("intent", {}) }],
      ["contest", { rationale: "unexpected" }], ["escalate", { target: "site" }]]) {
      const proof = await evidence(buyer, funding, action, nonce, fields);
      const response = await actor.fetch(new Request("https://ledger.internal/", { method: "POST",
        body: JSON.stringify({ unit: funding.unit, op: action, value: proof }) }));
      assert.equal(response.status, 400);
    }
    assert.equal(actor.read("SELECT 1 FROM ledger_nonce WHERE nonce=?", nonce), undefined);
  }
  assert.deepEqual(actor.tip(), prior);
});

test("#34426 public phase verification follows the exact predecessor from the signed release", async t => {
  const { owner, currency, funding, object, resolve, release, confirm } = await fixture(t);
  const first = await release("one", "4");
  await confirm(funding, first);
  const prior = await currency.submit(first);
  const next = await release("two", "5");
  await confirm(prior, next);
  const paid = await currency.submit(next);
  assert.equal(paid.status, "settled");
  await currency.checkpoint();
  const reads = [];
  const verify = previous => verifyPublicPayment({
    unit: currency.unit, tx_id: paid.tx_id, operator: owner.id,
    resolveName: async name => (await resolve(name)).binding,
    readBlob: async id => (await object(id)).bytes,
    async lookup(unit, id) {
      assert.equal(unit, currency.unit);
      reads.push(id);
      if (id === paid.tx_id) return currency.verify(id);
      assert.equal(id, prior.tx_id);
      return previous();
    },
  });
  const result = await verify(() => currency.verify(prior.tx_id));
  assert.equal(result.verified, true, JSON.stringify(result.elements));
  assert.deepEqual(reads, [paid.tx_id, prior.tx_id]);
  for (const [expected, previous] of [
    ["missing", () => null],
    ["missing", () => { throw Error("offline"); }],
    ["broken", () => currency.verify(funding.tx_id)],
    ["broken", () => currency.verify(paid.tx_id)],
    ["broken", async () => ({ ...await currency.verify(prior.tx_id), receipts: [] })],
  ]) {
    const invalid = await verify(previous);
    assert.equal(invalid.verified, false);
    assert.equal(invalid.elements.checkpoint, "verified");
    assert.equal(invalid.elements.outputs, expected);
  }
});
