// Lane C (0200z) scale and hardening tests for src/bridge-session.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_BRIDGE_LIMITS,
  HEADS_PAGE,
  MAX_ANNOUNCED_HEADS,
  TAG,
  decodeBatch,
  detectWithholding,
  encodeBatch,
  encodedBatchBytes,
  encodedEventBytes,
  parseJson,
  parseSessionSnapshot,
  splitBatches,
  summarizeOutcomes,
  type BridgeLimits,
  type BridgeSessionSnapshot,
  type Head,
} from "../src/bridge-session.ts";
import type { BridgeStore, IngestOutcome } from "../src/bridge-store.ts";

const enc = new TextEncoder();

test("splitBatches, encodeBatch, and decodeBatch enforce exact count and byte bounds at scale", () => {
  const limits: BridgeLimits = {
    maxEventBytes: 512,
    maxBatchEvents: 17,
    maxBatchBytes: 2048,
    maxWantIds: 512,
  };

  const events: Uint8Array[] = [];
  for (let i = 0; i < 400; i++) {
    const size = 16 + ((i * 37) % 300);
    const buf = new Uint8Array(size);
    buf.fill((i * 13) & 0xff);
    buf[0] = i & 0xff;
    buf[1] = (i >> 8) & 0xff;
    events.push(buf);
  }

  const batches = splitBatches(events, limits);
  assert.ok(batches.length > 10);

  const flattened: Uint8Array[] = [];
  for (const batch of batches) {
    assert.ok(batch.length > 0 && batch.length <= limits.maxBatchEvents);
    const expectedBytes = encodedBatchBytes(batch);
    assert.ok(expectedBytes <= limits.maxBatchBytes);

    const wire = encodeBatch(batch);
    assert.equal(wire.length, expectedBytes);

    const decoded = decodeBatch(wire, limits);
    assert.equal(decoded.length, batch.length);
    for (let j = 0; j < batch.length; j++) {
      assert.equal(encodedEventBytes(decoded[j]), 4 + batch[j].length);
      assert.deepEqual(decoded[j], batch[j]);
      flattened.push(decoded[j]);
    }
  }

  assert.equal(flattened.length, events.length);

  // Empty batch round-trips cleanly.
  const emptyWire = encodeBatch([]);
  assert.equal(emptyWire.length, 4);
  assert.deepEqual(decodeBatch(emptyWire, limits), []);

  // Oversized single event rejected by splitBatches.
  const tooBig = new Uint8Array(limits.maxBatchBytes - 7); // +4 count +4 len = maxBatchBytes + 1
  assert.throws(() => splitBatches([tooBig], limits), /cannot fit/);
});

test("decodeBatch rejects truncated frames, trailing bytes, count overflow, and event-size overflow", () => {
  const limits: BridgeLimits = {
    maxEventBytes: 32,
    maxBatchEvents: 3,
    maxBatchBytes: 128,
    maxWantIds: 16,
  };

  // Truncated header (< 4 bytes).
  assert.throws(() => decodeBatch(new Uint8Array([0, 0, 1]), limits), /truncated/);

  // Trailing byte after valid batch.
  const valid = encodeBatch([new Uint8Array([1, 2, 3])]);
  const withTrailing = new Uint8Array(valid.length + 1);
  withTrailing.set(valid, 0);
  withTrailing[valid.length] = 0x99;
  assert.throws(() => decodeBatch(withTrailing, limits), /trailing bytes/);

  // Truncated payload.
  assert.throws(() => decodeBatch(valid.subarray(0, valid.length - 1), limits), /truncated/);

  // Over maxBatchEvents.
  const fourEvents = encodeBatch([new Uint8Array([1]), new Uint8Array([2]), new Uint8Array([3]), new Uint8Array([4])]);
  assert.throws(() => decodeBatch(fourEvents, limits), /over the 3-event bound/);

  // Over maxEventBytes.
  const bigEvent = encodeBatch([new Uint8Array(40)]);
  assert.throws(() => decodeBatch(bigEvent, limits), /over the 32-byte bound/);

  // Over maxBatchBytes.
  assert.throws(() => decodeBatch(new Uint8Array(limits.maxBatchBytes + 1), limits), /over the 128-byte bound/);
});

test("parseJson rejects duplicate object keys at any nesting depth and across unicode escapes", () => {
  // Valid large structured payload passes.
  const bigObj: Record<string, unknown> = {
    items: Array.from({ length: 200 }, (_, i) => ({ id: `ev-${i}`, seq: i, nested: { ok: true } })),
  };
  const parsed = parseJson(enc.encode(JSON.stringify(bigObj))) as { items: unknown[] };
  assert.equal(parsed.items.length, 200);

  // Duplicate at root.
  assert.throws(() => parseJson(enc.encode('{"a":1,"a":2}')), /duplicate JSON object key "a"/);

  // Duplicate inside nested array element.
  assert.throws(
    () => parseJson(enc.encode('{"heads":[{"author":"x","next_seq":1,"next_seq":2}]}')),
    /duplicate JSON object key "next_seq"/,
  );

  // Duplicate via unicode escape decoding (\u0061 === "a").
  assert.throws(() => parseJson(enc.encode('{"a":1,"\\u0061":2}')), /duplicate JSON object key "a"/);

  // Same key in sibling objects is allowed.
  const siblings = parseJson(enc.encode('[{"k":1},{"k":2},{"k":3}]')) as { k: number }[];
  assert.equal(siblings.length, 3);
});

