import assert from "node:assert/strict";
import test from "node:test";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { putChunkedPack } from "../src/graph.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { ledgerContracts } from "../src/payments/contract-host.mjs";
import { contractTerms } from "../src/payments/contract-terms.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = id => ({ mode: "direct", signer: id, principal: id });
const leg = (from, to) => ({ from: from.id, to: to.id, actor: direct(from.id), contingent: "all" });
const pay = (from, to, amount) => ({ ...leg(from, to), kind: "transfer", amount, fee: "0" });
const limits = { attempts: 4, successes: 1, conditionFailures: 2, legFailures: 2 };

async function fixture(t) {
  const { owner, authority, buyer: a, currency, actors, env, object, resolve } = await purchaseFixture(t);
  const { unit } = currency;
  const [b, c, executor] = await Promise.all([signer(), signer(), signer()]);
  const actor = () => actors.get(unit);
  const title = graphRecord({ schema: "test.contract-asset/v1", creator: b.id });
  const original = { unit, object: title.id, hash: title.file.hash, owner: b.id, transferable: true };
  const origin = graphRecord({ schema: "test.contract-title/v1", record: original,
    signature: await sign(owner.key, "test-contract-title", original) });
  await putChunkedPack(env.GRAPH, env.GRAPH_BLOBS, {
    objects: new Map([[title.id, title.file], [origin.id, origin.file]]),
    blobs: new Map([[title.file.hash, title.bytes], [origin.file.hash, origin.bytes]]),
  }, { actor: "u-" + owner.id, created: Date.now() });
  const asset = { ...leg(b, a), kind: "object-transfer", object: title.id,
    hash: title.file.hash, provenance: origin.id };
  const ownerOf = () => actor().load("bundle-owner:" + title.id);
  env.BUNDLE_OBJECTS = {
    object: op => object(op.object), current: op => op.object === title.id,
    async provenance(op) {
      if (op.provenance !== origin.id) return false;
      const source = await object(op.provenance);
      const { record, signature } = JSON.parse(new TextDecoder().decode(source.bytes));
      return record.unit === unit && record.owner === op.from && record.object === op.object &&
        record.hash === op.hash && record.transferable &&
        await verifies(owner.id, signature, "test-contract-title", record);
    },
  };
  let host, nonce = 0;
  const restart = async () => {
    if (host) actors.set(unit, new CurrencyLedger(actor().ctx, env));
    await actor().open(unit);
    host = ledgerContracts(actor(), {});
  };
  await restart();
  const fund = async (party, amount) => {
    const op = { kind: "issuance", actor: direct(owner.id), from: "issuance", to: party.id, amount };
    const result = await currency.submit(await proposal(unit, "fund-" + ++nonce, [op], [owner]));
    assert.equal(result.status, "settled", result.reason);
  };
  const balances = async () => {
    const rows = await Promise.all([a.id, b.id, c.id, "fees", "escrow"].map(key => currency.account(key)));
    assert.ok(rows.every(row => row.held === "0"));
    return rows.map(row => row.available);
  };
  const secrets = [];
  async function create(template) {
    const record = contractTerms({ unit, creator: a.id, template, limits, nonce: "private-template-" + ++nonce,
      executors: [{ principal: executor.id, delegable: false }] });
    const signature = await sign(a.key, "contract-create", record);
    const { id, parties } = await host.book.create({ record, signature });
    secrets.push(signature, record.nonce);
    for (const party of [a, b, c]) {
      if (!parties.includes(party.id)) continue;
      const approval = await sign(party.key, "contract-arm", record);
      secrets.push(approval);
      await host.book.arm(id, { signer: party.id, signature: approval });
    }
    assert.equal(host.book.head(id).status, "armed");
    return id;
  }
  async function command(id, action = "execute", receipt = true) {
    const record = host.book.command(id, { action, actor: direct(executor.id), nonce: "private-order-" + ++nonce });
    const signature = await sign(executor.key, "contract-order", record);
    secrets.push(record.nonce, signature);
    const order = { record, signature };
    if (receipt && record.prior) {
      order.receipt = await sign(executor.key, "contract-receipt", host.book.results(id));
      secrets.push(order.receipt);
    }
    return order;
  }
  const history = id => host.book.history(id);
  const settlements = id => history(id).filter(row => ["advanced", "settled"].includes(row.type));
  const transaction = event => actor().transaction(event.detail.inputs.transaction);
  async function publish(id) {
    await currency.checkpoint();
    const events = settlements(id);
    for (const event of events) {
      const tx = transaction(event);
      assert.equal(tx.status, "settled");
      const proof = await currency.verify(tx.tx_id);
      assert.ok(proof?.recording);
      const graph = await object(proof.recording);
      const verification = await verifyRecording(graph, { unit, operator: owner.id, authority: authority.id,
        tx_id: tx.tx_id, resolve, lookup: (name, key) => name === unit && currency.verify(key) });
      assert.equal(verification.verified, true, JSON.stringify(verification.elements));
      const publicCheck = await verifyPublicPayment({
        unit, operator: owner.id, tx_id: tx.tx_id, resolveName: async name => (await resolve(name)).binding,
        readBlob: async id => (await object(id)).bytes, lookup: (name, key) => name === unit && currency.verify(key),
      });
      assert.equal(publicCheck.verified, true, JSON.stringify(publicCheck.elements));
      assert.equal(publicCheck.elements.outputs, "verified");
      const text = new TextDecoder().decode(graph.bytes);
      const { record } = JSON.parse(text);
      assert.equal(record.digest, commitment("outputs", proof.record));
      assert.equal(record.digest, event.detail.output);
      assert.equal(record.policy.class, "B");
      assert.deepEqual(record.policy, tx.receipt);
      assert.deepEqual(record.bundle, tx.bundle);
      assert.deepEqual(record.postings, tx.outputs);
      assert.deepEqual(record.legs, tx.ops.map(op => ({ ...op, recipient: direct(op.to) })));
      assert.deepEqual(record.contract, tx.contract);
      const command = event.detail.submissions[0].record;
      const epoch = command.epoch + event.detail.stage - command.index;
      assert.deepEqual(record.contract, { id, order: event.detail.order, attempt: event.detail.attempt,
        position: event.detail.stage, epoch, action: event.detail.action,
        actors: [direct(executor.id)], unbounded: false });
      for (const value of secrets) assert.equal(text.includes(value), false);
      for (const key of ["contract_proof", "template", "approvals", "submissions", "executors", "conditions", "denials"])
        assert.equal(text.includes('"' + key + '":'), false);
    }
  }
  return { a, b, c, unit, currency, actor, asset, ownerOf, fund, create, balances, command, publish,
    history, settlements, transaction, restart, host: () => host };
}

