import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  RANGE_BUCKET_SHIFT,
  RANGE_INDEX_SCHEMA,
  D1_RANGE_INDEX_SCHEMA,
  EVENT_COUNT_SCHEMA,
  RANGE_REBUILD_AUTHORS,
  computeRangeBuckets,
  hexWord,
  idWords,
  xorAggregate,
} from "../src/bridge-store.ts";

function hexId(seed: number): string {
  const a = ((seed * 2654435761) >>> 0).toString(16).padStart(8, "0");
  const b = (((seed + 17) * 2246822519) >>> 0).toString(16).padStart(8, "0");
  const c = (((seed + 31) * 3266489917) >>> 0).toString(16).padStart(8, "0");
  const d = (((seed + 53) * 668265263) >>> 0).toString(16).padStart(8, "0");
  return `${a}${b}${c}${d}${"0".repeat(32)}`;
}

describe("bridge-store range bucket scale & schema invariants (0553z)", () => {
  it("splits 16-byte ID prefixes into four unsigned 32-bit words including max boundary", () => {
    assert.deepEqual(idWords("ffffffff00000000deadbeef12345678" + "a".repeat(32)), [
      0xffffffff,
      0x00000000,
      0xdeadbeef,
      0x12345678,
    ]);
    assert.equal(RANGE_BUCKET_SHIFT, 8);
  });

  it("computes order-independent sorted buckets across 1,024 multi-author entries", () => {
    const authors = ["author-c", "author-a", "author-d", "author-b"];
    const entries: { author: string; seq: number; id: string }[] = [];
    for (let i = 0; i < 1024; i++) {
      entries.push({
        author: authors[i % authors.length],
        seq: i,
        id: hexId(i + 1),
      });
    }

    const forward = computeRangeBuckets(entries);
    const reversed = computeRangeBuckets([...entries].reverse());

    assert.deepEqual(forward, reversed);
    assert.equal(forward.reduce((sum, b) => sum + b.count, 0), 1024);

    // Verify canonical lexicographic author + ascending bucket sort order.
    for (let i = 1; i < forward.length; i++) {
      const prev = forward[i - 1];
      const curr = forward[i];
      const ordered =
        prev.author < curr.author || (prev.author === curr.author && prev.bucket < curr.bucket);
      assert.ok(ordered, `Buckets out of order at index ${i}`);
    }
  });

  it("satisfies XOR self-cancellation when identical IDs are paired in the same bucket", () => {
    const id = hexId(99);
    const paired = computeRangeBuckets([
      { author: "author-x", seq: 1, id },
      { author: "author-x", seq: 2, id },
    ]);
    assert.equal(paired.length, 1);
    assert.equal(paired[0].count, 2);
    assert.deepEqual(paired[0].fp, [0, 0, 0, 0]);
  });

  it("exposes well-formed SQL schema statements and 32-bit XOR/hex SQL expressions", () => {
    const hw = hexWord("id", 1);
    assert.ok(hw.includes("instr('0123456789abcdef'"));
    assert.equal(hw.split("substr(id,").length - 1, 8);

    const xorSql = xorAggregate("fa");
    assert.equal(xorSql.split(">>").length - 1, 32);

    assert.ok(RANGE_INDEX_SCHEMA.length >= 7);
    assert.equal(D1_RANGE_INDEX_SCHEMA.length, RANGE_INDEX_SCHEMA.length + 2);
    assert.equal(EVENT_COUNT_SCHEMA.length, 4);
    assert.ok(RANGE_REBUILD_AUTHORS.includes("bridge_range_buckets"));
    assert.ok(RANGE_REBUILD_AUTHORS.includes("bridge_proof_headers"));
  });
});
