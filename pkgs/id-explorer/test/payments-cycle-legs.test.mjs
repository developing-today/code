import assert from "node:assert/strict";
import test from "node:test";
import { bundleParts } from "../src/payments/bundle-terms.mjs";
import { checkCycle, cycleLeg, cycleParts, cycleUnits } from "../src/payments/cycle-legs.mjs";
import { commitment } from "../src/payments/signing.mjs";
import { stage } from "../src/payments/stage.mjs";

const a = "a".repeat(64), b = "b".repeat(64), c = "c".repeat(64);
const graph = name => commitment("cycle-test", name);
const actor = id => ({ mode: "direct", signer: id, principal: id });
const part = (from, to) => ({ from, to, actor: actor(from), contingent: "all" });
const pay = (from, to, amount, fee) => ({ kind: "transfer", ...part(from, to), amount, fee });
const title = { kind: "object-transfer", ...part(b, a), object: graph("item"), hash: graph("bytes"),
  provenance: graph("title") };
const hold = { kind: "hold", ...part(b, c), hold_id: "reserve-1", amount: "8", expires: 200,
  conditions: "private terms", on_expiry: "refund" };
const release = { kind: "release", ...part(b, c), hold_id: hold.hold_id, amount: "4" };
const chain = [pay(a, b, "10", "2"), hold, title, release, release, pay(c, a, "8", "0")];
const fees = { bps: 1000, flat: "1" };
const view = { account: id => ({ available: id === a ? "10" : "0" }), hold: () => null };

function projection(ops, postings) {
  const objects = ops.filter(op => op.kind === title.kind)
    .map(({ object, hash, provenance, from, to }) => ({ object, hash, provenance, from, to }));
  return { visibility: "public", unit: "local", at: 100, policy: { class: "B" }, legs: ops.map(cycleLeg),
    bundle: { id: commitment("intent", ops), objects }, postings };
}

test("#32579 oracle: regrouping a signed cycle preserves every per-unit subsequence and repeated leg", () => {
  const extra = { ...pay(b, a, "2", "0"), unit: "elsewhere" };
  const ops = [chain[0], extra, ...chain.slice(1), { ...extra, unit: "local" }];
  const captured = cycleParts(ops);
  assert.deepEqual(captured, ops);
  const groups = cycleUnits(ops, "local");
  assert.deepEqual([...groups.keys()], ["local", "elsewhere"]);
  assert.deepEqual(groups.get("local"), [...chain, pay(b, a, "2", "0")]);
  assert.deepEqual(groups.get("elsewhere"), [pay(b, a, "2", "0")]);
  assert.ok(Object.isFrozen(captured) && Object.isFrozen(captured[0].actor));
  assert.ok(Object.isFrozen(groups.get("local")) && Object.isFrozen(groups.get("local")[0]));
  extra.actor.signer = c;
  assert.equal(groups.get("elsewhere")[0].actor.signer, b);
  assert.equal(captured[1].actor.signer, b);
  assert.throws(() => bundleParts([hold]));
  assert.throws(() => bundleParts([{ ...title, unit: "world" }]));
  assert.throws(() => cycleUnits([title, { ...title, unit: "world" }], "local"));
  assert.throws(() => cycleUnits([title], "../world"));
  assert.equal(cycleParts(Array(64).fill(release)).length, 64);
  assert.throws(() => cycleParts(Array(65).fill(release)));
  assert.throws(() => cycleParts([]));
  assert.throws(() => cycleParts(new Array(1)));
});

test("#32579 oracle: strict personal holds cannot impersonate issuer, exchange or marketplace custody", () => {
  const { conditions, ...incomplete } = hold;
  let invoked = false;
  const accessor = { ...hold, get unit() { invoked = true; return "world"; } };
  for (const invalid of [incomplete, accessor, { ...hold, unit: undefined }, { ...hold, fee: "0" },
    { ...hold, actor: actor(a) }, { ...hold, actor: { ...actor(b), mode: "delegated" } },
    { ...hold, custodian: b }, { ...hold, custodian: "escrow" }, { ...hold, minted: true },
    { ...hold, to: b }, { ...hold, amount: "0" }, { ...hold, on_expiry: "settle" },
    { ...hold, expires: 0 }, { ...hold, expires: 2.5 }, { ...hold, conditions: " " },
    { ...hold, conditions: "x".repeat(257) }, { ...hold, conditions: "id.fx/v1/secret" },
    { ...hold, conditions: "id.market/v1/private" }, { ...hold, hold_id: "fx-give-id" },
    { ...hold, [Symbol("hidden")]: true }, { ...release, contingent: "first" },
    { ...release, kind: "refund" }, { ...release, fee: "0" }, { ...release, conditions },
    { ...release, order_id: "private" }, { ...release, hold_id: "market-first" },
    { ...release, hold_id: "escrow-active" }, { ...release, hold_id: "" }])
    assert.throws(() => cycleParts([invalid]));
  assert.equal(invoked, false);
});

test("#32579 oracle: exact ledger postings fund a hold, two partial releases and the final payment", () => {
  const money = chain.filter(op => op.kind !== title.kind);
  const result = stage(money, view, 100, fees);
  assert.equal(result.holds.get(hold.hold_id).state, "closed");
  assert.deepEqual([a, b, c, "fees"].map(key => result.accounts.get(key).available), ["8", "0", "0", "2"]);
  assert.equal(result.accounts.get(b).held, "0");
  assert.throws(() => stage([hold, money[0]], view, 100, fees), /insufficient-funds/);
  const record = projection(chain, result.outputs);
  checkCycle(record);
  assert.deepEqual(record.legs[1], { kind: "hold", ...part(b, c), amount: "8", hold_id: hold.hold_id,
    expires: 200, on_expiry: "refund", recipient: actor(c) });
  assert.equal(JSON.stringify(record).includes(hold.conditions), false);
  assert.deepEqual(cycleLeg({ ...title, unit: "local" }), { ...title, recipient: actor(a) });
  for (const mutate of [
    r => { r.legs[1].conditions = "private"; }, r => { r.legs[1].expires = r.at; },
    r => { r.legs[3].unit = "another"; }, r => { r.legs[4].recipient = actor(b); },
    r => { r.legs[3].fee = "0"; }, r => { r.legs[3].hold_id = "fx-take-id"; },
    r => { r.legs[3].contingent = "partial"; }, r => { r.legs[4].amount = "5"; },
    r => { r.postings[4].account = "escrow"; }, r => { r.postings[4].balance = "available"; },
    r => { r.postings[5].account = c; }, r => { r.postings.reverse(); }, r => { r.postings.pop(); },
    r => { r.bundle.objects[0].hash = graph("wrong"); }, r => { r.policy.class = "A"; },
    r => { r.visibility = "withheld"; }, r => { r.bundle.id = "local"; },
  ]) {
    const changed = structuredClone(record);
    mutate(changed);
    assert.throws(() => checkCycle(changed));
  }
});

test("#32579 oracle: a prior personal reservation can fund a same-step payment without a fresh hold", () => {
  const ops = [release, pay(c, a, "4", "1")];
  const result = stage(ops, {
    account: key => ({ available: "0", held: key === b ? "4" : "0" }),
    hold: id => ({ hold_id: id, state: "open", owner: b, beneficiary: c, custodian: b,
      amount: "4", remaining: "4", expires: 200, on_expiry: "refund" }),
  }, 100, fees);
  assert.equal(result.accounts.get(a).available, "3");
  assert.equal(result.accounts.get(b).held, "0");
  checkCycle(projection(ops, result.outputs));
});