test("#32578 late all-atomic leg failure rolls back title and staged credits and consumes one failure", async t => {
  const f = await fixture(t);
  const { a, b, c, asset, fund, create, command, host, ownerOf, balances, settlements, history } = f;
  await fund(a, "10");
  const id = await create({ mode: "all-atomic", stages: [
    { ops: [asset] }, { stages: [{ ops: [pay(a, c, "10")] }, { ops: [pay(c, b, "11")] }] },
  ] });
  await host().book.submit(await command(id));
  const result = host().book.head(id);
  assert.deepEqual(result.counters, { attempts: 1, legFailures: 1, successes: 0, conditionFailures: 0 });
  assert.equal(result.halt, null);
  assert.deepEqual(await balances(), ["10", "0", "0", "0", "0"]);
  assert.equal(ownerOf(), null);
  assert.deepEqual(host().stages.totals(id), []);
  assert.deepEqual(settlements(id), []);
  const failed = history(id).find(event => event.type === "failed");
  assert.deepEqual(failed.detail.inputs.path, [1, 1]);
  assert.equal(failed.detail.kind, "leg");
  assert.equal(failed.detail.reason, "insufficient-funds");
  assert.equal(failed.detail.inputs.transaction, null);
});

test("#32578 title plus a staged spend persist as one verifiable transaction through restart and replay", async t => {
  const { a, b, c, unit, asset, ownerOf, fund, create, command, balances, host, settlements,
    transaction, restart, actor, publish } = await fixture(t);
  await fund(a, "10");
  const first = pay(a, c, "10"), second = pay(c, b, "8");
  const id = await create({ mode: "all-atomic", stages: [
    { ops: [asset] }, { stages: [{ ops: [first] }, { ops: [second] }] },
  ] });
  const signed = await command(id);
  await host().book.submit(signed);
  assert.equal(settlements(id).length, 1);
  const tx = transaction(settlements(id)[0]);
  assert.deepEqual(tx.ops, [asset, first, second]);
  assert.deepEqual(ownerOf(), { object: asset.object, owner: a.id, hash: asset.hash, unit, provenance: tx.tx_id });
  assert.deepEqual(await balances(), ["0", "8", "2", "0", "0"]);
  assert.match(tx.submission_id, /^ctr-[a-f0-9]{64}$/);
  const tip = actor().tip();
  await restart();
  await host().recover(id);
  await assert.rejects(host().book.submit(signed));
  await assert.rejects(actor().submit(actor().load("proposal:" + tx.tx_id)), /reserved-contract-submission/);
  assert.deepEqual(actor().tip(), tip);
  assert.equal(settlements(id).length, 1);
  assert.deepEqual(await balances(), ["0", "8", "2", "0", "0"]);
  await publish(id);
});

