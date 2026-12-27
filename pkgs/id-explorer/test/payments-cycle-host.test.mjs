import assert from "node:assert/strict";
import test from "node:test";
import { contractTerms } from "../src/payments/contract-terms.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { cycleContracts } from "../src/payments/cycle-host.mjs";
import { openRegisteredUnit, unitSettings } from "../src/payments/registered-unit.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const red = "world-red", blue = "world-blue";
const direct = id => ({ mode: "direct", signer: id, principal: id });
const leg = (from, to, amount) => ({ from: from.id, to: to.id, actor: direct(from.id), contingent: "all", amount });
const pay = (from, to, amount, unit) =>
  ({ ...leg(from, to, amount), kind: "transfer", fee: "0", ...(unit && { unit }) });
const counts = { attempts: 0, successes: 0, conditionFailures: 0, legFailures: 0 };
const hold_id = "cycle-reservation", conditions = "contract:reserved-for-cycle";

async function fixture(t) {
  const { owner, buyer: a, authority, currency, actors, env, catalog, object, resolve } = await purchaseFixture(t);
  const main = currency.unit, units = [main, red, blue];
  const [b, c, x, y, z, r, s] = await Promise.all(Array.from({ length: 7 }, signer));
  const { namespace } = env.CURRENCY_REGISTRY.resolve(main);
  const treasuries = new Map();
  const registry = new CurrencyRegistry(catalog, { operator: owner.id, namespace, platform: main,
    treasury: world => treasuries.get(world) ?? null });
  env.CURRENCY_REGISTRY = registry;
  const cores = new Map([[main, currency]]);
  const fresh = () => {
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    return ctx;
  };
  const storage = fresh().storage;
  for (const [unit, issuer] of [[red, r], [blue, s]]) {
    const world = commitment("test-world", unit);
    treasuries.set(world, issuer.id);
    const record = { namespace, unit, issuer: issuer.id, world, kind: "world", label: unit, at: Date.now(),
      transferable: true, platform_functions: false, revocation: "none", rate_type: "market",
      accepts: [main, unit], provisional_policy: null };
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: await sign(issuer.key, "currency-issuer", record) });
    env.LEDGER_UNITS[unit] = unitSettings(registry, unit, { authority: authority.id, operator_capability: "admin" });
    const ctx = fresh();
    ctx.id = unit;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    actors.set(unit, new CurrencyLedger(ctx, env));
    cores.set(unit, await openRegisteredUnit(env, unit));
  }
  const core = unit => cores.get(unit);
  const actor = unit => actors.get(unit);
  let host, nonce = 0;
  const restart = async (afterApply = () => {}) => {
    if (host) for (const unit of units) actors.set(unit, new CurrencyLedger(actor(unit).ctx, env));
    host = cycleContracts(storage, { ledger: actor, afterApply });
    env.CYCLE = host.decisions;
    for (const unit of units) await actor(unit).open(unit);
  };
  await restart();
  async function fund(unit, to, amount) {
    const issuer = unit === main ? owner : unit === red ? r : s;
    const issuance = { kind: "issuance", actor: direct(issuer.id), from: "issuance", to: to.id, amount };
    const result = await core(unit).submit(await proposal(unit, "fund-" + ++nonce, [issuance], [issuer]));
    assert.equal(result.status, "settled", result.reason);
  }
  await fund(main, a, "11");
  await fund(red, b, "5");
  await fund(blue, c, "9");
  const ring = [pay(a, b, "11"), pay(b, c, "5", red), pay(c, a, "9", blue)];
  const hold = { ...leg(b, c, "9"), kind: "hold", hold_id, conditions, expires: Date.now() + 300_000,
    on_expiry: "refund" };
  const release = { ...leg(b, c, "7"), kind: "release", hold_id };
  const staged = [ring[0], hold, ring[1], release, pay(c, a, "7"), ring[2]];
  async function create(template, denials = []) {
    const record = contractTerms({ unit: main, creator: a.id, nonce: "cycle-" + ++nonce,
      template, denials, threshold: 2, executors: [x, y, z].map(p => ({ principal: p.id, delegable: false })),
      limits: { successes: 1, attempts: 3, legFailures: 2, conditionFailures: 2 }, expires: Date.now() + 300_000 });
    const { id } = await host.book.create({ record, signature: await sign(a.key, "contract-create", record) });
    for (const p of [a, b, c])
      await host.book.arm(id, { signer: p.id, signature: await sign(p.key, "contract-arm", record) });
    assert.equal(host.book.head(id).status, "armed");
    return id;
  }
  async function order(id, party, action = "execute") {
    const record = host.book.command(id, { actor: direct(party.id), action, nonce: "order-" + ++nonce });
    const signed = { record, signature: await sign(party.key, "contract-order", record) };
    if (record.prior) signed.receipt = await sign(party.key, "contract-receipt", host.book.results(id));
    return signed;
  }
  const quorum = (id, action) => Promise.all([order(id, x, action), order(id, y, action)]);
  const balances = () => Promise.all(units.map(unit =>
    Promise.all([a, b, c].map(async party => (await core(unit).account(party.id)).available))));
  const tips = () => units.map(unit => actor(unit).tip());
  async function checkCycle(id, ops, signers) {
    const { book, decisions } = host;
    const events = book.history(id).filter(event => ["settled", "advanced"].includes(event.type));
    assert.equal(events.length, 1);
    const event = events[0].detail;
    const cycle = event.inputs.transaction;
    assert.equal(cycle, commitment("cycle", { contract: id, order: event.order, position: 0, attempt: 1 }));
    const decision = decisions.decision(cycle);
    assert.equal(decision.contract, id);
    assert.equal(decision.digest, event.output);
    assert.equal(decision.submission_id, "cyc-" + cycle.split(".").at(-1));
    assert.equal(decisions.complete(cycle), true);
    assert.deepEqual(decisions.pending(id), []);
    assert.deepEqual(decision.transactions.map(row => row.unit).sort(), units.slice().sort());
    assert.deepEqual(book.head(id).counters, { ...counts, successes: 1, attempts: 1 });
    for (const { unit, tx_id } of decision.transactions) {
      const ledger = core(unit);
      const tx = await ledger.transaction(tx_id);
      assert.equal(tx.status, "settled");
      assert.equal(tx.submission_id, decision.submission_id);
      const local = ops.filter(op => (op.unit ?? main) === unit).map(({ unit, ...op }) => op);
      assert.deepEqual(tx.ops, local);
      assert.equal(actor(unit).read("SELECT count(*) AS n FROM ledger_submission WHERE submission=?",
        decision.submission_id).n, 1);
      await ledger.checkpoint();
      const proof = await ledger.verify(tx_id);
      const graph = await object(proof.recording);
      const report = await verifyRecording(graph, { unit, operator: owner.id, authority: authority.id,
        tx_id, resolve, lookup: (name, key) => core(name).verify(key) });
      assert.equal(report.verified, true, JSON.stringify(report.elements));
      const text = new TextDecoder().decode(graph.bytes);
      const { record } = JSON.parse(text);
      assert.equal(record.cycle, cycle);
      assert.equal(record.digest, commitment("outputs", proof.record));
      assert.deepEqual(record.contract, { id, order: event.order, epoch: event.submissions[0].record.epoch,
        action: "execute", attempt: 1, position: 0, actors: signers.map(p => direct(p.id)), unbounded: false });
      assert.equal(record.policy.class, "B");
      assert.deepEqual(record.bundle, tx.bundle);
      assert.deepEqual(record.postings, tx.outputs);
      assert.deepEqual(record.legs, local.map(({ conditions, ...op }) => ({ ...op, recipient: direct(op.to) })));
      assert.equal(text.includes(conditions), false);
      for (const share of event.submissions) assert.equal(text.includes(share.signature), false);
    }
    return decision;
  }
  return { a, b, c, x, y, z, main, ring, staged, core, actor, create, fund, order, quorum, balances, checkCycle,
    tips, restart, host: () => host };
}

