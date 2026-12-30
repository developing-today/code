import assert from "node:assert/strict";
import test from "node:test";
import { conditionPredicates } from "../player/isolation/conditions.mjs";
import { contractConditions, contractDenials, contractDenied, evaluateContractConditions, liveExecutor,
  verifyExecutor } from "../src/payments/contract-conditions.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";

const a = "1".repeat(64), b = "2".repeat(64), c = "3".repeat(64);
const id = commitment("contract-condition-vector", "signed");
const unit = "world";
const clock = { kind: "window", start: 100, end: 200 };
const cash = { kind: "transfer", unit, from: a, to: b, amount: "4", fee: "1" };
const rate = { kind: "rate", base: unit, quote: "platform", test: "gte",
  numerator: "9007199254740993", denominator: "9007199254740992" };

test("#32578 oracle: half-open executor windows and independent or combined cancel conditions", () => {
  const windows = contractConditions([clock, { ...clock, executor: a, start: 130, end: 140 }]);
  const run = (at, executors, mode) => evaluateContractConditions(windows, { at, executors, mode }).ok;
  for (let at = 99; at <= 201; at++) {
    assert.equal(run(at, [a]), at >= 130 && at < 140);
    assert.equal(run(at, [b]), at >= 100 && at < 200);
    assert.equal(run(at, [a, b]), at >= 130 && at < 140);
    assert.equal(run(at, [a], "any"), at >= 100 && at < 200);
    assert.equal(run(at, [b], "any"), at >= 100 && at < 200);
  }
  assert.ok(evaluateContractConditions([], { at: 0, mode: "any" }).ok);
  for (const wrong of [{ ...clock, start: -1 }, { ...clock, start: 200 }, { ...clock, executor: "wrong" },
    { ...clock, authority: true }, { ...clock, get end() { throw Error("getter called"); } }])
    assert.throws(() => contractConditions([wrong]), /invalid-contract-condition/);
  assert.throws(() => contractConditions(Array(17).fill(clock)));
});

test("#32578 oracle: a named pair source pins one recorded rational observation, with no fallback", () => {
  assert.throws(() => contractConditions([rate]));
  assert.throws(() => contractConditions([{ ...rate, source: "platform" }]));
  assert.throws(() => contractConditions([rate], { platformRate: async () => true }));
  assert.throws(() => contractConditions([{ ...rate, source: { book: false } }]));
  const market = { id, numerator: rate.numerator, denominator: rate.denominator, at: 100 };
  for (const source of [undefined, "platform", { desk: "local" }, { book: true }]) {
    const rules = contractConditions([{ ...rate, ...(source && { source }) }], {
      platformRate: (base, quote) => base === unit && quote === "platform",
    });
    const calls = [];
    const run = row => evaluateContractConditions(rules, { at: 101, rate: (...args) => {
      calls.push(args);
      return row;
    } });
    const result = run(market);
    assert.equal(result.ok, true);
    assert.deepEqual(calls, [[unit, "platform", source ?? "platform", 101]]);
    assert.deepEqual(result.inputs[0].observed, { ...market, base: unit, quote: "platform", source: source ?? "platform" });
    assert.ok(Object.isFrozen(result.inputs[0].observed));
    assert.equal(run({ ...market, numerator: "9007199254740992" }).ok, false);
    assert.equal(run({ ...market, numerator: "9007199254740994" }).ok, true);
    for (const invalid of [null, { ...market, id: "fake" }, { ...market, at: 102 }, { ...market, denominator: "0" }]) {
      const failed = run(invalid);
      assert.equal(failed.ok, false);
      assert.equal(failed.inputs[0].observed, null);
    }
  }
});

test("#32578 oracle: overlapping caps use exact turnover plus staged legs, excluding barter and other units", () => {
  const rules = [{ kind: "total", unit, max: "10" }, { kind: "total", unit, from: a, max: "7" }];
  const legs = [cash, { ...cash, unit: "elsewhere" }, { kind: "object-transfer", unit, from: a }];
  const run = (x, y) => evaluateContractConditions(rules, { at: 100, legs,
    totals: [{ unit, from: a, amount: x }, { unit, from: c, amount: y }] });
  assert.equal(run("3", "3").ok, true);
  assert.deepEqual(run("4", "2").inputs.map(row => row.ok), [true, false]);
  assert.deepEqual(run("3", "4").inputs.map(row => row.ok), [false, true]);
  const big = String(1n << 130n);
  const result = run(big, "0");
  assert.equal(result.ok, false);
  assert.deepEqual(result.inputs[0].observed, { before: big, added: "4", total: String(BigInt(big) + 4n) });
  assert.throws(() => evaluateContractConditions(rules, { at: 100, legs: [{ ...cash, amount: big }], totals: [] }));
  assert.throws(() => evaluateContractConditions(rules, { at: 100, legs }));
});

