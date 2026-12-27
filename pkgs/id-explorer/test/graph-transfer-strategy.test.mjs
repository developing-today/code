import assert from "node:assert/strict";
import test from "node:test";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { decideTransfer, replayTransfer } from "../graph/transfer-strategy.mjs";

const policy = resolveTransferPolicy();
const evidence = "e".repeat(64);
const authority = { acceptEvidence: row => row.evidence === evidence };
const measured = settings => resolveTransferPolicy({ host: { label: "fixture", settings, evidence } }, authority);
const link = { parallel: 4, latencyMs: 20, bandwidth: 1000, overheadMs: 1, assemblyMs: 40, bundleRatio: 0.5, load: 0.3 };
const inputs = (sizes, options) => ({ ...link, sizes, ratios: sizes.map(() => 1), ...options });
const decide = (inputs, pin = policy) => decideTransfer({ inputs, policy: pin, expectedVersion: pin.version, authority });
const release = Array(10).fill(1000);
const candidate = { bundleBytes: 7000, covered: release.map((_, i) => i), wasteBytes: 0, edgeHot: false };

test("the v1 to v2 update sends only the two changed items and a complete cache sends nothing", () => {
  // The eight unchanged members account for 5,600 compressed bytes.
  const misses = inputs([1000, 1000], {
    candidate: { ...candidate, covered: [0, 1], wasteBytes: 5600 },
  });
  const diff = decide(misses);
  assert.equal(diff.strategy, "individual");
  assert.equal(diff.estimatedBytes, 2000);
  assert.equal(diff.inputs.coverage, 1);
  assert.equal(diff.inputs.wasteBytes, 5600);
  const held = decide(inputs([]));
  assert.equal(held.strategy, "none");
  assert.equal(held.estimatedBytes, 0);
  assert.deepEqual(held.costsMs, { none: 0 });
});

test("cold release, scarce bandwidth and a measured load veto use the same cost model", () => {
  const cold = decide(inputs(release, { candidate }));
  assert.equal(cold.strategy, "reusable");
  assert.equal(cold.estimatedBytes, candidate.bundleBytes);
  assert.deepEqual(cold.costsMs, { individual: 80, custom: 65, reusable: 27 });
  const slow = inputs(release, { candidate, bandwidth: 1, load: 0.9 });
  const compressed = decide(slow);
  assert.equal(compressed.strategy, "custom");
  assert.equal(compressed.reason, "bandwidth");
  assert.equal(compressed.estimatedBytes, 5000);
  assert.equal(compressed.costsMs.custom, 5060);
  assert.equal(compressed.costsMs.reusable, 7020);
  const hot = measured({ loadVeto: 0.9 });
  assert.equal(decide(slow, hot).strategy, "custom", "equality does not exceed the host limit");
  const fallback = decide({ ...slow, load: 0.91 }, hot);
  assert.equal(fallback.strategy, "reusable");
  assert.equal(fallback.reason, "load-veto");
  assert.notEqual(fallback.policy, compressed.policy);
  assert.equal(decide({ ...slow, load: 0.89 }, hot).strategy, "custom");
  assert.equal(decide(inputs(release, { load: 1 }), hot).strategy, "individual");
  // No implicitly guessed veto at maximum load, nor at an intermediate value.
  assert.equal(decide(inputs(release, { load: 1 })).strategy, "custom");
});

test("a reusable candidate pays for its full container and every noncontiguous residual item", () => {
  const request = inputs([600, 50, 200, 150], {
    ratios: [1, 0.5, 0.5, 1], parallel: 2, latencyMs: 40, bandwidth: 100, overheadMs: 2, assemblyMs: 80,
    candidate: { covered: [2, 0], bundleBytes: 400, wasteBytes: 140, edgeHot: true, edgeBandwidth: 400 },
  });
  const decision = decide(request);
  assert.equal(decision.strategy, "reusable");
  assert.equal(decision.inputs.coverage, 0.8, "byte coverage, despite only half the items");
  assert.deepEqual(decision.inputs.covered, [0, 2]);
  assert.equal(decision.estimatedBytes, 575);
  assert.deepEqual(decision.costsMs, { individual: 96.75, custom: 125, reusable: 86.75 });
  const candidate = request.candidate;
  const withCandidate = overrides => decide({ ...request, candidate: { ...candidate, ...overrides } });
  assert.equal(withCandidate({ edgeHot: false }).costsMs.reusable, 89.75);
  assert.equal(withCandidate({ wasteBytes: 141 }).strategy, "individual");
  assert.equal(withCandidate({ covered: [0, 3] }).strategy, "individual");
  assert.equal(decide(request, resolveTransferPolicy({
    user: { label: "user", settings: { cover: 0.81 } },
  })).strategy, "individual");
});

