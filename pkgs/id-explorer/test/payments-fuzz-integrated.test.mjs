import assert from "node:assert/strict";
import test from "node:test";
import { integratedClasses, generateIntegrated, simulateIntegrated } from "./payment-fuzz/integrated.mjs";

function sample(kind, accepts) {
  const offset = integratedClasses.indexOf(kind);
  assert.ok(offset >= 0);
  for (let seed = offset; seed < 4096; seed += integratedClasses.length) {
    const row = generateIntegrated(seed);
    if (accepts(row.expected)) return row;
  }
  assert.fail("unreachable schedule " + kind);
}
const event = (input, id) => input.events.find(item => item.id === id);
const status = (result, id) => result.journal.find(row => row[0] === id)[1];

test("#32587 integrated traces replay serialized schedules, including large integers and uint32 endpoints", () => {
  const families = new Set(), classes = new Set();
  let large = false;
  for (const seed of [0xffffffff, 0x80000000, ...Array.from({ length: 128 }, (_, i) => i)]) {
    const saved = generateIntegrated(seed);
    families.add(saved.kind);
    const wire = JSON.stringify(saved);
    assert.ok(wire.length < 16_384);
    const input = JSON.parse(wire).input;
    input.events.reverse();
    const actual = simulateIntegrated(input);
    assert.deepEqual(actual, saved.expected, String(seed));
    for (const phase of actual.phases) classes.add(phase[2]);
    if (actual.balances.some(n => BigInt(n) > 2n ** 53n)) large = true;
  }
  assert.deepEqual(families, new Set(integratedClasses));
  assert.deepEqual(classes, new Set(["A", "B", "C"]));
  assert.ok(large);
  for (const seed of [-1, 2 ** 32, 1.2, "3"]) assert.throws(() => generateIntegrated(seed));
});

test("#32587 rank alone decides a competing debit and discards the losing cycle's other currency and hold", () => {
  const { input, expected } = sample("integrated-cycle", row => row.held !== "0");
  assert.deepEqual(simulateIntegrated(input), expected);
  const first = event(input, "ring"), second = event(input, "rival-1");
  assert.equal(first.at, second.at);
  [first.rank, second.rank] = [second.rank, first.rank];
  const lost = simulateIntegrated(input);
  assert.equal(status(lost, first.id), "insufficient-funds");
  assert.equal(status(lost, second.id), "settled");
  assert.equal(lost.held, "0");
  assert.equal(lost.balances[2], input.opening[0]);
  assert.equal(lost.balances[4], input.opening[4]);
  assert.deepEqual(lost.phases, [[second.id, "u", "A", second.at + 50]]);
  assert.deepEqual(lost.counts, [[1, 0, 0, 1]]);
});

test("#32587 a withheld resume or S3 denial keeps the already-settled prefix and does not consume a retry", () => {
  const { input, expected } = generateIntegrated(1);
  assert.equal(input.scenario, "resume");
  // JSON round-trip also lets us edit one receipt independently.
  const withheld = JSON.parse(JSON.stringify(input));
  delete event(withheld, "resume").receipt;
  const actual = simulateIntegrated(withheld);
  assert.equal(status(actual, "resume"), "receipt");
  assert.equal(status(actual, "repeat"), "settled");
  assert.deepEqual(actual.balances, expected.balances);
  assert.deepEqual(actual.counts, expected.counts);
  input.denials = [{ action: "resume", when: { field: "executor", is: input.actor } }];
  const denied = simulateIntegrated(input);
  assert.equal(status(denied, "resume"), "denied");
  assert.equal(denied.counts[0][0], 1);
  assert.equal(denied.balances[0], "0");
  assert.equal(denied.balances[2], "1");
  assert.deepEqual(denied.phases.map(row => row[2]), ["B", "A"]);
});

test("#32587 stale ancestor, peer restriction and missing rate separate admission from condition failure", () => {
  const { input } = sample("integrated-join", result => status(result, "delegate") === "settled");
  const stale = structuredClone(input);
  stale.grants[0].valid_until = event(stale, "delegate").at;
  const invalid = simulateIntegrated(stale);
  assert.equal(status(invalid, "delegate"), "delegation");
  const blocked = structuredClone(input);
  blocked.grants[0].deny[0].when.is = blocked.peer;
  const denied = simulateIntegrated(blocked);
  assert.equal(status(denied, "delegate"), "denied");
  assert.deepEqual(denied.counts, [[0, 0, 0, 0], [0, 0, 0, 0]]);
  assert.deepEqual(invalid.counts, denied.counts);
  input.rate = null;
  const missed = simulateIntegrated(input);
  assert.equal(status(missed, "delegate"), "condition");
  assert.deepEqual(missed.counts, [[1, 0, 1, 0], [1, 0, 1, 0]]);
  assert.deepEqual(missed.balances, input.opening);
});

test("#32587 a mismatched purchase freeze link preserves the entire provisional cascade including fees", () => {
  const { input, expected } = generateIntegrated(3);
  assert.equal(input.scenario, "revoke");
  assert.deepEqual(simulateIntegrated(input), expected);
  const revoked = event(input, "return").ops;
  delete revoked.find(op => op.freeze_id).freeze_id;
  const failed = simulateIntegrated(input);
  assert.ok(failed.frozen);
  assert.equal(status(failed, "return"), "bad-freeze-link");
  assert.equal(failed.balances[8], "0");
  assert.equal(failed.balances[6], "1");
  assert.ok(BigInt(failed.balances[0]) > 0n);
  assert.equal(failed.balances.reduce((sum, n) => sum + BigInt(n), 0n), 0n);
  assert.deepEqual(failed.phases.at(-1), ["freeze", "u", "C", null]);
});
