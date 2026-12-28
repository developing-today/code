import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { issuanceTrace } from "../src/payments/issuance-trace.mjs";
import { createRecording, recordingObject } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "store-credit", trueUnit = "base";
const policy_id = commitment("owner-policy", 1);
const direct = key => ({ mode: "direct", signer: key.id, principal: key.id });
const purchase = id => commitment("purchase", id);

// Independent signed history vectors exercise the real recording producer
// and verifier. The replay receives only graph files and signed evidence.
async function history() {
  const [owner, authority, buyer, other] = await Promise.all(Array.from({ length: 4 }, signer));
  const journal = [], recordings = [], checked = new Map(), lookups = new Map();
  let checkpoint, issued = 0n, revoked = 0n, escrow = 0n;
  async function append(op, key, lines) {
    const at = Date.now(), actor = op.actor ?? direct(key);
    const proof = await proposal(unit, "op-" + journal.length, [{ ...op, actor }], [key]);
    const { intent } = proof;
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: intent_hash });
    const common = { unit, authority: authority.id, at };
    const outputs = lines.map(([account, delta, balance = "available", kind = op.kind]) => {
      if (account === "issuance") issued -= BigInt(delta);
      if (account === "revoked") revoked += BigInt(delta);
      if (account === "escrow") escrow += BigInt(delta);
      return { account, kind, balance, amount: String(delta) };
    });
    const receipt = receiptPolicy(intent.ops, at, {});
    const record = { ...common, tx_id, intent_hash, submission_id: intent.submission_id,
      status: "settled", reason: null, outputs, receipt, proposal_hash: commitment("proposal", proof) };
    const signature = await sign(authority.key, "outputs", record);
    const tx = { ...record, ops: intent.ops, signature };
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
      previous: checkpoint?.binding.target ?? null, issuance: String(-issued),
      revoked: String(revoked), escrow: String(escrow) };
    checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    const name = "u-" + owner.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + anchor.count;
    checkpoint.binding = { name, target, namespaceId: commitment("namespace", owner.id), claimId: commitment("claim", owner.id) };
    checked.set(name, checkpoint);
    const signed = await createRecording({ tx, proposal: proof, settlement, checkpoint, secret: authority.key });
    const object = recordingObject(signed);
    recordings.push(object);
    const receipts = receipt.parties.map(account => ({ account, state: receipt.class === "C" ? "not-expected" : "pending",
      evidence: null, contested: false }));
    lookups.set(tx_id, { record, signature, digest: signed.record.digest, recording: object.id, policy: receipt,
      receipts, contests: [], appeals: [] });
    return object.id;
  }
  const issue = (id, amount) => append({ kind: "purchase-issuance", from: "issuance", to: buyer.id,
    purchase_id: purchase(id), method: "shop", policy_id, amount }, owner,
  [["issuance", -BigInt(amount)], [buyer.id, amount]]);
  const a = await issue("a", "9"), b = await issue("b", "11");
  const link = { purchase_id: purchase("a"), issuance: a, exchange_id: commitment("exchange", 1),
    hold_id: "fx-give-1", amount: "7", from: buyer.id };
  const reserve = (fields = {}) => {
    const hold = { ...link, kind: "hold", to: owner.id, custodian: "escrow", conditions: "private", ...fields };
    return append(hold, buyer, [[buyer.id, -BigInt(hold.amount)], ["escrow", hold.amount, "held"]]);
  };
  const convert = (fields = {}) => {
    const op = { ...link, kind: "conversion", to: "revoked", target_unit: trueUnit, ...fields };
    return append(op, owner, [["escrow", -BigInt(op.amount), "held"], ["revoked", op.amount]]);
  };
  const refund = (fields = {}) => {
    const op = { kind: "refund", from: buyer.id, to: buyer.id, hold_id: link.hold_id, amount: link.amount, ...fields };
    return append(op, owner, [["escrow", -BigInt(op.amount), "held"], [op.to, op.amount]]);
  };
  const trace = exchange => issuanceTrace({ unit, trueUnit, operator: owner.id, authority: authority.id,
    journal, checkpoint, recordings, exchange, entitlements: () => [],
    lookup: (_, key) => lookups.get(key), resolve: name => checked.get(name) });
  return { owner, buyer, other, a, b, link, reserve, refund, convert, trace, recordings, append };
}

