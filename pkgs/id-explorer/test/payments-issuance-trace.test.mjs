import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { issuanceTrace, isIssuanceTrace } from "../src/payments/issuance-trace.mjs";
import { createRecording, recordingObject } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "store-credit", trueUnit = "base";
const policy_id = commitment("owner-policy", 1);
const direct = key => ({ mode: "direct", signer: key.id, principal: key.id });
const purchase = id => commitment("purchase", id);
const byAccount = plan => Object.fromEntries(plan.balances.map(row => [row.account, row.amount]));

// Independent signed history vectors exercise the real recording producer
// and verifier. The replay receives only graph files and signed evidence.
async function history() {
  const [owner, authority, buyer, store, vendor] = await Promise.all(Array.from({ length: 5 }, signer));
  const journal = [], recordings = [], checked = new Map(), lookups = new Map();
  let checkpoint, issued = 0n, revoked = 0n, escrow = 0n;
  async function append(op, key, lines, extras = {}, chains = []) {
    const at = Date.now(), actor = op.actor ?? direct(key);
    const proof = await proposal(unit, "op-" + journal.length, [{ ...op, actor }], [key], { chains });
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
      status: "settled", reason: null, outputs, receipt, ...extras };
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
    return { tx_id, recording: object.id };
  }
  const issue = (id, amount) => append({ kind: "purchase-issuance", from: "issuance", to: buyer.id,
    purchase_id: purchase(id), method: "shop", policy_id, amount }, owner,
  [["issuance", -BigInt(amount)], [buyer.id, amount]]);
  async function charge(from, to, amount, { fee = "0", entitlement_id, address = to.id, extras } = {}) {
    const grant = { unit, issuer: from.id, delegate: to.id, parent: null, path: ["shop"],
      id: "spend", kinds: ["charge"], per_tx: amount, total: amount, depth: 0, valid_until: Date.now() + 300_000 };
    const chain = [{ grant, signature: await sign(from.key, "grant", grant) }];
    const actor = { mode: "delegated", signer: to.id, principal: from.id,
      chain_hash: commitment("chain", chain), capability_id: grant.id };
    return append({ kind: "charge", actor, from: from.id, to: to.id, amount, fee,
      ...(entitlement_id && { entitlement_id }) }, to, [[from.id, -BigInt(amount)], [address, BigInt(amount) - BigInt(fee)],
    ["fees", fee, "available", "fee"]], extras, [chain]);
  }
  const debit = (from, amount, id, issuance, fields = {}) =>
    append({ kind: "revocation", actor: { ...direct(owner), capability_id: "admin" },
      from, to: "revoked", amount, purchase_id: purchase(id), issuance, ...fields },
      owner, [[from, -BigInt(amount)], ["revoked", amount]]);
  const input = () => ({ unit, trueUnit, operator: owner.id, authority: authority.id, journal, checkpoint,
    recordings: [...recordings].reverse(), lookup: (_, id) => lookups.get(id),
    resolve: name => checked.get(name), entitlements: () => [] });
  return { owner, buyer, store, vendor, append, issue, charge, debit, input };
}

test("#32556 trace downstream spending, fees and entitlements without reaching true-currency exchanges", async () => {
  const { buyer, store, vendor, owner, issue, charge, debit, input } = await history();
  const source = await issue(1, "101");
  const entitlement = commitment("entitlement", 1);
  const sale = await charge(buyer, store, "61", { fee: "1", entitlement_id: entitlement });
  await charge(store, vendor, "20");
  const first = await issuanceTrace(input());
  assert.equal(isIssuanceTrace(first), true);
  assert.equal(isIssuanceTrace({ ...first }), false);
  assert.deepEqual(first.byBuyer(buyer.id), [first.byPurchase(purchase(1))]);
  assert.equal(first.byPurchase(purchase(1)).policy_id, policy_id);
  assert.equal(first.byPurchase(purchase(1)).method, "shop");
  assert.deepEqual(first.byBuyer(vendor.id), []);
  assert.deepEqual(first.plan(purchase(1)).entitlements, [{ id: entitlement, recording: sale.recording,
    purchase_id: purchase(1), issuance: source.recording }]);
  const exchange_id = commitment("owner-exchange", 1);
  await debit(store.id, "10", 1, source.recording, { kind: "conversion", target_unit: trueUnit, exchange_id });
  await debit(vendor.id, "5", 1, source.recording, { entitlement_id: entitlement });
  await assert.rejects(issuanceTrace(input()));
  await assert.rejects(issuanceTrace({ ...input(), exchange: () => false }));
  const exchange = ({ leg, amount, purchase_id }) => leg.actor.signer === owner.id &&
    leg.exchange_id === exchange_id && amount === "10" && purchase_id === purchase(1);
  const latest = await issuanceTrace({ ...input(), exchange });
  assert.notEqual(latest.tip, first.tip);
  const plan = latest.plan(purchase(1));
  assert.deepEqual(byAccount(plan), { [buyer.id]: "40", [store.id]: "30", [vendor.id]: "15", fees: "1" });
  assert.equal(plan.exchanged, "10");
  assert.equal(plan.revoked, "5");
  assert.deepEqual(plan.entitlements, []);
  assert.equal(first.plan(purchase(1)).entitlements.length, 1);
  assert.throws(() => { plan.balances[0].amount = "100"; });
  await debit("fees", "1", 1, source.recording);
  const final = (await issuanceTrace({ ...input(), exchange })).plan(purchase(1));
  assert.equal(final.revoked, "6");
  assert.equal(byAccount(final).fees, undefined);
});

