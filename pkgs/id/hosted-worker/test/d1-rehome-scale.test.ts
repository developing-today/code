import assert from "node:assert/strict";
import test from "node:test";
import { rehomeEventLog, RehomeError, type RehomeProgress } from "../src/d1-rehome.ts";
import type { BridgeStore } from "../src/bridge-store.ts";
import type { D1BridgeStore } from "../src/d1-bridge-store.ts";

function emptySource(): BridgeStore {
  return {
    appliedEvents: () => [],
    waitingByArrival: () => [],
    syncEntries: () => [],
    heldEvent: () => undefined,
    canonical: () => ({ chains: {}, applied: [], waiting: [], forks: [] }),
    logOffsetsReady: () => true,
    logOffsetsAfter: () => [],
    logHead: () => 0,
    logReservedEnd: () => 0,
    consumerGroupCursors: () => [],
  } as unknown as BridgeStore;
}

function emptyTarget(): D1BridgeStore {
  return {
    syncEntries: async () => [],
    ingestBatch: async () => [],
    canonical: async () => ({ chains: {}, applied: [], waiting: [], forks: [] }),
    replaceLogOffsets: async () => {},
    importConsumerGroups: async () => {},
    logOffsetsReady: async () => true,
    logHead: async () => 0,
  } as unknown as D1BridgeStore;
}

test("rehomeEventLog aborts fail-closed when AbortSignal is already aborted", async () => {
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(
    () => rehomeEventLog(emptySource(), emptyTarget(), 1_700_000_000_000, { signal: controller.signal }),
    (err: unknown) => err instanceof RehomeError && err.code === "rehome_aborted",
  );
});

test("rehomeEventLog reports batch and timing telemetry on clean empty replay", async () => {
  const phases: RehomeProgress["phase"][] = [];
  const report = await rehomeEventLog(emptySource(), emptyTarget(), 1_700_000_000_000, {
    onProgress: (p) => phases.push(p.phase),
  });
  assert.equal(report.snapshot, 0);
  assert.equal(report.delta, 0);
  assert.equal(report.authors, 0);
  assert.equal(report.batches, 0);
  assert.equal(typeof report.durationMs, "number");
  assert.deepEqual(phases, ["verify_target"]);
});
