import assert from "node:assert/strict";
import test from "node:test";
import { previewContract } from "../src/payments/contract-preview.mjs";
import { ContractStages } from "../src/payments/contract-stages.mjs";
import { ContractBook, contractTerms } from "../src/payments/contract-terms.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { stage } from "../src/payments/stage.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const unit = "credits", fees = { bps: 1000, flat: "1" };
const actor = id => ({ mode: "direct", principal: id, signer: id });
const pay = (from, to, amount, fee) => ({ kind: "transfer", actor: actor(from), contingent: "all",
  from, to, amount: String(amount), fee: String(fee) });
const graph = label => commitment("preview-test", label);
const cycle = (a, b, c) => ({ mode: "all-atomic", stages: [
  { ops: [pay(a, b, 50, 6)] },
  { stages: [{ ops: [pay(b, c, 44, 4)] }, { ops: [pay(c, a, 40, 4)] }] },
] });

async function fixture(t, template = cycle, settings = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const parties = await Promise.all(Array.from({ length: 3 }, signer));
  const [a, b, c] = parties.map(p => p.id);
  const state = { at: 100, prepares: 0, reads: [], wallets: new Map([[a, "50"], [b, "0"], [c, "0"]]) };
  const now = () => state.at;
  const account = id => ({ id, available: state.wallets.get(id) ?? "0" });
  const driver = new ContractStages(db, { now, async prepare(step) {
    state.prepares++;
    assert.equal(step.stages.length, 1);
    assert.equal(step.check(0), true);
    const result = stage(step.stages[0].ops, { account }, step.at, fees);
    return { current: () => true, transaction: graph("transaction"), digest: graph("outputs"), commit() {
      for (const [id, row] of result.accounts) state.wallets.set(id, row.available);
    } };
  } });
  const book = new ContractBook(db, { now, inFlight: id => driver.inFlight(id), execute: order => driver.apply(order) });
  const record = contractTerms({ unit, creator: a, nonce: "preview", template: template(a, b, c),
    executors: [{ principal: a, delegable: false }], expires: 200, ...settings });
  const { id } = await book.create({ record, signature: await sign(parties[0].key, "contract-create", record) });
  for (const party of parties.filter(p => book.inspect(id, a).parties.includes(p.id))) {
    await book.arm(id, { signer: party.id, signature: await sign(party.key, "contract-arm", record) });
  }
  function preview(options = {}, reader = a) {
    return previewContract(book, driver, id, reader, { now, fees, account(name, key) {
      state.reads.push([name, key]);
      return account(key);
    }, ...options });
  }
  async function execute() {
    const order = book.command(id, { action: "execute", actor: actor(a), nonce: "go" });
    return book.submit({ record: order, signature: await sign(parties[0].key, "contract-order", order) });
  }
  const snapshot = () => ({ contract: book.inspect(id, a), history: book.history(id), totals: driver.totals(id),
    wallets: [...state.wallets], prepares: state.prepares });
  return { a, b, c, state, record, preview, execute, snapshot };
}

const permitted = { canReadBalance: () => true };

test("#32578 oracle: visible legs spend staged net credits in signed order, matching LedgerCore fees", async t => {
  const { a, b, c, preview, state, snapshot } = await fixture(t);
  const before = snapshot();
  const report = preview(permitted);
  assert.equal(report.status, "pass");
  assert.deepEqual(report.parts.map(p => p.path), [[0], [1, 0], [1, 1]]);
  assert.deepEqual(report.parts.map(p => p.balance), ["pass", "pass", "pass"]);
  assert.deepEqual(report.parts.map(p => p.fee), ["pass", "pass", "pass"]);
  assert.deepEqual(state.reads, [[unit, a], [unit, b], [unit, c]]);
  const expected = stage([pay(a, b, 50, 6), pay(b, c, 44, 4), pay(c, a, 40, 4)],
    { account: key => ({ available: state.wallets.get(key) ?? "0" }) }, state.at, fees);
  assert.equal(expected.accounts.get(a).available, "36");
  assert.deepEqual(snapshot(), before);
  assert.ok(Object.isFrozen(report.parts[0]));
  state.wallets.set(a, "49");
  const failed = preview(permitted);
  assert.equal(failed.status, "fail");
  assert.deepEqual(failed.parts.map(p => p.balance), ["fail", "unchecked", "unchecked"]);
  assert.equal(state.prepares, 0);
});

