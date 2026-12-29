import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_AUDIT_MAX_COLLECTED_IDS,
  DEFAULT_AUDIT_MAX_PAGES,
  MAX_ATTACHMENT_PAGE_LIMIT,
  MAX_AUDIT_MAX_PAGES,
  attachmentPageWithMetrics,
  isAttachmentPageHealthy,
  liveReferencePage,
  summarizeAttachmentAvailability,
  type AttachmentSource,
} from "../src/attachment-availability.ts";
import type { Partition } from "../src/references.ts";

const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };
const EU_PRIVATE: Partition = { jurisdiction: "eu", tier: "tenant-private" };
const STAGING: Partition = { jurisdiction: "us", tier: "staging" };

const HEX_IDS = Array.from({ length: 12 }, (_, i) => (i + 1).toString(16).padStart(64, "0"));

function tursoSource(values: readonly string[], partition: Partition = US_PRIVATE): AttachmentSource {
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

test("summarizeAttachmentAvailability paginates, enforces maxPages truncation, and caps collected IDs", async () => {
  const ticks = [0, 5, 20, 20, 24, 34, 34, 37, 50];
  let tickIndex = 0;
  const plane = {
    partition: US_PRIVATE,
    head: async (contentId: string) => {
      const idx = HEX_IDS.indexOf(contentId);
      if (idx % 4 === 1) return null; // missing: indices 1, 5, 9
      if (idx % 4 === 3) throw new Error("r2_timeout"); // unknown: indices 3, 7, 11
      return { contentId, sizeBytes: 256, servedFromReplica: idx % 4 === 0 ? 0 : 1 };
    },
  };

  const result = await summarizeAttachmentAvailability(tursoSource(HEX_IDS), plane, {
    limit: 3,
    concurrency: 2,
    maxPages: 3,
    maxCollectedIds: 1,
    now: () => ticks[tickIndex++] ?? 50,
  });
  assert.equal(result.ok, true);
  if (!result.ok) return;

  assert.equal(result.value.pages, 3);
  assert.equal(result.value.totalChecked, 9);
  assert.equal(result.value.truncated, true);
  assert.equal(result.value.next, HEX_IDS[8]);
  assert.deepEqual(result.value.counts, { primary: 3, replica: 2, missing: 2, unknown: 2 });
  assert.deepEqual(result.value.missingIds, [HEX_IDS[1]]);
  assert.deepEqual(result.value.unknownIds, [HEX_IDS[3]]);
  assert.equal(result.value.totalListMs, 5 + 4 + 3);
  assert.equal(result.value.totalHeadMs, 15 + 10 + 13);
  assert.equal(result.value.totalMs, 20 + 14 + 16);
});

test("summarizeAttachmentAvailability rejects invalid maxPages and maxCollectedIds fail-closed", async () => {
  let headCalls = 0;
  const plane = {
    partition: US_PRIVATE,
    head: async (contentId: string) => {
      headCalls++;
      return { contentId, sizeBytes: 16, servedFromReplica: 0 };
    },
  };

  for (const maxPages of [0, -2, 1.5, Number.NaN, MAX_AUDIT_MAX_PAGES + 1]) {
    const res = await summarizeAttachmentAvailability(tursoSource(HEX_IDS), plane, { maxPages });
    assert.equal(res.ok, false);
    if (!res.ok) assert.equal(res.refusal.kind, "verification");
  }
  for (const maxCollectedIds of [-1, 0.5, Number.NaN]) {
    const res = await summarizeAttachmentAvailability(tursoSource(HEX_IDS), plane, { maxCollectedIds });
    assert.equal(res.ok, false);
    if (!res.ok) assert.equal(res.refusal.kind, "verification");
  }
  assert.equal(headCalls, 0);
  assert.equal(DEFAULT_AUDIT_MAX_PAGES, 10);
  assert.equal(DEFAULT_AUDIT_MAX_COLLECTED_IDS, 100);
});

test("liveReferencePage fails closed on partition mismatch, staging tier, bad cursor, unsorted rows, and D1 errors", async () => {
  const mismatch = await liveReferencePage(tursoSource(HEX_IDS, US_PRIVATE), { partition: EU_PRIVATE }, {});
  assert.equal(mismatch.ok, false);
  if (!mismatch.ok) assert.equal(mismatch.refusal.kind, "unavailable");

  const staging = await liveReferencePage(tursoSource(HEX_IDS, STAGING), { partition: STAGING }, {});
  assert.equal(staging.ok, false);
  if (!staging.ok) assert.equal(staging.refusal.kind, "unavailable");

  const badCursor = await liveReferencePage(tursoSource(HEX_IDS), { partition: US_PRIVATE }, { after: "not-hex" });
  assert.equal(badCursor.ok, false);
  if (!badCursor.ok) assert.equal(badCursor.refusal.kind, "verification");

  const badLimit = await liveReferencePage(
    tursoSource(HEX_IDS),
    { partition: US_PRIVATE },
    { limit: MAX_ATTACHMENT_PAGE_LIMIT + 1 },
  );
  assert.equal(badLimit.ok, false);
  if (!badLimit.ok) assert.equal(badLimit.refusal.kind, "verification");

  const unsortedSource: AttachmentSource = {
    backend: "turso",
    partition: US_PRIVATE,
    db: {
      execute: async () => ({ rows: [{ content_id: HEX_IDS[2] }, { content_id: HEX_IDS[1] }] }),
    },
  };
  const unsorted = await liveReferencePage(unsortedSource, { partition: US_PRIVATE }, { limit: 2 });
  assert.equal(unsorted.ok, false);
  if (!unsorted.ok) assert.equal(unsorted.refusal.kind, "verification");

  const failingD1: AttachmentSource = {
    backend: "d1",
    partition: US_PRIVATE,
    db: {
      prepare: () => ({
        bind: () => ({
          all: async () => ({ success: false, results: [] }),
        }),
      }),
    } as unknown as Extract<AttachmentSource, { backend: "d1" }>["db"],
  };
  const d1Err = await liveReferencePage(failingD1, { partition: US_PRIVATE }, { limit: 2 });
  assert.equal(d1Err.ok, false);
  if (!d1Err.ok) assert.equal(d1Err.refusal.kind, "unavailable");
});

test("attachmentPageWithMetrics classifies malformed HEAD payloads as unknown and isAttachmentPageHealthy reflects state", async () => {
  const subset = HEX_IDS.slice(0, 4);
  const plane = {
    partition: US_PRIVATE,
    head: async (contentId: string) => {
      if (contentId === subset[0]) return { contentId, sizeBytes: 10, servedFromReplica: 0 };
      if (contentId === subset[1]) return { contentId, sizeBytes: 10, servedFromReplica: 2 };
      if (contentId === subset[2]) return { contentId: subset[0]!, sizeBytes: 10, servedFromReplica: 0 };
      return { contentId, sizeBytes: 10, servedFromReplica: -1 };
    },
  };

  const res = await attachmentPageWithMetrics(tursoSource(subset), plane, { limit: 4, concurrency: 4 });
  assert.equal(res.ok, true);
  if (!res.ok) return;

  assert.deepEqual(res.value.page.counts, { primary: 1, replica: 1, missing: 0, unknown: 2 });
  assert.equal(isAttachmentPageHealthy(res.value.page), false);
  assert.equal(isAttachmentPageHealthy({ counts: { primary: 2, replica: 3, missing: 0, unknown: 0 } }), true);
  assert.equal(isAttachmentPageHealthy({ counts: { primary: 2, replica: 0, missing: 1, unknown: 0 } }), false);
});
