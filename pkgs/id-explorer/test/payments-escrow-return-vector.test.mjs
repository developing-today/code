import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { escrowReturn, escrowReturns } from "../src/payments/escrow-return.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { issuanceTrace } from "../src/payments/issuance-trace.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { reversalOps } from "../src/payments/provisional-reversal.mjs";
import { createRecording, recordingObject } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "provisional", trueUnit = "credits";
const id = value => commitment("return-test", value);
const first = id("first"), second = id("second");
const order = id("order"), terms = id("terms");
const agreement = commitment("escrow-agreement", { order, terms });
const hold_id = "escrow-" + agreement.split(".").at(-1);

// Real signed prefix, checkpoint and graph records. Only the ledger's
// synchronous read projection and the provider decision are doubles.
async function fixture() {
  const [owner, authority, buyer, seller] = await Promise.all(Array.from({ length: 4 }, signer));
  const pin = { namespace: id("registry"), owner: owner.id, provisional: unit, currency: trueUnit };
  const record = { ...pin, label: "Pending", currencyLabel: "Credits", windows: { steam: 86_400_000 },
    trusted: [{ recipient: seller.id, purposes: ["gear"] }], transferable: false };
  const policy = await verifyProvisionalPolicy({ record, signature: await sign(owner.key, "provisional-policy", record) }, pin);
  const live = { operator: owner.id, issuer: owner.id, revocation: "operator", transferable: false,
    operator_capability: "admin", authority: authority.id, provisional_policy: policy.id, currency_id: id("currency") };
  const journal = [], recordings = [], transactions = new Map(), checkpoints = new Map(), lookups = new Map();
  let checkpoint, issued = 0n, pooled = 0n;
  async function append(op, key, lines, extras = {}) {
    const at = Date.now(), actor = { mode: "direct", signer: key.id, principal: key.id };
    if (["release", "refund"].includes(op.kind)) actor.capability_id = "admin";
    const proof = await proposal(unit, "step-" + journal.length, [{ ...op, actor }], [key]);
    const { intent } = proof, intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: intent_hash });
    const common = { unit, authority: authority.id, at };
    const outputs = lines.map(([account, amount, balance = "available", kind = op.kind]) => {
      if (account === "issuance") issued += BigInt(amount);
      if (account === "escrow") pooled += BigInt(amount);
      return { account, kind, balance, amount: String(amount) };
    });
    const receipt = receiptPolicy(intent.ops, at, {});
    const record = { ...common, tx_id, intent_hash, submission_id: intent.submission_id,
      status: "settled", reason: null, outputs, receipt, currency_id: live.currency_id, ...extras };
    const signature = await sign(authority.key, "outputs", record);
    const tx = { ...record, ops: intent.ops, signature };
    transactions.set(tx_id, tx);
    async function entry(state, detail) {
      const row = { ...common, tx_id, seq: journal.length + 1, previous: journal.at(-1)?.hash ?? null, state, detail };
      const event = { record: row, signature: await sign(authority.key, "event", row) };
      event.hash = commitment("entry", event);
      journal.push(event);
      return event;
    }
    await entry("proposed", { submission_id: intent.submission_id, intent_hash, proposal_hash: commitment("proposal", proof) });
    await entry("authorized", { actors: [actor] });
    const settlement = await entry("settled", { result_hash: commitment("result", { record, signature }), reason: null });
    const anchor = { ...common, operator: owner.id, count: journal.length, tip: settlement.hash,
      previous: checkpoint?.binding.target ?? null, issuance: String(issued), revoked: "0", escrow: String(pooled) };
    checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    const name = "u-" + owner.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + anchor.count;
    checkpoint.binding = { name, target, namespaceId: pin.namespace, claimId: id("claim") };
    checkpoints.set(name, checkpoint);
    const signed = await createRecording({ tx, proposal: proof, settlement, checkpoint, secret: authority.key });
    const object = recordingObject(signed);
    recordings.push(object);
    const receipts = receipt.parties.map(account => ({ account, state: "pending", evidence: null, contested: false }));
    lookups.set(tx_id, { record, signature, digest: signed.record.digest, recording: object.id, policy: receipt,
      receipts, contests: [], appeals: [] });
    return tx_id;
  }
  for (const [purchase_id, amount] of [[first, "40"], [second, "60"]]) {
    await append({ kind: "purchase-issuance", from: "issuance", to: buyer.id, purchase_id,
      method: "steam", policy_id: policy.id, amount }, owner, [["issuance", -BigInt(amount)], [buyer.id, amount]]);
  }
  const market = { order, buyer: buyer.id, seller: seller.id, amount: "100", purpose: "gear",
    listing: id("listing"), fees: { flat: "0", bps: 0 }, fee: "0" };
  const deadlines = { expires: Date.now() + 100_000, on_expiry: "refund" };
  const escrow = { agreement, terms, hold_id, ...deadlines };
  const common = { hold_id, order_id: order, listing_id: market.listing, from: buyer.id };
  const reserve = { ...common, kind: "hold", to: seller.id, custodian: "escrow", amount: "100",
    conditions: agreement, ...deadlines };
  const funding = await append(reserve, buyer, [[buyer.id, -100], ["escrow", 100, "held"]],
    { market, escrow: { ...escrow, milestone: null, evidence: null, reason: null } });
  const fact = { milestone: "first", evidence: id("delivery"), reason: "delivery" };
  const tx_id = await append({ ...common, kind: "release", amount: "20", to: seller.id, fee: "0", rationale: "delivery" },
    owner, [["escrow", -20, "held"], [seller.id, 20], ["fees", 0, "available", "fee"]],
    { market, escrow: { ...escrow, ...fact } });
  const saved = { agreement, funding, settled: [{ ...fact, kind: "release", amount: "20", fee: "0", tx_id }] };
  const hold = { ...reserve, owner: buyer.id, beneficiary: seller.id, state: "open", remaining: "80" };
  const history = () => issuanceTrace({ unit, trueUnit, operator: owner.id, authority: authority.id,
    journal, checkpoint, recordings, resolve: name => checkpoints.get(name),
    lookup: (name, key) => name === unit && lookups.get(key), entitlements: () => [] });
  const trace = await history(), evidence = trace.byPurchase(first).recording;
  const service = { policy, trace, reversed: (purchase, issuance) => purchase === first && issuance === evidence };
  const book = { unit, env: { LEDGER_UNITS: { [unit]: live, [trueUnit]: { issuer: owner.id } },
    CURRENCY_REGISTRY: { policy: name => name === unit && live },
    PROVISIONAL_UNITS: { [unit]: service } }, tip: () => checkpoint.record,
    load: key => key === "order-escrow:" + order && saved, hold: key => key === hold_id && hold,
    transaction: key => transactions.get(key) };
  async function post(step) {
    await append({ ...common, kind: "refund", to: buyer.id, amount: step.amount, fee: "0", rationale: step.reason },
      owner, [["escrow", -BigInt(step.amount), "held"], [buyer.id, step.amount]], { market, escrow: { ...escrow, ...step } });
    service.trace = await history();
  }
  return { book, buyer, seller, live, trace, service, evidence, saved, hold, post };
}

