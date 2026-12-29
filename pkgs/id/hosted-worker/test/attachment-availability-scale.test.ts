import assert from "node:assert/strict";
import { test } from "node:test";
import {
  attachmentPage,
  attachmentPageWithMetrics,
  DEFAULT_HEAD_CONCURRENCY,
  MAX_ATTACHMENT_PAGE_LIMIT,
  type AttachmentSource,
} from "../src/attachment-availability.ts";
import type { Partition } from "../src/references.ts";

const partition: Partition = { jurisdiction: "us", tier: "tenant-private" };
const ids = Array.from({ length: 7 }, (_, i) => String(i + 1).repeat(64));

function mockSource(values: readonly string[]): AttachmentSource {
  return {
    backend: "turso",
    partition,
    db: {
      execute: async ({ args }) => {
        const after = String(args[0]);
        const limit = Number(args[3]);
        const rows = values
          .filter((id) => id > after)
          .slice(0, limit)
          .map((content_id) => ({ content_id }));
        return { rows };
      },
    },
  };
}

test("attachmentPage caps in-flight HEAD probes to opts.concurrency while preserving order", async () => {
  let inFlight = 0;
  let peak = 0;
  const plane = {
    partition,
    head: async (contentId: string) => {
      inFlight++;
      if (inFlight > peak) peak = inFlight;
      await new Promise((resolve) => setTimeout(resolve, 5));
      inFlight--;
      const idx = ids.indexOf(contentId);
      if (idx === 2) return null;
      if (idx === 5) throw new Error("transient_outage");
      return { contentId, sizeBytes: 128, servedFromReplica: idx % 2 === 0 ? 0 : 1 };
    },
  };

  const result = await attachmentPage(mockSource(ids), plane, { limit: 7, concurrency: 2 });
  assert.equal(result.ok, true);
  assert.equal(peak, 2);
  assert.deepEqual(
    result.value.items.map((item) => item.contentId),
    ids,
  );
  assert.deepEqual(result.value.counts, { primary: 3, replica: 2, missing: 1, unknown: 1 });
  assert.equal(result.value.next, null);
});

test("attachmentPage rejects invalid concurrency bounds fail-closed", async () => {
  const plane = {
    partition,
    head: async () => {
      throw new Error("head must not run");
    },
  };
  for (const bad of [0, -1, 1.5, Number.NaN, MAX_ATTACHMENT_PAGE_LIMIT + 1]) {
    const result = await attachmentPage(mockSource(ids), plane, { concurrency: bad });
    assert.equal(result.ok, false);
    assert.equal(result.refusal.kind, "verification");
  }
});

test("attachmentPageWithMetrics reports list, head, and total timing with injected clock", async () => {
  const ticks = [100, 115, 160];
  let cursor = 0;
  const plane = {
    partition,
    head: async (contentId: string) => ({ contentId, sizeBytes: 64, servedFromReplica: 0 }),
  };
  const result = await attachmentPageWithMetrics(mockSource(ids.slice(0, 3)), plane, {
    limit: 3,
    concurrency: DEFAULT_HEAD_CONCURRENCY,
    now: () => ticks[cursor++] ?? 160,
  });
  assert.equal(result.ok, true);
  assert.equal(result.value.metrics.listMs, 15);
  assert.equal(result.value.metrics.headMs, 45);
  assert.equal(result.value.metrics.totalMs, 60);
  assert.equal(result.value.metrics.headCount, 3);
  assert.equal(result.value.metrics.maxConcurrency, 3);
  assert.deepEqual(result.value.metrics.counts, { primary: 3, replica: 0, missing: 0, unknown: 0 });
});
