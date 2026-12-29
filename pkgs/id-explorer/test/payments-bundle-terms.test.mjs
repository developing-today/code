import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { bundleIntent, isBundle, verifyBundle } from "../src/payments/bundle-terms.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";

const unit = "credits";
const transfer = (from, to, amount = "10", fee = "0") =>
  ({ kind: "transfer", ...parties(from, to), contingent: "all", amount, fee });
function parties(from, to) {
  return { from: from.id, to: to.id, actor: { mode: "direct", signer: from.id, principal: from.id } };
}

async function fixture() {
  const [a, b, c, operator] = await Promise.all(Array.from({ length: 4 }, signer));
  const records = new Map(), objects = new Map(), heads = new Map();
  const state = { now: 100, calls: 0, nonces: new Set(), submissions: new Set() };
  async function item(name, from, to) {
    const bytes = new TextEncoder().encode(name);
    const hash = digest(bytes);
    const file = { kind: "file", label: name, size: bytes.length, hash, format: "text", sources: [] };
    const object = descriptor(file);
    objects.set(object, { file, bytes });
    const record = { object, hash, owner: from.id, transferable: true };
    const signed = { record, signature: await sign(operator.key, "test-ownership", record) };
    const provenance = commitment("test-ownership", signed);
    records.set(provenance, signed);
    heads.set(object, { owner: from.id, transferable: true, provenance });
    return { kind: "object-transfer", ...parties(from, to), contingent: "all", object, hash, provenance };
  }
  const trust = {
    unit, now: () => state.now,
    unused: intent => !state.nonces.has(intent.caller + ":" + intent.idempotency_key) &&
      !state.submissions.has(intent.submission_id),
    current: op => {
      if (op.kind === "transfer") return true;
      const head = heads.get(op.object);
      return head?.owner === op.from && head.transferable && head.provenance === op.provenance;
    },
    async provenance(op) {
      const signed = records.get(op.provenance);
      if (!signed) return false;
      const { record, signature } = signed;
      return record.owner === op.from && record.object === op.object && record.hash === op.hash &&
        record.transferable && commitment("test-ownership", signed) === op.provenance &&
        await verifies(operator.id, signature, "test-ownership", record);
    },
    object: op => { state.calls++; return objects.get(op.object); },
  };
  const terms = ops => ({ unit, caller: ops[0].from, idempotency_key: "purchase", submission_id: "trade",
    valid_until: 200, ops });
  async function proposal(ops, patch = {}) {
    const intent = { ...terms(ops), ...patch };
    const required = new Set(ops.flatMap(op => [op.from, op.to]));
    const signatures = await Promise.all([a, b, c].filter(key => required.has(key.id)).map(async key =>
      ({ signer: key.id, signature: await sign(key.key, "intent", intent) })));
    return { intent, signatures };
  }
  return { a, b, c, item, terms, trust, proposal, objects, records, heads, state };
}

test("#32564 three parties sign one ordered mixed intent and its live nonce and submission guards", async () => {
  const { a, b, c, item, trust, proposal, state } = await fixture();
  const ops = [await item("map", a, b), transfer(b, c, "10", "2"), transfer(c, a, "8")];
  const original = await proposal(ops);
  const admitted = await verifyBundle(original, trust);
  assert.equal(admitted.id, commitment("intent", original.intent));
  assert.deepEqual(admitted.intent.ops, ops);
  assert.deepEqual(admitted.parties, [a.id, b.id, c.id].sort());
  assert.deepEqual(admitted.signatures.map(row => row.signer), admitted.parties);
  assert.ok(isBundle(admitted) && admitted.current());
  assert.equal(isBundle({ ...admitted }), false);
  original.signatures.reverse();
  assert.deepEqual(await verifyBundle(original, trust), admitted);
  for (const row of [admitted, admitted.parties, admitted.signatures, admitted.signatures[0],
    admitted.intent, admitted.intent.ops, admitted.intent.ops[0], admitted.intent.ops[0].actor]) {
    assert.ok(Object.isFrozen(row));
  }
  state.nonces.add(a.id + ":purchase");
  assert.equal(admitted.current(), false);
  await assert.rejects(verifyBundle(original, trust));
  state.nonces.clear();
  state.submissions.add("trade");
  assert.equal(admitted.current(), false);
  await assert.rejects(verifyBundle(original, trust));
  state.submissions.clear();
  state.now = original.intent.valid_until;
  assert.equal(admitted.current(), false);
  await assert.rejects(verifyBundle(original, trust));
});