const before = [["11", "0", "0"], ["0", "5", "0"], ["0", "0", "9"]];
const after = [["0", "11", "0"], ["0", "0", "5"], ["9", "0", "0"]];

test("#32579 two unrelated executors close three currencies once, despite duplicate and restarted shares", async t => {
  const { a, x, z, ring, create, order, host, balances, restart, checkCycle, tips } = await fixture(t);
  const id = await create({ stages: [{ ops: ring }] });
  const share = await order(id, x);
  const initial = tips();
  assert.equal(share.record.valid_until, host().book.head(id).terms.expires);
  await host().book.submit(share);
  await host().book.submit(share);
  await host().book.submit(await order(id, x));
  assert.equal(host().book.view(id, a.id).held.length, 1);
  assert.deepEqual(host().book.head(id).counters, counts);
  assert.deepEqual(tips(), initial);
  await restart();
  assert.equal(host().book.view(id, z.id).held.length, 1);
  assert.deepEqual(await balances(), before);
  await host().book.submit(await order(id, z));
  assert.deepEqual(await balances(), after);
  const settled = tips();
  await assert.rejects(host().book.submit(share));
  assert.deepEqual(tips(), settled);
  await checkCycle(id, ring, [x, z]);
});

test("#32579 a signed hold consumes new credit and its release funds a later leg within one atomic cycle", async t => {
  const { b, x, y, main, staged, core, create, host, quorum, balances, checkCycle } = await fixture(t);
  const id = await create({ mode: "all-atomic", stages: [
    { ops: staged.slice(0, 2) }, { stages: [{ ops: staged.slice(2, 4) }, { ops: staged.slice(4) }] },
  ] });
  await host().book.submit(await quorum(id));
  assert.deepEqual(await balances(), [["7", "2", "0"], ["0", "0", "5"], ["9", "0", "0"]]);
  assert.equal((await core(main).account(b.id)).held, "2");
  const hold = await core(main).hold(hold_id);
  assert.equal(hold.state, "open");
  assert.equal(hold.remaining, "2");
  await checkCycle(id, staged, [x, y]);
});