test("partial wins first and strictly below theta, with no invented flat threshold", () => {
  const request = inputs([100], {
    candidate: { covered: [0], bundleBytes: 40, wasteBytes: 0, edgeHot: false },
    objectBytes: 100, diffBytes: 69,
  });
  const diff = decide(request);
  assert.equal(diff.strategy, "partial");
  assert.equal(diff.estimatedBytes, 69);
  assert.equal(diff.costsMs.partial, 20 + 69 / 1000);
  assert.equal(decide({ ...request, diffBytes: 70 }).strategy, "reusable");
  assert.equal(decide({ ...request, diffBytes: 100, candidate: undefined }).strategy, "individual");
  assert.equal(decide(inputs([0], { objectBytes: 0, diffBytes: 0 })).strategy, "individual");
  const changed = resolveTransferPolicy({ app: { label: "app", settings: { diff: 0.6 } } });
  assert.equal(decide(request, changed).strategy, "reusable");
  assert.throws(() => replayTransfer({ policy: changed, decision: diff }), { code: "version" });
});

test("assembly floor is evidence-bound and the strict floor only applies when set", () => {
  const eight = inputs(Array(8).fill(1000));
  assert.equal(decide(eight).strategy, "individual");
  assert.equal(decide(inputs(Array(9).fill(1))).strategy, "custom");
  const withFloor = measured({ assemblyFloorBytes: 8000 });
  const decision = decide(eight, withFloor);
  assert.equal(decision.strategy, "custom");
  assert.equal(decision.settings.assemblyFloorBytes, 8000);
  assert.equal(decide(inputs([7999]), withFloor).strategy, "individual");
  assert.throws(() => decideTransfer({ inputs: eight, policy: withFloor, expectedVersion: withFloor.version }),
    { code: "evidence" });
  assert.throws(() => replayTransfer({ policy: withFloor, decision }), { code: "evidence" });
  const forged = structuredClone(withFloor);
  forged.settings.assemblyFloorBytes++;
  assert.throws(() => decide(eight, forged), { code: "version" });
});

test("an immutable decision replays through the redacted numeric log without any byte source", () => {
  const request = inputs([...release], { candidate: structuredClone(candidate) });
  const decision = decide(request);
  const { policy: version, strategy, estimatedBytes, inputs: logged } = decision;
  const record = JSON.parse(JSON.stringify({ at: 100, seq: 3, completed: false, policy: version,
    strategy, estimatedBytes, actualBytes: 13, inputs: logged }));
  request.sizes[0]++;
  request.candidate.covered.pop();
  for (const field of [decision, decision.settings, logged, logged.sizes, logged.ratios, logged.covered, decision.costsMs])
    assert.ok(Object.isFrozen(field));
  assert.deepEqual(replayTransfer({ policy, decision: record }), decision);
  assert.deepEqual(replayTransfer({ policy, decision: structuredClone(decision) }), decision);
  for (const edit of [
    row => row.estimatedBytes++, row => { row.strategy = "custom"; },
    row => row.inputs.total++, row => row.inputs.covered.pop(),
    row => { row.inputs.coverage = 0.5; }, row => { row.policy = "0".repeat(64); },
  ]) {
    const wrong = structuredClone(record);
    edit(wrong);
    assert.throws(() => replayTransfer({ policy, decision: wrong }));
  }
});

test("bounded numeric inputs reject misleading candidates, stale counters and unsafe projections", () => {
  const invalid = [
    { parallel: 0 }, { bandwidth: 0 }, { load: 1.01 }, { latencyMs: -1 }, { assemblyMs: NaN },
    { ratios: [1] }, { bundleRatio: Infinity }, { ratios: [1, -0] }, { total: 1 }, { private: "name" },
    { ratios: [1, Number.MAX_SAFE_INTEGER] }, { bandwidth: Number.MIN_VALUE },
    { diffBytes: 1 }, { objectBytes: 100, diffBytes: 10 },
    ...[{ covered: [1, 1] }, { covered: [2] }, { covered: [0.5] }, { coverage: 1 },
      { bundleBytes: 0 }, { wasteBytes: 9000 }, { edgeHot: true }, { name: "private" }]
      .map(change => ({ candidate: { ...candidate, covered: [0], ...change } })),
  ];
  for (const change of invalid) assert.throws(() => decide(inputs([100, 100], change)));
  assert.throws(() => decide(inputs(Array(1001).fill(1))));
  assert.throws(() => decide(inputs([1], { objectBytes: 1, diffBytes: 2 })));
  let invoked = false;
  const hidden = Object.defineProperty(inputs([10]), "load", { get() { invoked = true; return 1; } });
  assert.throws(() => decide(hidden));
  assert.equal(invoked, false);
});