test("#32564 object-only barter binds exact graph IDs, original payloads and current transfer rights", async () => {
  const { a, b, item, trust, proposal, objects, records, heads } = await fixture();
  const left = await item("shield", a, b), right = await item("sword", b, a);
  const trade = await proposal([left, right]);
  const admitted = await verifyBundle(trade, trust);
  assert.deepEqual(admitted.intent.ops, [left, right]);
  assert.ok(admitted.intent.ops.every(op => !Object.hasOwn(op, "amount")));
  const asset = objects.get(right.object);
  objects.set(right.object, { ...asset, file: { ...asset.file, label: "substituted" } });
  await assert.rejects(verifyBundle(trade, trust));
  objects.set(right.object, { ...asset, bytes: new Uint8Array(asset.bytes.length) });
  await assert.rejects(verifyBundle(trade, trust));
  objects.set(right.object, asset);
  const proof = records.get(right.provenance);
  records.set(right.provenance, { ...proof, signature: "0".repeat(128) });
  await assert.rejects(verifyBundle(trade, trust));
  records.set(right.provenance, proof);
  heads.get(left.object).transferable = false;
  assert.equal(admitted.current(), false);
  await assert.rejects(verifyBundle(trade, trust));
  heads.get(left.object).transferable = true;
  heads.get(left.object).owner = b.id;
  assert.equal(admitted.current(), false);
  await assert.rejects(verifyBundle(trade, trust));
});

test("#32564 no participant can authorize a reordered, shortened or repriced proposal or substitute a signature", async () => {
  const { a, b, c, item, trust, proposal, state } = await fixture();
  const approved = await proposal([await item("award", a, b), transfer(a, b, "2"), transfer(b, a, "4")]);
  for (const alter of [
    p => p.intent.ops.reverse(),
    p => p.intent.ops.pop(),
    p => { p.intent.ops[1].fee = "1"; },
    p => { p.intent.caller = b.id; },
    p => { p.intent.valid_until++; },
    p => { p.intent.unit = "other"; },
    p => { p.intent.idempotency_key = "next"; },
    p => { p.intent.submission_id = "different"; },
    p => { p.signatures[0].signature = p.signatures[1].signature; },
    p => { p.signatures[1] = p.signatures[0]; },
    p => { p.signatures[1].signer = c.id; },
    p => { p.signatures.push(p.signatures[0]); },
  ]) {
    const copy = structuredClone(approved);
    alter(copy);
    await assert.rejects(verifyBundle(copy, trust));
  }
  const gift = await proposal([approved.intent.ops[0]]);
  gift.signatures = gift.signatures.filter(row => row.signer !== b.id);
  await assert.rejects(verifyBundle(gift, trust));
  assert.equal(state.calls, 0);
});

test("#32564 closed terms reject duplicate objects, weak contingencies, actor confusion and hidden fields", async () => {
  const { a, b, c, item, terms } = await fixture();
  const object = await item("asset", a, b);
  const coin = transfer(a, b);
  for (const ops of [
    [object, { ...object, ...parties(b, c) }],
    [{ ...object, contingent: "optional" }], [{ ...object, hash: "digest" }], [{ ...object, provenance: null }],
    [{ ...coin, amount: "0" }], [{ ...coin, fee: "11" }], [{ ...coin, account: b.id }],
    [{ ...coin, actor: { ...coin.actor, signer: b.id } }], [{ ...coin, to: a.id }],
    [{ ...coin, unit: "unrelated" }], Array(65).fill(coin),
  ]) assert.throws(() => bundleIntent(terms(ops)));
  const valid = terms([coin]);
  assert.throws(() => bundleIntent({ ...valid, ops: [] }));
  assert.throws(() => bundleIntent({ ...valid, caller: b.id }));
  const hidden = Object.defineProperty({ ...coin }, "private", { value: true });
  assert.throws(() => bundleIntent(terms([hidden])));
  const trap = Object.defineProperty({ ...coin }, "fee", { get() { assert.fail("getter invoked"); } });
  assert.throws(() => bundleIntent(terms([trap])), /invalid-bundle/);
});

test("#32564 every byte is captured before awaits and ownership changes during lookup abort admission", async () => {
  const { a, b, item, proposal, trust, heads } = await fixture();
  const object = await item("painting", a, b);
  const trade = await proposal([object, transfer(b, a)]);
  const pristine = structuredClone(trade);
  const checking = verifyBundle(trade, trust);
  trade.signatures[0].signature = "";
  trade.intent.ops[0].actor.signer = "";
  trade.intent.ops[1].amount = "999";
  const admitted = await checking;
  assert.deepEqual(admitted.intent, pristine.intent);
  await assert.rejects(verifyBundle(pristine, { ...trust, current: async () => true }));
  await assert.rejects(verifyBundle(pristine, { ...trust, unused: async () => true }));
  await assert.rejects(verifyBundle(pristine, { ...trust, object: async op => {
    heads.get(op.object).owner = b.id;
    return trust.object(op);
  } }));
  assert.equal(admitted.current(), false);
});

test("#32564 currency-only legs retain separate amounts, ordered circulation and explicit per-leg fees", async () => {
  const { a, b, c, proposal, trust, state } = await fixture();
  const ops = [transfer(a, b, "18", "1"), transfer(b, c, "17"), transfer(c, a, "17"), transfer(a, b, "3")];
  const trade = await proposal(ops);
  assert.deepEqual((await verifyBundle(trade, trust)).intent.ops, ops);
  const single = await proposal([ops[0]]);
  assert.equal((await verifyBundle(single, trust)).intent.ops.length, 1);
  assert.equal(state.calls, 0);
});