test("#32579 a late unfunded unit rolls back every currency, every staged hold and the whole attempt once", async t => {
  const { main, b, staged, core, tips, create, host, quorum, balances } = await fixture(t);
  const initial = tips();
  const id = await create({ mode: "all-atomic", stages: [
    { ops: staged.slice(0, -1) }, { ops: [{ ...staged.at(-1), amount: "10" }] },
  ] });
  await host().book.submit(await quorum(id));
  const { book, stages, decisions } = host();
  assert.deepEqual(book.head(id).counters, { ...counts, attempts: 1, legFailures: 1 });
  const failures = book.history(id).filter(event => event.type === "failed");
  assert.equal(failures.length, 1);
  assert.equal(failures[0].detail.reason, "insufficient-funds");
  assert.deepEqual(failures[0].detail.inputs.path, [1]);
  assert.equal(failures[0].detail.inputs.transaction, null);
  assert.deepEqual(stages.totals(id), []);
  assert.deepEqual(decisions.pending(id), []);
  assert.deepEqual(await balances(), before);
  assert.deepEqual(tips(), initial);
  assert.equal((await core(main).account(b.id)).held, "0");
  assert.equal(await core(main).hold(hold_id), null);
});

test("#32579 matching currency denial on an overridden leg blocks combination before debiting an attempt", async t => {
  const { ring, create, host, tips, quorum, balances } = await fixture(t);
  const initial = tips();
  const id = await create({ stages: [{ ops: ring }] }, [{ action: "combine", when: { field: "currency", is: red } }]);
  await assert.rejects(host().book.submit(await quorum(id)), /contract-denied/);
  assert.deepEqual(host().book.head(id).counters, counts);
  assert.deepEqual(tips(), initial);
  assert.deepEqual(await balances(), before);
});

