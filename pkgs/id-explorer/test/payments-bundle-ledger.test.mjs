import assert from "node:assert/strict";
import test from "node:test";
import { putChunkedPack } from "../src/graph.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { bundleIntent } from "../src/payments/bundle-terms.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = principal => ({ mode: "direct", signer: principal, principal });
const part = (from, to) => ({ from: from.id, to: to.id, actor: direct(from.id), contingent: "all" });
const pay = (from, to, amount, fee) => ({ ...part(from, to), kind: "transfer", amount, fee });
const transfer = (asset, from, to) => ({ ...part(from, to), kind: "object-transfer", ...asset });
const delivered = (op, unit, tx) => ({ object: op.object, hash: op.hash, owner: op.to, provenance: tx.tx_id, unit });

async function fixture(t) {
  const { buyer: a, owner, authority, currency: ledger, actors, env, object, resolve } = await purchaseFixture(t);
  const [b, c] = await Promise.all([signer(), signer()]);
  const unit = ledger.unit;
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees: { bps: 1000, flat: "1" } };
  const actor = () => actors.get(unit);
  const holder = op => actor().load("bundle-owner:" + op.object);
  const stopped = new Set();
  const roots = new Set();
  async function asset(name, key) {
    const contents = { name, creator: key.id };
    const item = graphRecord({ schema: "test.signed-item/v1", contents,
      signature: await sign(key.key, "test-item", contents) });
    const record = { unit, owner: key.id, object: item.id, hash: item.file.hash, transferable: true };
    const origin = graphRecord({ schema: "test.title/v1", record,
      signature: await sign(owner.key, "test-title", record) });
    await putChunkedPack(env.GRAPH, env.GRAPH_BLOBS, {
      objects: new Map([[item.id, item.file], [origin.id, origin.file]]),
      blobs: new Map([[item.file.hash, item.bytes], [origin.file.hash, origin.bytes]]),
    }, { actor: "u-" + owner.id, created: Date.now() });
    roots.add(origin.id);
    return { object: item.id, hash: item.file.hash, provenance: origin.id };
  }
  env.BUNDLE_OBJECTS = {
    object: op => object(op.object),
    current: op => !stopped.has(op.object),
    async provenance(op) {
      if (roots.has(op.provenance)) {
        // The original title remains authentic even after resale. The
        // sequencer must separately enforce the latest owner and head.
        const source = await object(op.provenance);
        const { record, signature } = JSON.parse(new TextDecoder().decode(source.bytes));
        return record.unit === unit && record.owner === op.from && record.object === op.object &&
          record.hash === op.hash && record.transferable &&
          await verifies(owner.id, signature, "test-title", record);
      }
      const prior = actor().transaction(op.provenance);
      if (!prior?.bundle || prior.status !== "settled" || prior.reversed_by) return false;
      const { ops, signature, ...record } = prior;
      return record.bundle.objects.some(row => row.object === op.object && row.hash === op.hash && row.to === op.from) &&
        await verifies(authority.id, signature, "outputs", record);
    },
  };
  const keys = new Map([a, b, c].map(key => [key.id, key]));
  async function signed(nonce, ops, submission = "submission-" + nonce) {
    const intent = bundleIntent({ unit, caller: ops[0].from, idempotency_key: nonce, submission_id: submission,
      valid_until: Date.now() + 300_000, ops });
    const parties = new Set(ops.flatMap(op => [op.from, op.to]));
    const signatures = await Promise.all([...parties].map(async signer =>
      ({ signer, signature: await sign(keys.get(signer).key, "intent", intent) })));
    return { intent, signatures };
  }
  async function fund() {
    const issuance = { kind: "issuance", actor: direct(owner.id), from: "issuance", to: a.id, amount: "100" };
    const tx = await ledger.submit(await proposal(unit, "fund", [issuance], [owner]));
    assert.equal(tx.status, "settled", tx.reason);
  }
  async function balances() {
    const accounts = await Promise.all([a.id, b.id, c.id, "fees", "escrow"].map(key => ledger.account(key)));
    assert.ok(accounts.every(row => row.held === "0"));
    return accounts.map(row => row.available);
  }
  async function publication(tx) {
    await ledger.checkpoint();
    const proof = await ledger.verify(tx.tx_id);
    assert.ok(proof?.recording);
    const graph = await object(proof.recording);
    const report = await verifyRecording(graph, { unit, operator: owner.id, authority: authority.id,
      tx_id: tx.tx_id, resolve, lookup: (name, id) => name === unit && ledger.verify(id) });
    assert.equal(report.verified, true, JSON.stringify(report.elements));
    const { record } = JSON.parse(new TextDecoder().decode(graph.bytes));
    assert.equal(record.policy.class, "B");
    assert.deepEqual(record.policy, tx.receipt);
    assert.deepEqual(record.bundle, tx.bundle);
    assert.deepEqual(record.legs, tx.ops.map(op => ({ ...op, recipient: direct(op.to) })));
    assert.deepEqual(record.postings, tx.outputs);
    assert.equal(record.digest, proof.digest);
    assert.equal(record.digest, commitment("outputs", proof.record));
    return graph;
  }
  async function restart() {
    actors.set(unit, new CurrencyLedger(actor().ctx, env));
    await ledger.account(a.id);
  }
  return { a, b, c, unit, ledger, actor, asset, holder, stopped, signed, fund, balances, publication, restart };
}

