import assert from "node:assert/strict";
import test from "node:test";
import { previewContract } from "../src/payments/contract-preview.mjs";
import { ContractBook, contractTerms } from "../src/payments/contract-terms.mjs";
import { ContractStages } from "../src/payments/contract-stages.mjs";
import { sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const red = "red", blue = "blue", b = "b".repeat(64), c = "c".repeat(64);
const leg = (from, to, amount, unit) => ({ from, to, contingent: "all", amount: String(amount),
  actor: { mode: "direct", signer: from, principal: from }, ...(unit && { unit }) });
const pay = (from, to, amount, fee, unit) => ({ ...leg(from, to, amount, unit), kind: "transfer", fee: String(fee) });
const hold = (unit, amount) => ({ ...leg(b, c, amount, unit), kind: "hold", hold_id: "reserve",
  conditions: "private terms", expires: 200, on_expiry: "refund" });
const release = (unit, amount) => ({ ...leg(b, c, amount, unit), kind: "release", hold_id: "reserve" });
const fees = unit => ({ bps: 0, flat: unit === red ? "1" : "2" });

async function fixture(t, template, settings = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const owner = await signer(), a = owner.id;
  const now = () => 100;
  const book = new ContractBook(db, { now });
  const stages = new ContractStages(db, { now, prepare: () => assert.fail("preview cannot prepare settlement") });
  const record = contractTerms({ creator: a, unit: red, nonce: "preview", template: template(a),
    executors: [{ principal: a, delegable: false }], ...settings });
  const { id } = await book.create({ record, signature: await sign(owner.key, "contract-create", record) });
  const before = book.inspect(id, a);
  const reads = [];
  const account = (unit, key) => {
    reads.push([unit, key]);
    return { unit, id: key, held: "0",
      available: unit === red && key === a ? "10" : unit === blue && key === b ? "5" : "0" };
  };
  const preview = options => {
    const result = previewContract(book, stages, id, a, { now, fees, account, canReadBalance: () => true, ...options });
    assert.deepEqual(book.inspect(id, a), before);
    assert.deepEqual(stages.totals(id), []);
    return result;
  };
  return { a, id, account, reads, preview };
}

const mixed = a => ({ mode: "all-atomic", stages: [
  { ops: [pay(a, b, 10, 1), hold(red, 9), pay(b, c, 5, 2, blue)] },
  { stages: [{ ops: [release(red, 4), release(red, 5), pay(c, a, 9, 0), pay(c, a, 3, 0, blue)] }] },
] });

test("#32579 oracle: one flat fee per unit, per-step net credits and staged reservations", async t => {
  const { preview } = await fixture(t, mixed, { conditions: [
    { kind: "total", unit: red, max: "37" }, { kind: "total", unit: blue, max: "8" },
  ] });
  const quotes = [], holds = [];
  const result = preview({ fees(unit) { quotes.push(unit); return fees(unit); }, hold(id) { holds.push(id); } });
  assert.equal(result.status, "pass");
  assert.deepEqual(quotes, [red, blue]);
  assert.deepEqual(holds, []);
  assert.deepEqual(result.parts.map(p => p.unit), [red, red, blue, red, red, red, blue]);
  assert.deepEqual(result.parts.map(p => p.fee), ["pass", null, "pass", null, null, "pass", "pass"]);
  assert.deepEqual(result.parts.filter(p => p.hold).map(p => p.hold), ["pass", "pass", "pass"]);
  assert.deepEqual(result.conditions.map(row => row.contract.map(input => input.observed.total)),
    [["19", "5"], ["37", "8"]]);
  assert.doesNotMatch(JSON.stringify(result), /private terms|remaining|available/);
  assert.equal(preview({ fees: fees(red) }).parts[2].fee, "unchecked");
  assert.equal(preview({ fees: () => fees(red) }).parts[2].fee, "fail");
});

test("#32579 oracle: a permission in one currency reveals no balance in another", async t => {
  const { a, reads, preview, account } = await fixture(t, mixed);
  const access = (reader, unit, key) => reader === a && (unit === red || key !== b);
  const result = preview({ canReadBalance: access });
  assert.equal(result.status, "unchecked");
  assert.equal(result.parts[1].balance, "pass");
  assert.equal(result.parts[2].balance, "unchecked");
  assert.ok(reads.some(([unit, key]) => unit === red && key === b));
  assert.ok(!reads.some(([unit, key]) => unit === blue && key === b));
  const wrong = preview({ account: (unit, key) => ({ ...account(unit, key), unit: red }) });
  assert.equal(wrong.parts[2].balance, "unchecked");
  const short = preview({ account: (unit, key) => unit === blue && key === b ?
    { unit, id: b, available: "4", held: "0" } : account(unit, key) });
  assert.equal(short.parts[2].balance, "fail");
  reads.length = 0;
  assert.equal(preview({ scope: "conditions" }).status, "pass");
  assert.deepEqual(reads, []);
});

test("#32579 oracle: previous reservation needs separate readable held funds and the same-unit proof", async t => {
  const { a, id, preview, account } = await fixture(t, key => ({ stages: [
    { ops: [release(blue, 3), release(blue, 2), pay(c, key, 5, 2, blue)] },
  ] }));
  const entry = { contract: id, unit: blue, hold_id: "reserve", state: "open", remaining: "5", owner: b, beneficiary: c,
    custodian: b, expires: 200, on_expiry: "refund" };
  const wallet = (unit, owner) => ({ ...account(unit, owner), held: owner === b ? "5" : "0" });
  const calls = [];
  const hold = (...args) => { calls.push(args); return entry; };
  const result = preview({ account: wallet, hold });
  assert.equal(result.status, "pass");
  assert.deepEqual(calls, [[blue, "reserve", b, a, id]]);
  assert.equal(entry.remaining, "5");
  assert.equal(preview({ account: wallet }).parts[0].hold, "unchecked");
  assert.equal(preview({ account: wallet, hold: () => ({ ...entry, contract: null }) }).status, "unchecked");
  assert.equal(preview({ account: wallet, hold: () => ({ ...entry, unit: red }) }).status, "unchecked");
  assert.equal(preview({ account: wallet, hold: () => ({ ...entry, remaining: "4" }) }).parts[1].hold, "fail");
  assert.equal(preview({ account: wallet, hold: () => ({ ...entry, expires: 100 }) }).parts[0].hold, "fail");
  assert.equal(preview({ hold }).parts[0].balance, "fail");
  calls.length = 0;
  assert.equal(preview({ canReadBalance: () => false, hold }).status, "unchecked");
  assert.deepEqual(calls, []);
});

test("#32579 oracle: hold names are unit-local and the next stage pays its own flat fee", async t => {
  const { preview } = await fixture(t, a => ({ stages: [
    { ops: [pay(a, b, 10, 1), hold(red, 9), hold(blue, 5)] },
    { ops: [release(blue, 5), release(red, 9), pay(c, a, 9, 1), pay(c, a, 5, 2, blue)] },
  ] }));
  assert.equal(preview().status, "pass");
});