test("#32578 oracle: no balance access by default, no inference from management or spending rights", async t => {
  const { a, b, c, preview, state } = await fixture(t);
  const hidden = preview({ canSpend: () => true, canManage: () => true });
  assert.equal(hidden.status, "unchecked");
  assert.ok(hidden.parts.every(p => p.balance === "unchecked" && p.credit === "unchecked"));
  assert.deepEqual(state.reads, []);
  const access = { canReadBalance: (reader, name, key) => reader === a && name === unit && key !== b };
  const report = preview(access);
  assert.equal(report.status, "unchecked");
  assert.deepEqual(report.parts.map(p => p.balance), ["pass", "unchecked", "pass"]);
  assert.deepEqual(report.parts.map(p => p.credit), ["unchecked", "pass", "pass"]);
  assert.deepEqual(state.reads, [[unit, a], [unit, c]]);
  state.wallets.set(b, "998877665544332211");
  assert.deepEqual(preview(access), report);
  assert.equal(state.reads.some(([, id]) => id === b), false);
  assert.doesNotMatch(JSON.stringify(report), /998877665544332211|available|frozen_by/);
  state.reads = [];
  assert.throws(() => preview(permitted, "f".repeat(64)), /contract-private/);
  assert.deepEqual(state.reads, []);
});

test("#32578 oracle: own parts need explicit consent and an exact, still-readable wallet", async t => {
  const { a, b, preview, state } = await fixture(t);
  const own = { scope: "own", ...permitted };
  const report = preview(own, b);
  assert.equal(report.status, "pass");
  assert.deepEqual(report.parts.map(p => [p.balance, p.credit]), [["unchecked", "pass"], ["pass", "unchecked"]]);
  assert.deepEqual(state.reads, [[unit, b]]);
  let live = true;
  const revoked = preview({ ...own, canReadBalance: () => live,
    account() { live = false; return { id: a, available: "1" }; } });
  assert.equal(revoked.status, "unchecked");
  assert.equal(preview({ ...own, account: () => ({ id: b, available: "1" }) }).status, "unchecked");
  assert.equal(preview({ ...own, canReadBalance: () => Promise.resolve(true) }).status, "unchecked");
  assert.equal(preview({ ...own, account: () => { throw Error("private wallet detail"); } }).status, "unchecked");
  assert.equal(preview({ ...own, account: () => ({ id: a, available: "50", frozen_by: graph("case") }) }).status, "fail");
});

test("#32578 oracle: conditions-only dry runs record rates and cumulative caps without reading wallets", async t => {
  const { preview, state, snapshot } = await fixture(t, cycle, { conditions: [
    { kind: "rate", base: unit, quote: "world", source: { desk: "world" }, test: "gte", numerator: "1", denominator: "2" },
    { kind: "total", unit, max: "133" },
  ] });
  const before = snapshot();
  const rate = () => ({ at: 99, id: graph("print"), numerator: "1", denominator: "2" });
  const report = preview({ scope: "conditions", canReadBalance: () => true, rate });
  assert.deepEqual(report.parts, []);
  assert.deepEqual(report.conditions.map(c => c.status), ["pass", "pass", "fail"]);
  assert.deepEqual(report.conditions.map(c => c.contract[1].observed.total), ["50", "94", "134"]);
  assert.equal(report.conditions[0].contract[0].observed.id, graph("print"));
  assert.equal(preview({ scope: "conditions" }).conditions[0].status, "fail");
  assert.deepEqual(state.reads, []);
  assert.deepEqual(snapshot(), before);
});

test("#32578 oracle: resumed preview starts at the unsettled boundary and never pays the first fee twice", async t => {
  const { preview, execute, snapshot } = await fixture(t, (a, b, c) => ({ stages: [
    { ops: [pay(a, b, 50, 6)] }, { ops: [pay(b, c, 44, 5)] },
  ] }), { conditions: [{ kind: "total", unit, max: "94" }] });
  assert.equal(preview(permitted).status, "pass");
  await execute();
  const before = snapshot();
  assert.equal(before.contract.index, 1);
  const next = preview(permitted);
  assert.equal(next.status, "pass");
  assert.deepEqual(next.parts.map(p => p.path), [[1]]);
  assert.deepEqual(next.conditions[0].contract[0].observed, { before: "50", added: "44", total: "94" });
  assert.equal(preview({ ...permitted, fees: { bps: 1000, flat: "0" } }).parts[0].fee, "fail");
  assert.deepEqual(snapshot(), before);
});

test("#32578 oracle: object-only checks never read balances and expiry does not sweep the book", async t => {
  const { state, preview, snapshot } = await fixture(t, (a, b) => ({ stages: [{ ops: [
    { kind: "object-transfer", actor: actor(a), from: a, to: b, contingent: "all", object: graph("object"),
      hash: graph("hash"), provenance: graph("title") },
  ] }] }));
  const before = snapshot();
  assert.equal(preview(permitted).status, "unchecked");
  assert.equal(preview({ object: (name, op) => name === unit && op.provenance === graph("title") }).status, "pass");
  assert.equal(preview({ object: () => false }).status, "fail");
  state.at = 200;
  assert.throws(() => preview(permitted), /contract-preview-unavailable/);
  assert.deepEqual(state.reads, []);
  assert.deepEqual(snapshot(), before);
});