test("#32564 one recorded mixed transaction funds a later leg in signed order and charges exact fees", async t => {
  const { a, b, c, ledger, unit, asset, holder, signed, fund, balances, publication } = await fixture(t);
  await fund();
  const title = transfer(await asset("chart", b), b, a);
  // C starts empty and can spend only the staged credit from A.
  const ops = [title, pay(a, c, "50", "6"), pay(c, b, "40", "4")];
  const request = await signed("mixed", ops);
  const tx = await ledger.submit(request);
  assert.equal(tx.status, "settled", tx.reason);
  assert.equal(tx.intent_hash, commitment("intent", request.intent));
  assert.deepEqual(tx.bundle, { id: tx.intent_hash, objects: [{ object: title.object, hash: title.hash,
    provenance: title.provenance, from: b.id, to: a.id }] });
  assert.deepEqual(tx.ops, ops);
  assert.deepEqual(tx.outputs.map(row => [row.account, row.amount]), [
    [a.id, "-50"], [c.id, "44"], ["fees", "6"], [c.id, "-40"], [b.id, "36"], ["fees", "4"],
  ]);
  assert.deepEqual(await balances(), ["50", "36", "4", "10", "0"]);
  assert.deepEqual(holder(title), delivered(title, unit, tx));
  const log = await ledger.log();
  assert.deepEqual(log.filter(row => row.record.tx_id === tx.tx_id).map(row => row.record.state),
    ["proposed", "authorized", "settled"]);
  const graph = await publication(tx);
  assert.deepEqual(await ledger.submit(request), tx);
  assert.deepEqual(await ledger.log(), log);
  const conflicting = await signed("mixed", [pay(b, a, "10", "2")], "another");
  assert.equal((await ledger.submit(conflicting)).status, "failed");
  assert.deepEqual(await balances(), ["50", "36", "4", "10", "0"]);
  assert.equal((await ledger.verify(tx.tx_id)).recording, graph.id);
  assert.deepEqual(await ledger.transaction(tx.tx_id), tx);
});

test("#32564 signed graph barter survives restart and only the live title can be resold", async t => {
  const { a, b, c, unit, ledger, asset, holder, signed, balances, publication, restart } = await fixture(t);
  const left = await asset("glider", a), right = await asset("atlas", b);
  const ops = [transfer(left, a, b), transfer(right, b, a)];
  const request = await signed("trade", ops);
  const tx = await ledger.submit(request);
  assert.equal(tx.status, "settled", tx.reason);
  assert.deepEqual(tx.outputs, []);
  assert.deepEqual(tx.receipt.parties, [a.id, b.id]);
  assert.deepEqual(tx.bundle.objects.map(row => row.object), [left.object, right.object]);
  const first = await publication(tx);
  await restart();
  assert.deepEqual(await ledger.submit(request), tx);
  for (const op of ops) assert.deepEqual(holder(op), delivered(op, unit, tx));
  const stale = await signed("old", [transfer(left, a, c)]);
  assert.equal((await ledger.submit(stale)).status, "failed");
  assert.deepEqual(holder(left), delivered(ops[0], unit, tx));
  const sale = transfer({ ...left, provenance: tx.tx_id }, b, c);
  const sold = await ledger.submit(await signed("resale", [sale]));
  assert.equal(sold.status, "settled", sold.reason);
  assert.deepEqual(holder(left), delivered(sale, unit, sold));
  assert.deepEqual(holder(right), delivered(ops[1], unit, tx));
  assert.deepEqual(await balances(), ["0", "0", "0", "0", "0"]);
  await publication(sold);
  assert.equal((await ledger.verify(tx.tx_id)).recording, first.id);
  assert.deepEqual(await ledger.transaction(tx.tx_id), tx);
});

test("#32564 insufficient final leg discards prior transfers, fee and ownership writes as one failure", async t => {
  const { a, b, c, ledger, asset, holder, signed, fund, balances } = await fixture(t);
  await fund();
  const title = transfer(await asset("instrument", b), b, a);
  const request = await signed("short", [title, pay(a, c, "50", "6"), pay(c, b, "45", "4")]);
  const tx = await ledger.submit(request);
  assert.equal(tx.status, "failed");
  assert.equal(tx.reason, "insufficient-funds");
  assert.equal(tx.bundle, undefined);
  assert.deepEqual(tx.outputs, []);
  assert.equal(holder(title), null);
  assert.deepEqual(await balances(), ["100", "0", "0", "0", "0"]);
  assert.deepEqual(await ledger.submit(request), tx);
  assert.deepEqual((await ledger.log()).filter(row => row.record.tx_id === tx.tx_id).map(row => row.record.state),
    ["proposed", "failed"]);
});

test("#32564 missing recipient signature and withdrawal during scheduling both leave ownership untouched", async t => {
  const { a, b, ledger, actor, asset, holder, signed, stopped, fund, balances } = await fixture(t);
  await fund();
  const one = transfer(await asset("lantern", a), a, b);
  const request = await signed("grant", [one]);
  const incomplete = { intent: request.intent, signatures: request.signatures.filter(row => row.signer !== b.id) };
  assert.equal((await ledger.submit(incomplete)).status, "failed");
  assert.equal(holder(one), null);
  const retry = await ledger.submit(request);
  assert.equal(retry.status, "settled", retry.reason);
  const two = transfer(await asset("compass", b), b, a);
  const book = actor();
  let scheduled = false;
  book.storage.getAlarm = async () => {
    scheduled = true;
    stopped.add(two.object);
    return 1;
  };
  const failed = await ledger.submit(await signed("race", [two, pay(a, b, "20", "3")]));
  assert.ok(scheduled);
  assert.equal(failed.status, "failed");
  assert.deepEqual(failed.outputs, []);
  assert.equal(holder(two), null);
  assert.equal(holder(one).owner, b.id);
  assert.deepEqual(await balances(), ["100", "0", "0", "0", "0"]);
});
