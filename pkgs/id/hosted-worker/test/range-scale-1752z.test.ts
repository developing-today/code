// Scale, framing, and asymmetric-parameter convergence tests for range reconciliation.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  DEFAULT_RANGE_PARAMS,
  ENTRY_CHARGE,
  FRAME_CAP,
  KEY_LEN,
  RangeParty,
  allSkip,
  checkBounds,
  checkParams,
  decodeFlight,
  decodeFrame,
  estimateEntryBudgetCharge,
  flightStats,
  frameEntryCount,
  frameFlight,
  idsPerEntry,
  isFlightConverged,
  keyBytes,
  keyFromBytes,
  simulateExchange,
  summarizeSimResult,
  type RangeEntry,
  type RangeParams,
  type SyncKey,
} from "../src/range.ts";

function hex32(seed: number): string {
  return seed.toString(16).padStart(64, "0");
}

function makeKey(authorSeed: number, seq: number, idSeed: number): SyncKey {
  // Model content IDs with nonconstant prefixes, as in the 0426z suite.
  const id = createHash("sha256").update(`id-${idSeed}`).digest("hex");
  return { author: hex32(authorSeed), seq, id };
}

test("checkParams, idsPerEntry, and 72-byte SyncKey round-trip handle 53-bit sequences", () => {
  assert.deepEqual(checkParams(DEFAULT_RANGE_PARAMS), DEFAULT_RANGE_PARAMS);
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, k: 1 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, t: 0 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, frameBudget: 128 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, frameBudget: FRAME_CAP + 1 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, sessionBudget: 100 }));
  assert.equal(idsPerEntry({ ...DEFAULT_RANGE_PARAMS, frameBudget: 256 }), 4);

  const highSeq = 0x1_0000_0005;
  const original = makeKey(0xabc, highSeq, 0xdef);
  const raw = keyBytes(original);
  assert.equal(raw.length, KEY_LEN);
  assert.deepEqual(keyFromBytes(raw), original);

  assert.throws(() => keyBytes(makeKey(1, -1, 1)), RangeError);
  assert.throws(() => keyFromBytes(new Uint8Array(KEY_LEN - 1)));
});

test("flightStats, convergence helpers, budget estimation, and checkBounds enforce invariants", () => {
  const skipEntry: RangeEntry = { upper: new Uint8Array([0x10]), mode: { t: "skip" } };
  const fpEntry: RangeEntry = { upper: new Uint8Array([0x20]), mode: { t: "fp", fp: new Uint8Array(16), count: 5 } };
  const idsEntry: RangeEntry = { upper: null, mode: { t: "ids", ids: [hex32(1), hex32(2)], reply: true } };

  checkBounds([skipEntry, fpEntry, idsEntry]);
  assert.throws(() => checkBounds([idsEntry, skipEntry]));
  assert.throws(() => checkBounds([fpEntry, skipEntry]));
  assert.throws(() => checkBounds([{ upper: new Uint8Array(0), mode: { t: "skip" } }]));

  assert.deepEqual(flightStats([skipEntry, fpEntry, idsEntry]), {
    total: 3,
    skip: 1,
    fp: 1,
    ids: 1,
    idCount: 2,
  });
  assert.equal(isFlightConverged([]), false);
  assert.equal(isFlightConverged([skipEntry]), true);
  assert.equal(allSkip([skipEntry]), true);
  assert.equal(estimateEntryBudgetCharge(skipEntry), ENTRY_CHARGE + 1 + 1);
  assert.equal(estimateEntryBudgetCharge(idsEntry), ENTRY_CHARGE + 0 + 2 + 64);
});

test("RangeParty converges to exact symmetric difference under asymmetric params and multi-frame wire", () => {
  const shared: SyncKey[] = [];
  for (let i = 1; i <= 120; i++) shared.push(makeKey(1, i, i));
  const onlyA: SyncKey[] = [];
  for (let i = 121; i <= 135; i++) onlyA.push(makeKey(2, i, i));
  const onlyB: SyncKey[] = [];
  for (let i = 136; i <= 150; i++) onlyB.push(makeKey(3, i, i));

  assert.throws(() => new RangeParty([shared[0], shared[0]]));

  const partyA = new RangeParty([...shared, ...onlyA]);
  const partyB = new RangeParty([...shared, ...onlyB]);
  const paramsA: RangeParams = { k: 4, t: 4, frameBudget: 512, sessionBudget: 1024 * 1024 };
  const paramsB: RangeParams = { k: 8, t: 6, frameBudget: 384, sessionBudget: 1024 * 1024 };

  const sim = simulateExchange(partyA, paramsA, partyB, paramsB);
  const expectedDiff = new Set([...onlyA.map((k) => k.id), ...onlyB.map((k) => k.id)]);
  assert.deepEqual(sim.learnedA, expectedDiff);
  assert.deepEqual(sim.learnedB, expectedDiff);
  assert.ok(sim.maxFrame <= 512);

  const summary = summarizeSimResult(sim);
  assert.equal(summary.totalLearned, expectedDiff.size * 2);
  assert.ok(summary.bytesPerLearnedItem > 0);

  // Multi-frame round-trip and header pre-read.
  const entries: RangeEntry[] = Array.from({ length: 20 }, (_, i) => ({
    upper: i === 19 ? null : new Uint8Array([i + 1]),
    mode: { t: "fp" as const, fp: new Uint8Array(16).fill(i), count: i + 1 },
  }));
  const frames = frameFlight(entries, 256);
  assert.ok(frames.length > 1);
  const totalCount = frames.reduce((acc, f) => acc + frameEntryCount(f), 0);
  assert.equal(totalCount, entries.length);
  assert.equal(decodeFlight(frames).length, entries.length);

  // Trailing byte and missing last frame are rejected.
  const badFrame = new Uint8Array(frames[0].length + 1);
  badFrame.set(frames[0], 0);
  assert.throws(() => decodeFrame(badFrame));
  assert.throws(() => decodeFlight([frames[0]]));
});