test("#32579 a failed reverse cycle resumes at the atomic child with two signed receipts over the prefix", async t => {
  const { a, b, c, main, ring, create, quorum, host, balances, restart, fund } = await fixture(t);
  const id = await create({ stages: [
    { ops: ring },
    { mode: "all-atomic", stages: [
      { ops: [pay(b, a, "11"), pay(c, b, "5", red)] }, { ops: [pay(a, c, "10", blue)] },
    ] },
  ] });
  await host().book.submit(await quorum(id));
  const paused = host().book.head(id);
  assert.equal(paused.index, 1);
  assert.equal(paused.halt, "failed");
  assert.equal(paused.outputs.length, 1);
  assert.deepEqual(paused.counters, { ...counts, attempts: 1, legFailures: 1 });
  assert.deepEqual(await balances(), after);
  await restart();
  await host().recover(id);
  await fund(blue, a, "1");
  const { book, decisions, stages } = host();
  const resume = await quorum(id, "resume");
  await book.submit(resume[0]);
  await assert.rejects(book.submit({ ...resume[1], receipt: resume[0].receipt }), /contract-receipt/);
  assert.deepEqual(book.head(id).counters, paused.counters);
  await book.submit(resume[1]);
  assert.deepEqual(await balances(), [["11", "0", "0"], ["0", "5", "0"], ["0", "0", "10"]]);
  assert.deepEqual(book.head(id).counters, { ...counts, attempts: 2, legFailures: 1, successes: 1 });
  const events = book.history(id).filter(e => ["advanced", "settled"].includes(e.type));
  assert.deepEqual(events.map(e => [e.detail.attempt, e.detail.stage, e.detail.action]),
    [[1, 0, "execute"], [2, 1, "resume"]]);
  assert.equal(events[0].detail.output, paused.outputs[0]);
  for (const event of events) assert.equal(decisions.complete(event.detail.inputs.transaction), true);
  const totals = stages.totals(id);
  assert.equal(totals.find(row => row.unit === main && row.from === a.id).amount, "11");
  assert.equal(totals.find(row => row.unit === blue && row.from === a.id).amount, "10");
});

test("#32579 a committed decision hides every participant across a mid-apply crash until recovery", async t => {
  const { a, x, y, ring, core, restart, host, create, quorum, balances, tips, checkCycle } = await fixture(t);
  let interrupted;
  await restart((cycle, unit) => {
    interrupted = { cycle, unit };
    throw Error("simulated coordinator interruption");
  });
  const id = await create({ stages: [{ ops: ring }] });
  await assert.rejects(host().book.submit(await quorum(id)), /simulated coordinator interruption/);
  const { cycle, unit: first } = interrupted;
  const decision = host().decisions.decision(cycle);
  assert.equal(decision.contract, id);
  assert.equal(decision.transactions.length, 3);
  assert.ok(decision.transactions.some(row => row.unit === first));
  const hidden = async () => {
    assert.equal(host().decisions.complete(cycle), false);
    assert.deepEqual(host().decisions.pending(id), [decision]);
    for (const { unit, tx_id } of decision.transactions) {
      const ledger = core(unit);
      await assert.rejects(ledger.account(a.id));
      await assert.rejects(ledger.transaction(tx_id));
      await assert.rejects(ledger.log());
      await assert.rejects(ledger.checkpoint());
    }
  };
  await hidden();
  await restart();
  await hidden();
  await host().recover(id);
  assert.deepEqual(await balances(), after);
  const settled = tips();
  await host().recover(id);
  assert.deepEqual(tips(), settled);
  assert.deepEqual(await checkCycle(id, ring, [x, y]), decision);
});

test("#32579 a signed ordinary intent cannot occupy either side of a reserved cycle slot", async t => {
  const { a, b, actor, main, tips, balances } = await fixture(t);
  const reserved = "cyc-" + "7".repeat(64);
  const initial = tips();
  const op = { kind: "transfer", from: a.id, to: b.id, actor: direct(a.id), amount: "1", fee: "0" };
  for (const [nonce, submission_id] of [[reserved, "other"], ["other", reserved]]) {
    const submitted = await proposal(main, nonce, [op], [a, b], { submission_id });
    await assert.rejects(actor(main).submit(submitted), /reserved/);
  }
  assert.deepEqual(await balances(), before);
  assert.deepEqual(tips(), initial);
});
