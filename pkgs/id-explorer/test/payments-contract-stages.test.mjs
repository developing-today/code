import assert from "node:assert/strict";
import test from "node:test";
import { ContractStages, stagePlan, stageTemplate } from "../src/payments/contract-stages.mjs";
import { ContractBook, contractTerms } from "../src/payments/contract-terms.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { LedgerError, stage } from "../src/payments/stage.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const actor = key => ({ mode: "direct", signer: key.id, principal: key.id });
const pay = (from, to, n, conditions = []) => ({
  ops: [{ kind: "transfer", from: from.id, to: to.id, amount: String(n),
    contingent: "all", fee: "0", actor: actor(from) }], conditions,
});
const limits = { attempts: 4, successes: 1, conditionFailures: 3, legFailures: 3 };
const unit = "credits";

// Use the real signed contract, executor admission and LedgerCore staging
// calculation. Only the account persistence adapter is local to this test.
async function fixture(t, build, settings = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const [a, b, x] = await Promise.all([signer(), signer(), signer()]);
  const state = { at: 100, steps: [], single: false, live: true };
  const now = () => state.at;
  const sql = (query, ...args) => db.sql.exec(query, ...args).toArray();
  sql("CREATE TABLE funds(account TEXT PRIMARY KEY, available TEXT NOT NULL)");
  const set = (key, available) => sql("INSERT OR REPLACE INTO funds VALUES(?,?)", key, available);
  const balance = key => sql("SELECT available FROM funds WHERE account=?", key)[0]?.available ?? "0";
  const balances = () => [balance(a.id), balance(b.id)];
  set(a.id, "10");
  async function prepare(step) {
    state.steps.push([step.attempt, step.position]);
    const current = () => state.live;
    const ops = [];
    let prepared;
    for (const [index, leaf] of step.stages.entries()) {
      if (!step.check(index)) return { failure: "condition", reason: "condition-unmet", index, current };
      ops.push(...leaf.ops);
      try {
        // Stage the entire prefix against the same untouched accounts.
        prepared = stage(ops, { account: key => ({ available: balance(key) }) }, step.at);
      } catch (e) {
        if (!(e instanceof LedgerError)) throw e;
        return { failure: "leg", index, reason: e.message, current };
      }
    }
    const transaction = commitment("test-transaction",
      { contract: step.contract, attempt: step.attempt, position: step.position, ops });
    const digest = commitment("outputs", { transaction, outputs: prepared.outputs });
    await state.duringPrepare?.(step);
    return { current, transaction, digest, commit() {
      for (const [id, account] of prepared.accounts) set(id, account.available);
    } };
  }

  const open = () => {
    const driver = new ContractStages(db, { now, prepare });
    const book = new ContractBook(db, { now, inFlight: id => driver.inFlight(id),
      execute: order => state.single ? driver.apply(order) : driver.run(order, book) });
    return { driver, book };
  };
  const { driver, book } = open();
  const record = contractTerms({ unit, creator: a.id, template: build(a, b), nonce: "create", limits,
    executors: [{ principal: x.id, delegable: false }], ...settings });
  const { id } = await book.create({ record, signature: await sign(a.key, "contract-create", record) });
  for (const party of [a, b]) await book.arm(id,
    { signer: party.id, signature: await sign(party.key, "contract-arm", record) });
  let serial = 0;
  async function command(action, receipt = true) {
    const record = book.command(id, { action, actor: actor(x), nonce: "order-" + ++serial });
    const signature = await sign(x.key, "contract-order", record);
    const signed = { record, signature };
    if (receipt && ["resume", "continue"].includes(action))
      signed.receipt = await sign(x.key, "contract-receipt", book.results(id));
    return signed;
  }
  const act = async (...args) => book.submit(await command(...args));
  const head = () => book.head(id);
  const total = key => driver.totals(id).find(row => row.from === key.id)?.amount ?? "0";
  return { id, driver, book, a, b, x, state, open, sql, set, balances, total, act, command, head };
}

