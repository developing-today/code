import assert from "node:assert/strict";
import test from "node:test";
import { adoptLogOffsets, RehomeError, verifyRehomed } from "../src/d1-rehome.ts";

test("adoptLogOffsets rejects invalid pageSize and respects AbortSignal", async () => {
  const controller = new AbortController();
  controller.abort();
  const fakeSource = {
    logOffsetsReady: () => false,
    backfillLogOffsets: () => {},
    logOffsetsAfter: () => [],
    logHead: () => 0,
    logReservedEnd: () => 0,
    consumerGroupCursors: () => [],
  };
  const fakeTarget = {
    replaceLogOffsets: async () => {},
    importConsumerGroups: async () => {},
    logOffsetsReady: async () => true,
    logHead: async () => 0,
  };

  await assert.rejects(
    () => adoptLogOffsets(fakeSource as never, fakeTarget as never, { pageSize: 0 }),
    /positive safe integer/,
  );
  await assert.rejects(
    () => adoptLogOffsets(fakeSource as never, fakeTarget as never, { signal: controller.signal }),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_aborted",
  );
});

test("verifyRehomed compares sync entry sets in O(N) regardless of order", async () => {
  const canonical = { chains: { alice: [] }, applied: [], waiting: [], forks: {} };
  const source = {
    canonical: () => canonical,
    syncEntries: () => [{ id: "b" }, { id: "a" }],
  };
  const matchingTarget = {
    canonical: async () => canonical,
    syncEntries: async () => [{ id: "a" }, { id: "b" }],
  };
  const mismatchedTarget = {
    canonical: async () => canonical,
    syncEntries: async () => [{ id: "a" }, { id: "c" }],
  };

  assert.equal(await verifyRehomed(source as never, matchingTarget as never), 1);
  await assert.rejects(
    () => verifyRehomed(source as never, mismatchedTarget as never),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_mismatch",
  );
});