test("parseSessionSnapshot validates version-1 shape, hex rangeFlight, and head limits", () => {
  const valid: BridgeSessionSnapshot = {
    v: 1,
    authed: true,
    peerReceiptId: "rcpt-01",
    announced: [
      { author: "author-a", next_seq: 10, head: "ab".repeat(32) },
      { author: "author-b", next_seq: 0, head: null },
    ],
    learned: ["ev-1", "ev-2", "ev-3"],
    rangeFlight: ["00ff10", "deadbeef"],
    spent: 1024,
    closed: false,
    tokenIssued: false,
  };
  const checked = parseSessionSnapshot(valid);
  assert.equal(checked.spent, 1024);
  assert.equal(checked.rangeFlight.length, 2);

  // Bad version, non-finite spent, negative spent, non-hex rangeFlight, invalid head.
  assert.throws(() => parseSessionSnapshot({ ...valid, v: 2 }), /not a bridge session snapshot/);
  assert.throws(() => parseSessionSnapshot({ ...valid, spent: -1 }), /not a bridge session snapshot/);
  assert.throws(
    () => parseSessionSnapshot({ ...valid, spent: Number.POSITIVE_INFINITY }),
    /not a bridge session snapshot/,
  );
  assert.throws(() => parseSessionSnapshot({ ...valid, rangeFlight: ["xyz"] }), /not lowercase hex/);
  assert.throws(() => parseSessionSnapshot({ ...valid, rangeFlight: ["abc"] }), /not lowercase hex/);
  assert.throws(() => parseSessionSnapshot({ ...valid, learned: [123] }), /not a bridge session snapshot/);
  assert.throws(
    () => parseSessionSnapshot({ ...valid, announced: [{ author: "", next_seq: 1, head: null }] }),
    /invalid head entry/,
  );
  assert.throws(
    () => parseSessionSnapshot({ ...valid, announced: [{ author: "a", next_seq: -1, head: null }] }),
    /invalid head entry/,
  );

  // Sanity constants remain aligned with wire bounds.
  assert.equal(DEFAULT_BRIDGE_LIMITS.maxBatchEvents, 64);
  assert.equal(HEADS_PAGE, 2048);
  assert.equal(MAX_ANNOUNCED_HEADS, 32_768);
  assert.equal(TAG.error, 0x1f);
});

test("summarizeOutcomes and detectWithholding accurately aggregate large multi-author frontiers", () => {
  const kinds = ["accepted", "duplicate", "fork", "waiting", "refused"] as const;
  const outcomes: IngestOutcome[] = [];
  for (let i = 0; i < 1000; i++) {
    outcomes.push({ kind: kinds[i % kinds.length] } as unknown as IngestOutcome);
  }
  const summary = summarizeOutcomes(outcomes);
  assert.equal(summary.received, 1000);
  for (const k of kinds) assert.equal(summary[k], 200);

  // Multi-author withholding detection: 30 authors, half caught up, half behind.
  const announced: Head[] = [];
  const authored: { author: string; id: string }[] = [];
  const missing = new Set<string>();
  const heldEntries: { author: string; seq: number; id: string }[] = [];
  const chains = new Map<string, number>();

  for (let a = 0; a < 30; a++) {
    const author = `author-${a.toString().padStart(2, "0")}`;
    const headId = `head-${a}`;
    announced.push({ author, next_seq: 5, head: headId });
    if (a % 2 === 0) {
      chains.set(author, 5);
      heldEntries.push({ author, seq: 4, id: headId });
    } else {
      chains.set(author, 2);
      authored.push({ author, id: `ev-${a}-2` }, { author, id: `ev-${a}-3` });
      missing.add(headId);
    }
  }

  const fakeStore = {
    syncEntries: () => heldEntries,
    chainOf: (author: string) => ({ next_seq: chains.get(author) ?? 0 }),
  } as unknown as BridgeStore;

  const withheld = detectWithholding(announced, fakeStore, authored, missing);
  assert.equal(withheld.length, 15);
  for (const record of withheld) {
    assert.equal(record.announced_next_seq, 5);
    assert.equal(record.actual_next_seq, 2);
    assert.equal(record.undelivered.length, 3);
    assert.deepEqual(record.undelivered, [...record.undelivered].sort());
  }
});
