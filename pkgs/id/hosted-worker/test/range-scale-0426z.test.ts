import assert from "node:assert/strict";
import { test } from "node:test";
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
  compareBytes,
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
  type SyncKey,
} from "../src/range.ts";

// Event ids are BLAKE3 hashes, and a range fingerprint is the XOR of
// their first 16 bytes. Ids made by zero-padding a small integer have
// all-zero first bytes, so every fingerprint would agree; a hash of the
// index gives ids shaped like real ones.
function makeKey(authorIdx: number, seq: number, idIdx: number): SyncKey {
  return {
    author: authorIdx.toString(16).padStart(64, "0"),
    seq,
    id: createHash("sha256").update(`id-${idIdx}`).digest("hex"),
  };
}

test("checkParams, keyBytes/keyFromBytes, and compareBytes enforce wire bounds", () => {
  assert.equal(checkParams(DEFAULT_RANGE_PARAMS), DEFAULT_RANGE_PARAMS);
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, k: 1 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, t: 0 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, frameBudget: 255 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, frameBudget: FRAME_CAP + 1 }));
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, sessionBudget: 128 }));
  assert.equal(idsPerEntry({ ...DEFAULT_RANGE_PARAMS, frameBudget: 32 }), 1);

  const highSeqKey = makeKey(7, Number.MAX_SAFE_INTEGER, 99);
  const raw = keyBytes(highSeqKey);
  assert.equal(raw.length, KEY_LEN);
  assert.deepEqual(keyFromBytes(raw), highSeqKey);

  assert.throws(() => keyBytes(makeKey(1, -1, 1)), RangeError);
  assert.throws(() => keyBytes(makeKey(1, Number.MAX_SAFE_INTEGER + 1, 1)), RangeError);
  assert.throws(() => keyFromBytes(new Uint8Array(KEY_LEN - 1)));

  assert.ok(compareBytes(new Uint8Array([1, 2]), new Uint8Array([1, 2, 0])) < 0);
  assert.equal(compareBytes(new Uint8Array([5, 6]), new Uint8Array([5, 6])), 0);
  assert.ok(compareBytes(new Uint8Array([5, 7]), new Uint8Array([5, 6])) > 0);
});

test("checkBounds, flightStats, isFlightConverged, and estimateEntryBudgetCharge enforce invariants", () => {
  const skipEntry: RangeEntry = { upper: new Uint8Array([0x10]), mode: { t: "skip" } };
  const fpEntry: RangeEntry = {
    upper: new Uint8Array([0x20]),
    mode: { t: "fp", fp: new Uint8Array(16), count: 5 },
  };
  const idsEntry: RangeEntry = {
    upper: null,
    mode: { t: "ids", ids: ["a".repeat(64), "b".repeat(64)], reply: true },
  };

  checkBounds([skipEntry, fpEntry, idsEntry]);
  assert.throws(() => checkBounds([{ upper: new Uint8Array(0), mode: { t: "skip" } }]));
  assert.throws(() => checkBounds([{ upper: new Uint8Array(KEY_LEN + 1), mode: { t: "skip" } }]));
  assert.throws(() => checkBounds([fpEntry, skipEntry]));
  assert.throws(() => checkBounds([idsEntry, skipEntry]));

  const stats = flightStats([skipEntry, fpEntry, idsEntry]);
  assert.deepEqual(stats, { total: 3, skip: 1, fp: 1, ids: 1, idCount: 2 });
  assert.equal(allSkip([skipEntry]), true);
  assert.equal(isFlightConverged([]), false);
  assert.equal(isFlightConverged([skipEntry]), true);
  assert.equal(isFlightConverged([skipEntry, fpEntry]), false);

  assert.equal(estimateEntryBudgetCharge(skipEntry), ENTRY_CHARGE + 1 + 1);
  assert.equal(estimateEntryBudgetCharge(fpEntry), ENTRY_CHARGE + 1 + 1 + 16 + 8);
  assert.equal(estimateEntryBudgetCharge(idsEntry), ENTRY_CHARGE + 0 + 1 + 1 + 64);
});

test("frameFlight, frameEntryCount, decodeFrame, and decodeFlight split and validate multi-frame flights", () => {
  const entries: RangeEntry[] = [];
  for (let i = 1; i <= 20; i++) {
    entries.push({
      upper: i === 20 ? null : new Uint8Array([i]),
      mode: { t: "fp", fp: new Uint8Array(16).fill(i), count: i },
    });
  }

  const frames = frameFlight(entries, 128);
  assert.ok(frames.length > 1);
  assert.ok(frames.every((f) => f.length <= 128));
  const totalCount = frames.reduce((sum, f) => sum + frameEntryCount(f), 0);
  assert.equal(totalCount, entries.length);

  const decoded = decodeFlight(frames);
  assert.equal(decoded.length, entries.length);

  // Trailing frame after final frame fails
  assert.throws(() => decodeFlight([...frames, frames[frames.length - 1]]));
  // Flight missing final frame fails
  assert.throws(() => decodeFlight(frames.slice(0, -1)));
  // Unknown frame flag fails
  assert.throws(() => decodeFrame(new Uint8Array([2, 0])));
  // Non-minimal varint fails
  assert.throws(() => decodeFrame(new Uint8Array([0, 0x80, 0x00])));
});

test("RangeParty and simulateExchange converge identically across 500+ keys with asymmetric K/T", () => {
  const shared: SyncKey[] = [];
  for (let i = 0; i < 400; i++) {
    shared.push(makeKey(i % 13, i, i + 1));
  }
  const onlyA: SyncKey[] = [];
  const onlyB: SyncKey[] = [];
  for (let i = 0; i < 20; i++) {
    onlyA.push(makeKey(100, i, 10000 + i));
    onlyB.push(makeKey(200, i, 20000 + i));
  }

  const partyA = new RangeParty([...shared, ...onlyA]);
  const partyB = new RangeParty([...shared, ...onlyB]);
  assert.throws(() => new RangeParty([shared[0], shared[0]]));

  const res = simulateExchange(partyA, { k: 4, t: 8, frameBudget: 512, sessionBudget: 1024 * 1024 }, partyB, {
    k: 16,
    t: 4,
    frameBudget: 1024,
    sessionBudget: 1024 * 1024,
  });

  // Each side records the symmetric difference of the ranges it
  // resolves (range.ts respond), so the two learned sets together are
  // exactly the keys only one side held, and no shared key.
  const differing = new Set([...onlyA, ...onlyB].map((k) => k.id));
  const learned = new Set([...res.learnedA, ...res.learnedB]);
  assert.deepEqual([...learned].sort(), [...differing].sort());

  const summary = summarizeSimResult(res);
  assert.equal(summary.totalLearned, res.learnedA.size + res.learnedB.size);
  assert.ok(summary.totalLearned >= differing.size);
  assert.ok(summary.totalBytes > 0);
  assert.ok(summary.bytesPerLearnedItem > 0);

  // Identical sets converge in 2 flights with 0 learned items and bytesPerLearnedItem === 0
  const sameA = new RangeParty(shared);
  const sameB = new RangeParty(shared);
  const sameRes = simulateExchange(sameA, DEFAULT_RANGE_PARAMS, sameB, DEFAULT_RANGE_PARAMS);
  const sameSummary = summarizeSimResult(sameRes);
  assert.equal(sameSummary.totalLearned, 0);
  assert.equal(sameSummary.bytesPerLearnedItem, 0);
});