test("#32578 step boundaries follow signed nesting and cap the entire atomic submission at 64 operations", async () => {
  const [a, b] = await Promise.all([signer(), signer()]);
  const leaf = pay(a, b, 1);
  const nested = { stages: [leaf, { mode: "all-atomic", stages: [leaf, { stages: [leaf, leaf] }] }] };
  const compiled = stageTemplate(nested);
  assert.equal(compiled.mode, "stage-atomic");
  assert.ok(Object.isFrozen(compiled.stages[0].ops[0]));
  assert.deepEqual(stagePlan(compiled).map(step => step.stages.map(s => s.path)),
    [[[0]], [[1, 0], [1, 1, 0], [1, 1, 1]]]);
  assert.equal(stagePlan({ ...nested, mode: "all-atomic" }).length, 1);
  const many = { ops: Array(64).fill(leaf.ops[0]) };
  assert.equal(stagePlan({ stages: [many, many] }).length, 2);
  assert.throws(() => stageTemplate({ mode: "all-atomic", stages: [many, leaf] }));
  assert.throws(() => stageTemplate({ stages: [{ ...leaf, executors: [a.id, a.id], threshold: 1 }] }));
  assert.throws(() => stageTemplate({ stages: new Array(1) }));
  assert.throws(() => stageTemplate({ stages: [leaf], [Symbol("option")]: true }));
  let invoked = false;
  assert.throws(() => stageTemplate({ get stages() { invoked = true; return [leaf]; } }));
  assert.equal(invoked, false);
});

test("#32578 a failed all-atomic child leaves no partial movement and resume signs only the remaining frontier", async t => {
  const f = await fixture(t, (a, b) => ({ stages: [pay(a, b, 10), { mode: "all-atomic", stages: [
    pay(b, a, 6), pay(a, b, 4, [{ kind: "window", start: 150, end: 250 }]),
  ] }] }), { conditions: [{ kind: "total", unit, max: "20" }] });
  const { act, head, a, b, id, balances, total, state, book, command } = f;
  await act("execute");
  assert.deepEqual(balances(), ["0", "10"]);
  assert.equal(head().index, 1);
  assert.equal(head().halt, "failed");
  assert.equal(head().outputs.length, 1);
  assert.equal(total(a), "10");
  assert.equal(total(b), "0");
  assert.deepEqual(head().counters, { attempts: 1, successes: 0, legFailures: 0, conditionFailures: 1 });
  const prior = head().counters;
  await assert.rejects(act("resume", false));
  const wrong = await command("resume");
  wrong.receipt = await sign(b.key, "contract-receipt", book.results(id));
  await assert.rejects(book.submit(wrong));
  assert.deepEqual(head().counters, prior);
  state.at = 151;
  await act("resume");
  assert.deepEqual(state.steps, [[1, 0], [1, 1], [2, 1]]);
  assert.deepEqual(balances(), ["2", "8"]);
  assert.equal(total(a), "14");
  assert.equal(total(b), "6");
  assert.deepEqual(head().counters, { attempts: 2, successes: 1, legFailures: 0, conditionFailures: 1 });
  assert.equal(head().status, "exhausted");
  assert.ok(JSON.stringify(book.history(id)).includes('"before":"16"'));
});

test("#32578 an all-atomic parent contains stage-atomic children, failing once and retrying from zero", async t => {
  const { a, b, act, balances, total, state, set, head, sql } = await fixture(t, (a, b) =>
    ({ mode: "all-atomic", stages: [pay(a, b, 10), { stages: [pay(b, a, 11), pay(a, b, 5)] }] }));
  await act("execute");
  assert.deepEqual(balances(), ["10", "0"]);
  assert.equal(total(a), "0");
  assert.equal(head().counters.legFailures, 1);
  assert.equal(head().counters.attempts, 1);
  assert.equal(head().index, 0);
  assert.equal(head().halt, null);
  assert.equal(sql("SELECT * FROM contract_stage_outputs").length, 0);
  set(b.id, "1");
  await act("execute");
  assert.deepEqual(state.steps, [[1, 0], [2, 0]]);
  assert.deepEqual(balances(), ["6", "5"]);
  assert.equal(total(a), "15");
  assert.equal(total(b), "11");
  assert.equal(sql("SELECT * FROM contract_stage_outputs").length, 1);
});

