import assert from "node:assert/strict";
import test from "node:test";
import { contractTerms } from "../src/payments/contract-terms.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { cycleContracts } from "../src/payments/cycle-host.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { openRegisteredUnit, unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const local = "joined-world";
const zero = { attempts: 0, successes: 0, legFailures: 0, conditionFailures: 0 };
const before = [["9", "0", "0"], ["0", "0", "5"]];
const after = [["0", "2", "7"], ["5", "0", "0"]];
const direct = id => ({ mode: "direct", principal: id, signer: id });

// Each pair of parties approves just its own transfer. Only the execution
// orders identify the other contracts or their relative positions.
async function fixture(t, { short = false, deny = false, ownDeny = false } = {}) {
  const { owner, buyer: a, authority, currency, actors, env, catalog, object, resolve } = await purchaseFixture(t);
  const [b, c, x, y, z, w, q, issuer] = await Promise.all(Array.from({ length: 8 }, signer));
  const main = currency.unit, units = [main, local];
  const { namespace } = env.CURRENCY_REGISTRY.resolve(main);
  const world = commitment("world", local);
  const registry = new CurrencyRegistry(catalog, { operator: owner.id, namespace, platform: main,
    treasury: id => id === world ? issuer.id : null });
  const registration = { namespace, unit: local, issuer: issuer.id, world, kind: "world", label: local, at: Date.now(),
    transferable: true, platform_functions: false, revocation: "none", rate_type: "market", accepts: [local],
    provisional_policy: null };
  await registry.register({ record: registration, signature: await sign(owner.key, "currency-registration", registration),
    issuerSignature: await sign(issuer.key, "currency-issuer", registration) });
  env.CURRENCY_REGISTRY = registry;
  env.LEDGER_UNITS[local] = unitSettings(registry, local, { authority: authority.id, operator_capability: "admin" });
  const worldHost = makeSuperWorldCtx(), coordinator = makeSuperWorldCtx();
  t.after(() => { worldHost.db.close(); coordinator.db.close(); });
  worldHost.ctx.id = local;
  worldHost.ctx.storage.getAlarm = async () => 1;
  worldHost.ctx.storage.setAlarm = async () => {};
  actors.set(local, new CurrencyLedger(worldHost.ctx, env));
  const worldLedger = await openRegisteredUnit(env, local);
  const core = unit => unit === main ? currency : worldLedger;
  const actor = unit => actors.get(unit);
  let host;
  async function restart(afterApply = () => {}) {
    if (host) for (const unit of units) actors.set(unit, new CurrencyLedger(actor(unit).ctx, env));
    host = cycleContracts(coordinator.ctx.storage, { ledger: actor, afterApply });
    env.CYCLE = host.decisions;
    for (const unit of units) await actor(unit).open(unit);
  }
  await restart();
  for (const [unit, mint, to, amount] of [[main, owner, a, "9"], [local, issuer, c, "5"]]) {
    const issuance = { kind: "issuance", actor: direct(mint.id), from: "issuance", to: to.id, amount };
    const tx = await core(unit).submit(await proposal(unit, "fund", [issuance], [mint]));
    assert.equal(tx.status, "settled", tx.reason);
  }
  const ids = [], ops = [], secrets = [];
  for (const [unit, from, to, amount, keys, threshold] of [
    [main, a, b, "9", [x], 1], [main, b, c, "7", [y, z, w], 2], [local, c, a, short ? "6" : "5", [q], 1],
  ]) {
    const op = { kind: "transfer", actor: direct(from.id), from: from.id, to: to.id,
      amount, fee: "0", contingent: "all" };
    const split = ownDeny && from === a;
    const legs = split ? [{ ...op, amount: "8" }, { ...op, amount: "1" }] : [op];
    const record = contractTerms({ unit, creator: from.id, nonce: "private-leg-" + ids.length,
      template: { stages: [{ ops: legs }] }, threshold,
      executors: keys.map(key => ({ principal: key.id, delegable: false })),
      ...(split && { denials: [{ action: "combine", when: { field: "from", is: a.id } }] }),
      ...(deny && unit === local && { denials: [{ action: "combine", when: { field: "contract", is: ids[0] } }] }) });
    const signature = await sign(from.key, "contract-create", record);
    const { id } = await host.book.create({ record, signature });
    secrets.push(signature, record.nonce);
    for (const party of [from, to]) {
      const approval = await sign(party.key, "contract-arm", record);
      await host.book.arm(id, { signer: party.id, signature: approval });
      secrets.push(approval);
    }
    ids.push(id);
    ops.push(op);
  }
  let serial = 0;
  async function shares(join = ids) {
    return Promise.all([[0, x], [1, y], [1, w], [2, q]].map(async ([index, party]) => {
      const record = host.book.command(ids[index], { action: "execute", actor: direct(party.id),
        nonce: "private-join-" + ++serial, join });
      assert.deepEqual(record.join, join.map(contract => ({ contract, epoch: 1, index: 0 })));
      const signature = await sign(party.key, "contract-order", record);
      secrets.push(signature, record.nonce);
      return { record, signature };
    }));
  }
  const balances = () => Promise.all(units.map(unit =>
    Promise.all([a, b, c].map(async who => (await core(unit).account(who.id)).available))));
  const tips = () => units.map(unit => actor(unit).tip());
  const events = type => ids.map(id => {
    const rows = host.book.history(id).filter(row => row.type === type);
    assert.equal(rows.length, 1);
    return rows[0].detail;
  });
  async function published(signed) {
    const settled = events("settled");
    const components = ids.map((id, i) => {
      const group = signed.filter(share => share.record.contract === id);
      const order = commitment("contract-execution", { contract: id, epoch: 1, index: 0, attempt: 1, action: "execute",
        submissions: group.map(share => commitment("contract-order", share.record)) });
      assert.equal(settled[i].order, order);
      assert.deepEqual(host.book.head(id).counters, { ...zero, attempts: 1, successes: 1 });
      const totals = host.stages.totals(id);
      assert.equal(totals.length, 1);
      assert.equal(totals[0].from, ops[i].from);
      assert.equal(totals[0].amount, ops[i].amount);
      return { id, order, attempt: 1, position: 0, epoch: 1, action: "execute",
        actors: group.map(share => share.record.actor), unbounded: false };
    });
    const joined = commitment("joined-contract", components);
    const aggregateOrder = commitment("joined-order", components.map(component => component.order));
    const cycle = commitment("cycle", { contract: joined, order: aggregateOrder, position: 0, attempt: 1 });
    const decision = host.decisions.decision(cycle);
    assert.equal(host.decisions.complete(cycle), true);
    assert.deepEqual(decision.transactions.map(tx => tx.unit).sort(), units.slice().sort());
    for (const event of settled) {
      assert.equal(event.inputs.transaction, cycle);
      assert.equal(event.output, decision.digest);
    }
    for (const { unit, tx_id } of decision.transactions) {
      const ledger = core(unit);
      const tx = await ledger.transaction(tx_id);
      assert.equal(tx.status, "settled");
      assert.equal(tx.submission_id, decision.submission_id);
      assert.equal(actor(unit).read("SELECT count(*) AS n FROM ledger_submission WHERE submission=?",
        decision.submission_id).n, 1);
      const localOps = unit === main ? ops.slice(0, 2) : ops.slice(2);
      assert.deepEqual(tx.ops, localOps);
      await ledger.checkpoint();
      const proof = await ledger.verify(tx_id);
      const graph = await object(proof.recording);
      const report = await verifyRecording(graph, { unit, operator: owner.id, authority: authority.id, tx_id,
        resolve, lookup: (name, key) => core(name).verify(key) });
      assert.equal(report.verified, true, JSON.stringify(report.elements));
      const text = new TextDecoder().decode(graph.bytes);
      const { record } = JSON.parse(text);
      assert.equal(record.policy.class, "B");
      assert.equal(record.cycle, cycle);
      assert.equal(record.contract.id, joined);
      assert.equal(record.contract.order, aggregateOrder);
      assert.deepEqual(record.contract.components, components);
      assert.equal(record.digest, commitment("outputs", proof.record));
      assert.deepEqual(record.postings, tx.outputs);
      assert.deepEqual(record.legs, localOps.map(op => ({ ...op, recipient: direct(op.to) })));
      for (const value of secrets) assert.equal(text.includes(value), false);
    }
  }
  return { ids, core, main, a, x, shares, events, published, balances, tips, restart, host: () => host };
}

test("#32579 one stored quorum joins unrelated approvals and pays the next component from staged credits", async t => {
  const { ids, shares, host, tips, restart, balances, published } = await fixture(t);
  const initial = tips();
  const signed = await shares();
  // The last component arrives first. The signed order must still supply
  // the staging sequence and the recording references.
  for (const share of [signed[3], signed[1], signed[0], signed[1]]) await host().book.submit(share);
  assert.deepEqual(ids.map(id => host().book.head(id).held.length), [1, 1, 1]);
  for (const id of ids) assert.deepEqual(host().book.head(id).counters, zero);
  assert.deepEqual(await balances(), before);
  assert.deepEqual(tips(), initial);
  await restart();
  await host().book.submit(signed[2]);
  assert.deepEqual(await balances(), after);
  const paid = tips();
  await assert.rejects(host().book.submit(signed));
  assert.deepEqual(tips(), paid);
  await published(signed);
});

test("#32579 a short final member consumes one failed attempt per component and moves nothing", async t => {
  const { ids, shares, host, tips, balances, events } = await fixture(t, { short: true });
  const initial = tips();
  await host().book.submit(await shares());
  assert.deepEqual(tips(), initial);
  assert.deepEqual(await balances(), before);
  for (const id of ids) {
    assert.deepEqual(host().book.head(id).counters, { ...zero, attempts: 1, legFailures: 1 });
    assert.deepEqual(host().stages.totals(id), []);
  }
  for (const event of events("failed")) {
    assert.equal(event.kind, "leg");
    assert.equal(event.output, null);
    assert.equal(event.inputs.transaction, null);
  }
});

test("#32579 signed manifests cannot be permuted or mixed to assemble a quorum", async t => {
  const { ids, shares, host, tips, balances } = await fixture(t);
  const initial = tips();
  const signed = await shares();
  const reverse = await shares(ids.slice().reverse());
  await assert.rejects(host().book.submit([signed[0], signed[1], signed[2], reverse[3]]), /contract-join/);
  const forged = structuredClone(signed);
  for (const item of forged) item.record.join.reverse();
  await assert.rejects(host().book.submit(forged), /contract-signature/);
  for (const id of ids) {
    assert.equal(host().book.head(id).held.length, 0);
    assert.deepEqual(host().book.head(id).counters, zero);
  }
  assert.deepEqual(tips(), initial);
  assert.deepEqual(await balances(), before);
});

test("#32579 a freshly signed spend-before-credit manifest cannot borrow from its later leg", async t => {
  const { ids, host, shares, tips, balances } = await fixture(t);
  const initial = tips();
  const signed = await shares([ids[1], ids[0], ids[2]]);
  // Submissions arrive in the order that would have funded the spend.
  await host().book.submit(signed);
  for (const id of ids)
    assert.deepEqual(host().book.head(id).counters, { ...zero, attempts: 1, legFailures: 1 });
  assert.deepEqual(tips(), initial);
  assert.deepEqual(await balances(), before);
});

test("#32579 matching signed peer-contract denial refuses the whole join without consuming attempts", async t => {
  const { ids, shares, host, tips, balances } = await fixture(t, { deny: true });
  const initial = tips();
  await assert.rejects(host().book.submit(await shares()), /contract-denied/);
  for (const id of ids) {
    assert.deepEqual(host().book.head(id).counters, zero);
    assert.equal(host().book.head(id).held.length, 0);
  }
  assert.deepEqual(tips(), initial);
  assert.deepEqual(await balances(), before);
});

test("#32579 joining other contracts preserves a denial that matches only this component's own legs", async t => {
  const { ids, x, shares, host, tips, balances } = await fixture(t, { ownDeny: true });
  const initial = tips();
  const { book } = host();
  const record = book.command(ids[0], { action: "execute", actor: direct(x.id), nonce: "standalone" });
  await assert.rejects(book.submit({ record, signature: await sign(x.key, "contract-order", record) }),
    /contract-denied/);
  // A is a recipient on another leg, but only the first contract names
  // A as a sender. A peer-only check would let this joined order through.
  await assert.rejects(book.submit(await shares()), /contract-denied/);
  for (const id of ids) {
    assert.deepEqual(book.head(id).counters, zero);
    assert.equal(book.head(id).held.length, 0);
  }
  assert.deepEqual(await balances(), before);
  assert.deepEqual(tips(), initial);
});

test("#32579 a crash after one participant writes can recover from any joined contract without paying twice", async t => {
  const { ids, a, main, core, host, restart, shares, balances, published, tips } = await fixture(t);
  await restart(() => { throw Error("interrupted joined settlement"); });
  const signed = await shares();
  await assert.rejects(host().book.submit(signed), /interrupted joined settlement/);
  await restart();
  for (const unit of [main, local]) {
    await assert.rejects(core(unit).account(a.id));
    await assert.rejects(core(unit).checkpoint());
  }
  await host().recover(ids[1]);
  assert.deepEqual(await balances(), after);
  const done = tips();
  for (const id of ids) await host().recover(id);
  assert.deepEqual(tips(), done);
  await published(signed);
});