test("#32578 oracle: free combination, composable S3 restrictions and fail-closed unknown attributes", () => {
  const action = "combine", item = { ...cash, namespace: id, path: ["gear", "glider"], rateType: "fixed" };
  const context = { action, at: 100, executors: [a], components: [item] };
  const when = { all: [
    { field: "party", is: b }, { field: "currency", is: unit }, { field: "namespace", is: id },
    { field: "path", like: "gear/**" }, { field: "amount", gte: "4" },
    { any: [{ field: "op", is: cash.kind }, { field: "op", is: "object-transfer" }] },
    { not: { field: "rateType", is: "floating" } },
  ] };
  const rules = contractDenials([{ action, when }]);
  when.all.length = 0;
  assert.equal(contractDenied([], context), false);
  assert.equal(contractDenied(rules, context), true);
  for (const patch of [{ to: c }, { unit: "different" }, { path: "gearing/a" }, { amount: "3" },
    { rateType: "floating" }])
    assert.equal(contractDenied(rules, { ...context, components: [{ ...item, ...patch }] }), false);
  assert.equal(contractDenied(rules, { ...context, components: [cash] }), true);
  assert.equal(contractDenied(rules, { ...context, action: "resume" }), false);
  assert.throws(() => contractDenials([{ action, when: true }]));
  assert.throws(() => conditionPredicates()({ field: "party", is: b }));
  assert.throws(() => contractDenials([{ action, when: { field: "path", like: "../**" } }]));
  assert.equal(contractDenied([{ action, when: false }], context), true);
});

test("#32578 oracle: resumption restrictions distinguish signer, stop, time, count and additional receipts", () => {
  const action = "resume", context = { action, at: 100, resumes: 1, halt: "failed",
    executors: [a], signers: [c], receipts: [c, b] };
  const rules = contractDenials([{ action, when: { any: [
    { field: "halt", is: "stopped" }, { field: "at", gte: 200 }, { field: "resumes", gte: 2 },
    { not: { field: "executor", is: a } }, { not: { field: "signer", is: c } },
    { not: { field: "receipt", is: b } },
  ] } }]);
  assert.equal(contractDenied(rules, context), false);
  for (const change of [{ halt: "stopped" }, { at: 200 }, { resumes: 2 }, { executors: [b] },
    { signers: [a] }, { receipts: [c] }, { receipts: [] }])
    assert.equal(contractDenied(rules, { ...context, ...change }), true);
});

test("#32578 oracle: delegated execution requires a live attenuated chain and every signed consideration leg", async () => {
  const [owner, middle, user] = await Promise.all(Array.from({ length: 3 }, signer));
  const executor = { principal: owner.id, delegable: true };
  const price = { unit, from: a, to: b, amount: "4", fee: "1" };
  const deny = [{ action: "combine", when: { field: "party", is: b } }];
  const root = { id: "root", issuer: owner.id, delegate: middle.id, contract: id, parent: null,
    start: 10, valid_until: 500, depth: 1, deny, consideration: [price] };
  const revoked = new Set();
  const active = grant => !revoked.has(grant.id);
  const make = async (patch = {}, parent = root) => {
    const leaf = { id: "leaf", issuer: middle.id, delegate: user.id, contract: id, start: 20, valid_until: 300,
      depth: 0, parent: commitment("grant", parent), ...patch };
    const chain = [{ grant: parent, signature: await sign(owner.key, "grant", parent) },
      { grant: leaf, signature: await sign(middle.key, "grant", leaf) }];
    const actor = { mode: "delegated", principal: owner.id, signer: user.id, capability_id: leaf.id,
      chain_hash: commitment("chain", chain) };
    return { actor, chain, contract: id, executor, at: 20, active, legs: [cash] };
  };
  const original = await make();
  const verified = await verifyExecutor(original);
  assert.deepEqual(verified.actor, original.actor);
  assert.deepEqual(verified.chain, original.chain);
  assert.deepEqual(structuredClone(verified).chain, original.chain);
  assert.ok(Object.isFrozen(verified.chain[0].grant));
  assert.deepEqual(verified.consideration, [price]);
  assert.equal(contractDenied(verified.deny, { at: 22, action: "combine", executors: [owner.id],
    components: [cash] }), true);
  assert.equal(verified.current(19), false);
  assert.equal(verified.current(299), true);
  assert.equal(verified.current(300), false);
  assert.equal(liveExecutor(original), true);
  revoked.add("root");
  assert.equal(verified.current(21), false);
  assert.equal(liveExecutor(original), false);
  await assert.rejects(verifyExecutor(original));
  revoked.clear();
  for (const change of [{ depth: 1 }, { start: 0 }, { valid_until: 501 }, { parent: id }, { contract: id + "x" },
    { consideration: [price] }, { delegate: owner.id }, { id: "root" }])
    await assert.rejects(verifyExecutor(await make(change)));
  await assert.rejects(verifyExecutor(await make({}, { ...root, depth: 0 })));
  for (const patch of [{ legs: [] }, { legs: [{ ...cash, fee: "0" }] }, { active: async () => true },
    { actor: { ...original.actor, chain_hash: id } }, { executor: { ...executor, delegable: false } }])
    await assert.rejects(verifyExecutor({ ...original, ...patch }));
  const forged = await make();
  forged.chain[0].signature = "0".repeat(128);
  forged.actor.chain_hash = commitment("chain", forged.chain);
  await assert.rejects(verifyExecutor(forged));
  const direct = { mode: "direct", principal: owner.id, signer: owner.id };
  const personal = await verifyExecutor({ contract: id, at: 21, actor: direct, executor: { ...executor, delegable: false } });
  assert.equal(personal.current(), true);
  assert.equal(contractDenied(personal.deny, { action: "combine", at: 21, executors: [owner.id] }), false);
});