test("#32556 mixed purchases allocate proportionally and compensation restores the historical split", async () => {
  const { buyer, store, owner, issue, charge, append, input } = await history();
  await issue("a", "4");
  await issue("b", "6");
  const sale = await charge(buyer, store, "5");
  const mixed = await issuanceTrace(input());
  assert.deepEqual(mixed.byBuyer(buyer.id).map(p => p.purchase_id), [purchase("a"), purchase("b")]);
  assert.deepEqual(byAccount(mixed.plan(purchase("a"))), { [buyer.id]: "2", [store.id]: "2" });
  assert.deepEqual(byAccount(mixed.plan(purchase("b"))), { [buyer.id]: "3", [store.id]: "3" });
  await append({ kind: "reversal", reversal_of: sale.tx_id, amount: "5", from: store.id, to: buyer.id }, owner,
    [[buyer.id, "5"], [store.id, "-5"], ["fees", "0"]]);
  const restored = await issuanceTrace(input());
  assert.deepEqual(byAccount(restored.plan(purchase("a"))), { [buyer.id]: "4" });
  assert.deepEqual(byAccount(restored.plan(purchase("b"))), { [buyer.id]: "6" });
});

test("#32556 unresolved holds stay separate and an unreachable reversal never invents funds", async () => {
  const { buyer, store, vendor, owner, issue, charge, append, input } = await history();
  await issue(1, "10");
  const hold = { hold_id: "h1", from: buyer.id, to: store.id, amount: "4" };
  await append({ ...hold, kind: "hold" }, buyer, [[buyer.id, "-4"], ["escrow", "4", "held"]]);
  const locked = (await issuanceTrace(input())).plan(purchase(1));
  assert.deepEqual(locked.held, [{ account: buyer.id, hold_id: "h1", amount: "4" }]);
  await append({ ...hold, kind: "release" }, owner, [["escrow", "-4", "held"], [store.id, "4"]]);
  const sale = await charge(buyer, store, "6");
  await charge(store, vendor, "10");
  const debt = { from: store.id, to: buyer.id, amount: "6", reversal_of: sale.tx_id };
  await append({ ...debt, kind: "reversal" }, owner, [], { obligations: [{ ...debt, reason: "unreachable" }] });
  const pending = (await issuanceTrace(input())).plan(purchase(1));
  assert.deepEqual(pending.held, []);
  assert.deepEqual(byAccount(pending), { [vendor.id]: "10" });
});

test("#32556 a rotated app receives into the first treasury only under historical binding proof", async t => {
  const { owner, store, vendor, buyer, issue, charge, input } = await history();
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const app = commitment("app", "store"), namespace = commitment("ns", "shop");
  const publisher = await signer();
  const registry = new AppBindings(ctx.storage, { operator: owner.id, publisher: () => publisher.id });
  for (const [i, key] of [store, vendor].entries()) {
    const record = { action: i ? "rotate" : "bind", app, namespace, world: commitment("world", "store"),
      path: ["store"], key: key.id, publisher: publisher.id, version: i + 1, custody: "self-hosted",
      previous: registry.head(app)?.id ?? null, at: Date.now() };
    await registry.commit({ record, signature: await sign(publisher.key, "app-binding", record) });
  }
  const binding_id = registry.head(app).id;
  await issue(1, "8");
  await charge(buyer, vendor, "3", { address: store.id,
    extras: { app_bindings: [{ app, key: vendor.id, binding_id, version: 2 }] } });
  await assert.rejects(issuanceTrace(input()));
  await assert.rejects(issuanceTrace({ ...input(), treasury: () => false }));
  const treasury = ({ account, key, at, bindings }) => bindings.some(proof =>
    proof.key === key && registry.asOfTime(proof.app, at, proof.binding_id)?.key === key &&
    registry.history(proof.app, 0, 1)[0]?.key === account);
  const trace = await issuanceTrace({ ...input(), treasury });
  assert.deepEqual(byAccount(trace.plan(purchase(1))), { [buyer.id]: "5", [store.id]: "3" });
});

test("#32556 missing or mismatched proof blocks the whole index before a plan can escape", async () => {
  const { buyer, store, issue, charge, input } = await history();
  const issued = await issue("a", "9");
  await charge(buyer, store, "2");
  const facts = input();
  const wrongLog = structuredClone(facts.journal);
  wrongLog[0].record.tx_id = commitment("tx", "forged");
  const wrongFile = structuredClone(facts.recordings);
  wrongFile[0].bytes[1] ^= 0x80;
  for (const mutation of [
    { authority: buyer.id }, { journal: facts.journal.slice(1) }, { journal: wrongLog },
    { recordings: facts.recordings.slice(1) }, { recordings: wrongFile },
    { recordings: [facts.recordings[0], facts.recordings[0]] }, { resolve: () => null },
    { lookup: () => null }, { lookup: () => facts.lookup(unit, issued.tx_id) },
    { entitlements: () => null }, { entitlements: () => ["provider-reference"] },
  ]) await assert.rejects(issuanceTrace({ ...facts, ...mutation }));
  await issue("a", "4");
  await assert.rejects(issuanceTrace(input()));
});

test("#32556 integer tie-breaks are stable and targeted debits cannot consume a different purchase", async () => {
  const { buyer, store, issue, charge, debit, input } = await history();
  const a = await issue("a", "9007199254740993");
  const b = await issue("b", "9007199254740993");
  await charge(buyer, store, "1");
  const first = a.recording < b.recording ? "a" : "b";
  const trace = await issuanceTrace(input());
  assert.equal(byAccount(trace.plan(purchase(first)))[store.id], "1");
  assert.equal(byAccount(trace.plan(purchase(first)))[buyer.id], "9007199254740992");
  await debit(buyer.id, "9007199254740993", first, first === "a" ? a.recording : b.recording);
  await assert.rejects(issuanceTrace(input()));
});