test("#32905 a mixed order returns open principal once, then cascades only the reversed purchase", async () => {
  const { book, buyer, seller, live, trace, service, evidence, post } = await fixture();
  assert.throws(() => reversalOps(trace, first, live));
  const step = escrowReturn(book, first, hold_id);
  assert.ok(Object.isFrozen(step));
  assert.deepEqual(step, { order, agreement, hold_id, kind: "refund", amount: "80", milestone: "order-return",
    reason: "purchase-reversal", evidence, purchase_id: first, checkpoint: trace.checkpoint, exposure: "32" });
  assert.deepEqual(escrowReturns(book, first), [step]);
  await post(step);
  assert.throws(() => escrowReturn(book, first, hold_id));
  assert.deepEqual(escrowReturns(book, first), []);
  const ops = reversalOps(service.trace, first, live);
  assert.ok(ops.every(op => op.purchase_id === first && op.issuance === evidence && op.to === "revoked"));
  assert.deepEqual(Object.fromEntries(ops.map(op => [op.from, op.amount])), { [buyer.id]: "32", [seller.id]: "8" });
  const other = service.trace.plan(second);
  assert.deepEqual(Object.fromEntries(other.balances.map(row => [row.account, row.amount])),
    { [buyer.id]: "48", [seller.id]: "12" });
  assert.equal(other.revoked, "0");
  assert.equal(other.exchanged, "0");
});

test("#32905 stale or copied evidence, unknown orders and ambiguous reversal responses never authorize returns", async () => {
  const { book, trace, service, saved, hold } = await fixture();
  const attempt = () => escrowReturn(book, first, hold_id);
  assert.throws(() => escrowReturn({ ...book, env: { ...book.env, CURRENCY_REGISTRY: null } }, first, hold_id));
  const frozen = { policy: () => ({ ...book.env.LEDGER_UNITS[unit], currency_frozen: true }) };
  assert.throws(() => escrowReturn({ ...book, env: { ...book.env, CURRENCY_REGISTRY: frozen } }, first, hold_id));
  assert.throws(() => escrowReturn(book, second, hold_id));
  assert.throws(() => escrowReturn(book, first, "other"));
  assert.throws(() => escrowReturn({ ...book, unit: trueUnit }, first, hold_id));
  assert.throws(() => escrowReturn(book, first, hold_id, trace.byPurchase(first).at + 86_400_000));
  assert.throws(() => escrowReturn({ ...book, tip: () => ({ count: trace.count, tip: id("stale") }) }, first, hold_id));
  service.trace = { ...trace };
  assert.throws(attempt);
  service.trace = trace;
  const decide = service.reversed;
  for (const answer of [() => false, () => "reversing", async () => true, () => { throw Error("offline"); }]) {
    service.reversed = answer;
    assert.throws(attempt);
  }
  service.reversed = decide;
  assert.ok(attempt());
  for (const patch of [{ custodian: hold.owner }, { owner: hold.beneficiary }, { conditions: id("other") },
    { remaining: "79" }, { order_id: id("other") }, { purchase_id: first }]) {
    assert.throws(() => escrowReturn({ ...book, hold: () => ({ ...hold, ...patch }) }, first, hold_id));
  }
  const tx = book.transaction(saved.funding);
  tx.escrow.terms = id("unrelated");
  assert.throws(attempt);
  tx.escrow.terms = terms;
  saved.funding = saved.settled[0].tx_id;
  assert.throws(attempt);
});