test("#32578 refill and signed resume settle only the suffix, with output receipts for each boundary", async t => {
  const { a, b, c, fund, create, command, host, balances, settlements, transaction, restart, publish } = await fixture(t);
  await fund(a, "10");
  const id = await create({ stages: [
    { ops: [pay(a, b, "6")] }, { ops: [pay(b, c, "8")] }, { ops: [pay(c, a, "2")] },
  ] });
  await host().book.submit(await command(id));
  assert.deepEqual(await balances(), ["4", "6", "0", "0", "0"]);
  const prefix = transaction(settlements(id)[0]);
  const halted = host().book.head(id);
  assert.equal(halted.halt, "failed");
  assert.equal(halted.index, 1);
  assert.equal(halted.outputs.length, 1);
  assert.deepEqual(halted.counters, { attempts: 1, legFailures: 1, conditionFailures: 0, successes: 0 });
  await fund(b, "2");
  await restart();
  await host().recover(id);
  await assert.rejects(host().book.submit(await command(id, "resume", false)));
  assert.deepEqual(host().book.head(id).counters, halted.counters);
  const resume = await command(id, "resume");
  assert.equal(resume.record.prior, commitment("contract-receipt", host().book.results(id)));
  await assert.rejects(host().book.submit({ ...resume, receipt: resume.signature }), /contract-receipt/);
  assert.deepEqual(await balances(), ["4", "8", "0", "0", "0"]);
  await host().book.submit(resume);
  const events = settlements(id);
  assert.equal(events.length, 3);
  assert.deepEqual(transaction(events[0]), prefix);
  assert.deepEqual(events.map(e => [e.detail.attempt, e.detail.stage, e.detail.action]),
    [[1, 0, "execute"], [2, 1, "resume"], [2, 2, "continue"]]);
  assert.deepEqual(await balances(), ["6", "0", "6", "0", "0"]);
  assert.deepEqual(host().book.head(id).counters, { attempts: 2, successes: 1, legFailures: 1, conditionFailures: 0 });
  assert.equal(host().stages.totals(id).find(row => row.from === a.id).amount, "6");
  await assert.rejects(host().book.submit(resume));
  assert.deepEqual(await balances(), ["6", "0", "6", "0", "0"]);
  await publish(id);
});

test("#32578 ordinary proposals cannot reserve a contract nonce or submission slot", async t => {
  const { unit, actor, a, b, balances, fund } = await fixture(t);
  await fund(a, "10");
  const op = { kind: "transfer", from: a.id, to: b.id, actor: direct(a.id), amount: "2", fee: "0" };
  const reserved = "ctr-" + "a".repeat(64);
  const tip = actor().tip();
  for (const [nonce, submission_id] of [[reserved, "other"], ["other", reserved]]) {
    const signed = await proposal(unit, nonce, [op], [a, b], { submission_id });
    await assert.rejects(actor().submit(signed), /reserved-contract-submission/);
  }
  assert.deepEqual(actor().tip(), tip);
  assert.equal(actor().read("SELECT count(*) AS n FROM ledger_nonce WHERE nonce=?", reserved).n, 0);
  assert.equal(actor().read("SELECT count(*) AS n FROM ledger_submission WHERE submission=?", reserved).n, 0);
  assert.deepEqual(await balances(), ["10", "0", "0", "0", "0"]);
});
