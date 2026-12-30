import assert from "node:assert/strict";
import test from "node:test";
import type { BridgeStore } from "../src/bridge-store.ts";
import type { D1BridgeStore } from "../src/d1-bridge-store.ts";
import { RehomeError, adoptLogOffsets, verifyRehomed } from "../src/d1-rehome.ts";

test("verifyRehomed ignores object key order and fails closed on canonical or sync-set mismatch", async () => {
  const source = {
    canonical: () => ({
      chains: { a1: [{ seq: 0, id: "e1" }], a2: [{ seq: 0, id: "e2" }] },
      applied: ["e1", "e2"],
      waiting: [],
      forks: [],
    }),
    syncEntries: () => [{ id: "e1" }, { id: "e2" }],
  } as unknown as BridgeStore;

  const reorderedTarget = {
    canonical: async () => ({
      forks: [],
      waiting: [],
      applied: ["e1", "e2"],
      chains: { a2: [{ id: "e2", seq: 0 }], a1: [{ id: "e1", seq: 0 }] },
    }),
    syncEntries: async () => [{ id: "e2" }, { id: "e1" }],
  } as unknown as D1BridgeStore;

  assert.equal(await verifyRehomed(source, reorderedTarget), 2);

  const mismatchedSyncTarget = {
    ...reorderedTarget,
    syncEntries: async () => [{ id: "e1" }, { id: "e3" }],
  } as unknown as D1BridgeStore;
  await assert.rejects(
    () => verifyRehomed(source, mismatchedSyncTarget),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_mismatch",
  );
});

test("adoptLogOffsets validates pageSize, drains backfill pages, and verifies target head", async () => {
  const allRows = Array.from({ length: 7 }, (_, i) => ({
    offset: i + 1,
    author: "aa".repeat(32),
    seq: i,
    kind: "event" as const,
  }));
  let backfillCalls = 0;
  let replacedRows: unknown[] = [];
  let importedGroups = 0;

  const source = {
    logOffsetsReady: () => backfillCalls >= 2,
    backfillLogOffsets: () => {
      backfillCalls++;
    },
    logOffsetsAfter: (after: number, limit: number) => allRows.filter((r) => r.offset > after).slice(0, limit),
    logHead: () => 7,
    logReservedEnd: () => 10,
    consumerGroupCursors: () => [{ group: "idx", cursor: 5 }],
  } as unknown as BridgeStore;

  let targetHead = 7;
  const target = {
    replaceLogOffsets: async (rows: unknown[]) => {
      replacedRows = rows;
    },
    importConsumerGroups: async (groups: unknown[]) => {
      importedGroups = groups.length;
    },
    logOffsetsReady: async () => true,
    logHead: async () => targetHead,
  } as unknown as D1BridgeStore;

  for (const bad of [0, -5, 1.5]) {
    await assert.rejects(() => adoptLogOffsets(source, target, { pageSize: bad }), RangeError);
  }

  const adopted = await adoptLogOffsets(source, target, { pageSize: 3 });
  assert.equal(adopted, 7);
  assert.equal(backfillCalls, 2);
  assert.equal(replacedRows.length, 7);
  assert.equal(importedGroups, 1);

  targetHead = 6;
  await assert.rejects(
    () => adoptLogOffsets(source, target, { pageSize: 3 }),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_mismatch",
  );
});

test("adoptLogOffsets aborts mid-backfill when AbortSignal fires", async () => {
  const controller = new AbortController();
  let targetTouched = false;
  const source = {
    logOffsetsReady: () => false,
    backfillLogOffsets: () => {
      controller.abort();
    },
  } as unknown as BridgeStore;
  const target = {
    replaceLogOffsets: async () => {
      targetTouched = true;
    },
  } as unknown as D1BridgeStore;

  await assert.rejects(
    () => adoptLogOffsets(source, target, { pageSize: 2, signal: controller.signal }),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_aborted",
  );
  assert.equal(targetTouched, false);
});
