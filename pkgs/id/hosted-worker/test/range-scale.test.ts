import { test } from "node:test";
import assert from "node:assert/strict";
import {
  checkParams,
  DEFAULT_RANGE_PARAMS,
  flightStats,
  KEY_LEN,
  keyBytes,
  keyFromBytes,
  RangeParty,
  simulateExchange,
  type RangeEntry,
  type SyncKey,
} from "../src/range.ts";
import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import { bytesToHex } from "../src/ed25519.ts";

function hex32(label: string): string {
  return bytesToHex(blake3(new TextEncoder().encode(label)));
}

function makeKey(authorIdx: number, seq: number): SyncKey {
  return {
    author: hex32(`author-${authorIdx}`),
    seq,
    id: hex32(`event-${authorIdx}-${seq}`),
  };
}

test("checkParams rejects NaN, Infinity, and non-integer parameters", () => {
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, k: Number.NaN }), /K must be a safe integer/);
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, k: 2.5 }), /K must be a safe integer/);
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, t: Number.NaN }), /T must be a safe integer/);
  assert.throws(() => checkParams({ ...DEFAULT_RANGE_PARAMS, t: 1.2 }), /T must be a safe integer/);
  assert.throws(
    () => checkParams({ ...DEFAULT_RANGE_PARAMS, frameBudget: Number.POSITIVE_INFINITY }),
    /frame budget/,
  );
  assert.throws(
    () => checkParams({ ...DEFAULT_RANGE_PARAMS, sessionBudget: Number.NaN }),
    /session budget/,
  );
});

test("keyBytes and keyFromBytes validate seq range and buffer length", () => {
  const valid = makeKey(1, 42);
  const raw = keyBytes(valid);
  assert.equal(raw.length, KEY_LEN);
  assert.deepEqual(keyFromBytes(raw), valid);

  assert.throws(() => keyBytes({ ...valid, seq: -1 }), RangeError);
  assert.throws(() => keyBytes({ ...valid, seq: 1.5 }), RangeError);
  assert.throws(() => keyBytes({ ...valid, seq: Number.NaN }), RangeError);
  assert.throws(() => keyFromBytes(new Uint8Array(KEY_LEN - 1)), /a sync key must contain 72 bytes/);
  assert.throws(() => keyFromBytes(new Uint8Array(KEY_LEN + 1)), /a sync key must contain 72 bytes/);
});

test("flightStats summarizes entry modes and ID counts accurately", () => {
  const entries: RangeEntry[] = [
    { upper: new Uint8Array([1]), mode: { t: "skip" } },
    { upper: new Uint8Array([2]), mode: { t: "fp", fp: new Uint8Array(16), count: 10 } },
    { upper: new Uint8Array([3]), mode: { t: "ids", ids: ["a", "b", "c"], reply: true } },
    { upper: null, mode: { t: "ids", ids: ["d"], reply: false } },
  ];
  assert.deepEqual(flightStats(entries), {
    total: 4,
    skip: 1,
    fp: 1,
    ids: 2,
    idCount: 4,
  });
});

test("monotonic RangeParty.respond reconciles 256-key skewed sets with exact symmetric diff", () => {
  const shared: SyncKey[] = [];
  for (let i = 0; i < 200; i++) shared.push(makeKey(i % 8, i));
  const onlyA: SyncKey[] = [];
  const onlyB: SyncKey[] = [];
  for (let i = 200; i < 228; i++) onlyA.push(makeKey(i % 4, i));
  for (let i = 228; i < 256; i++) onlyB.push(makeKey((i % 4) + 4, i));

  const partyA = new RangeParty([...shared, ...onlyA]);
  const partyB = new RangeParty([...shared, ...onlyB]);
  const params = checkParams({ ...DEFAULT_RANGE_PARAMS, k: 4, t: 4 });
  const result = simulateExchange(partyA, params, partyB, params);

  const expectedDiff = new Set([...onlyA, ...onlyB].map((k) => k.id));
  assert.deepEqual(result.learnedA, expectedDiff);
  assert.deepEqual(result.learnedB, expectedDiff);
  assert.ok(result.flights >= 2);
});

test("keyBytes and keyFromBytes round-trip across 32-bit and MAX_SAFE_INTEGER boundaries", () => {
  const cases = [0, 1, 0x7fffffff, 0xffffffff, 0x100000000, 0x123456789abcd, Number.MAX_SAFE_INTEGER];
  for (const seq of cases) {
    const key = makeKey(3, seq);
    const raw = keyBytes(key);
    assert.equal(raw.length, KEY_LEN);
    assert.deepEqual(keyFromBytes(raw), key);
  }
  const hiLo = keyBytes(makeKey(3, 0x00123456789abc));
  assert.deepEqual(Array.from(hiLo.subarray(32, 40)), [0x00, 0x00, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]);
});