test("#32578 a signed stop inside a stage-atomic child invalidates its all-atomic parent's entire write", async t => {
  const f = await fixture(t, (a, b) => ({ mode: "all-atomic",
    stages: [pay(a, b, 10), { stages: [pay(b, a, 6), pay(a, b, 3)] }] }));
  const { act, id, state, head, driver, balances, total, a, book } = f;
  assert.equal(driver.inFlight(id), null);
  state.duringPrepare = async step => {
    assert.deepEqual(driver.inFlight(id), { order: step.order.id, epoch: step.order.epoch,
      index: 0, attempt: 1, path: [1, 1] });
    await act("stop");
  };
  await assert.rejects(act("execute"), /stale-contract-order/);
  assert.equal(driver.inFlight(id), null);
  assert.deepEqual(balances(), ["10", "0"]);
  assert.equal(total(a), "0");
  assert.equal(head().halt, null);
  assert.deepEqual(head().counters, { attempts: 1, successes: 0, conditionFailures: 0, legFailures: 0 });
  assert.ok(book.history(id).some(event => event.type === "stopped"));
  state.duringPrepare = null;
  await act("execute");
  assert.deepEqual(state.steps, [[1, 0], [2, 0]]);
  assert.deepEqual(balances(), ["3", "7"]);
});

const pair = (a, b) => ({ stages: [pay(a, b, 10), pay(b, a, 3)] });

test("#32578 a crash at a durable per-unit boundary neither repeats settlement nor spends a second attempt", async t => {
  const { act, head, state, balances, open, id, sql } = await fixture(t, pair);
  state.single = true;
  await act("execute");
  assert.equal(head().running, true);
  assert.deepEqual(balances(), ["0", "10"]);
  const { driver, book } = open();
  await driver.recover(book, id);
  await driver.recover(book, id);
  assert.deepEqual(balances(), ["3", "7"]);
  assert.deepEqual(state.steps, [[1, 0], [1, 1]]);
  assert.equal(head().counters.attempts, 1);
  assert.equal(head().counters.successes, 1);
  assert.throws(() => sql("DELETE FROM contract_stage_outputs"));
});

test("#32578 stopped is neither success nor failure, and requires a signed resume even after restart", async t => {
  const { state, act, head, balances, open, id } = await fixture(t, pair);
  state.single = true;
  await act("execute");
  await act("stop");
  assert.equal(head().halt, "stopped");
  assert.deepEqual(head().counters, { attempts: 1, successes: 0, conditionFailures: 0, legFailures: 0 });
  const { book, driver } = open();
  await driver.recover(book, id);
  assert.deepEqual(balances(), ["0", "10"]);
  await assert.rejects(act("resume", false));
  await act("resume");
  assert.deepEqual(balances(), ["3", "7"]);
  assert.equal(head().counters.attempts, 2);
});

test("#32578 per-stage arming cannot auto-advance on recovery and cancellation kills the remainder", async t => {
  const { act, head, balances, open, id } = await fixture(t, pair, { scope: "per-stage" });
  await act("execute");
  const { driver, book } = open();
  await driver.recover(book, id);
  assert.deepEqual(balances(), ["0", "10"]);
  await assert.rejects(act("continue", false));
  await act("cancel");
  assert.equal(head().status, "cancelled");
  await driver.recover(book, id);
  assert.deepEqual(balances(), ["0", "10"]);
});

test("#32578 stale preparations and SQL faults cannot separate account writes from counters and volume", async t => {
  const { act, head, state, sql, balances, a, total } = await fixture(t, pair);
  sql("CREATE TRIGGER fault BEFORE INSERT ON contract_stage_outputs BEGIN SELECT RAISE(ABORT,'fault'); END");
  await assert.rejects(act("execute"));
  assert.deepEqual(balances(), ["10", "0"]);
  assert.equal(head().counters.attempts, 0);
  assert.equal(total(a), "0");
  sql("DROP TRIGGER fault");
  state.duringPrepare = () => { state.live = false; };
  await assert.rejects(act("execute"));
  assert.deepEqual(balances(), ["10", "0"]);
  assert.equal(head().counters.attempts, 0);
  assert.equal(total(a), "0");
});