test("#32556 a targeted hold reserves one purchase and settles from escrow only on exchange proof", async () => {
  const { buyer, owner, link, recordings, reserve, convert, trace } = await history();
  await reserve();
  const text = new TextDecoder().decode(recordings.at(-1).bytes);
  assert.ok(!text.includes("private"));
  const leg = JSON.parse(text).record.legs[0];
  assert.deepEqual(leg, { ...link, kind: "hold", to: owner.id, actor: direct(buyer) });
  const locked = await trace();
  assert.deepEqual(locked.plan(purchase("a")).held, [{ account: buyer.id, hold_id: link.hold_id, amount: "7" }]);
  assert.deepEqual(locked.plan(purchase("a")).balances, [{ account: buyer.id, amount: "2" }]);
  assert.deepEqual(locked.plan(purchase("b")).held, []);
  assert.deepEqual(locked.plan(purchase("b")).balances, [{ account: buyer.id, amount: "11" }]);
  const finished = await convert();
  await assert.rejects(trace());
  await assert.rejects(trace(() => false));
  const verified = await trace(({ recording, leg, purchase_id, amount }) =>
    recording === finished && leg.exchange_id === link.exchange_id && leg.issuance === link.issuance &&
    leg.actor.signer === owner.id && leg.hold_id === link.hold_id && leg.target_unit === trueUnit &&
    leg.from === buyer.id && purchase_id === link.purchase_id && amount === link.amount);
  const final = verified.plan(purchase("a"));
  assert.equal(final.exchanged, "7");
  assert.equal(final.revoked, "0");
  assert.deepEqual(final.held, []);
  assert.deepEqual(final.balances, locked.plan(purchase("a")).balances);
  assert.deepEqual(verified.plan(purchase("b")), locked.plan(purchase("b")));
  await convert();
  await assert.rejects(trace(() => true));
});

test("#32556 refund restores the original purchase, and neither hold nor exchange ID can be spent again", async () => {
  const { reserve, refund, trace, convert, link } = await history();
  const before = await trace();
  await reserve();
  await refund();
  const restored = await trace();
  for (const name of ["a", "b"]) assert.deepEqual(restored.plan(purchase(name)), before.plan(purchase(name)));
  await convert();
  await assert.rejects(trace(() => true));
  const fresh = await history();
  await fresh.reserve();
  await fresh.refund();
  await fresh.reserve({ hold_id: link.hold_id + "-other" });
  await assert.rejects(fresh.trace());
});

test("#32556 even signed output sets cannot redirect escrow to another holder, purchase or exchange", async () => {
  for (const change of [
    f => ({ from: f.other.id }), f => ({ purchase_id: purchase("b"), issuance: f.b }),
    f => ({ issuance: f.b }), () => ({ exchange_id: commitment("exchange", 2) }),
    () => ({ target_unit: "other" }), () => ({ hold_id: "elsewhere" }), () => ({ amount: "6" }),
  ]) {
    const f = await history();
    await f.reserve();
    await f.convert(change(f));
    await assert.rejects(f.trace(() => true));
  }
  const release = await history();
  await release.reserve();
  await release.refund({ kind: "release", to: release.owner.id });
  await assert.rejects(release.trace());
  const partial = await history();
  await partial.reserve();
  await partial.refund({ amount: "1" });
  await assert.rejects(partial.trace());
});

test("#32556 typed hold links and escrow postings are mandatory even with other available funds", async () => {
  const wrong = await history();
  await wrong.reserve({ issuance: wrong.b });
  await assert.rejects(wrong.trace());
  const excess = await history();
  await excess.reserve({ amount: "10" });
  await assert.rejects(excess.trace());
  const incomplete = await history();
  await assert.rejects(incomplete.reserve({ exchange_id: "unknown" }));
  const available = await history();
  const { link, owner, buyer } = available;
  await assert.rejects(available.append({ ...link, kind: "conversion", to: "revoked", target_unit: trueUnit },
    owner, [[buyer.id, "-7"], ["revoked", "7"]]));
});
