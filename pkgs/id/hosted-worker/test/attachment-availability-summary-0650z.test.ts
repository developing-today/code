import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isAttachmentPageHealthy,
  summarizeAttachmentAvailability,
  type AttachmentSource,
} from "../src/attachment-availability.ts";

function makeId(n: number): string {
  return n.toString(16).padStart(64, "0");
}

function makeSource(allIds: string[]): AttachmentSource {
  return {
    backend: "turso",
    partition: { jurisdiction: "us", tier: "tenant-private" },
    db: {
      async execute({ args }) {
        const after = String(args[0]);
        const limit = Number(args[3]);
        const rows = allIds
          .filter((id) => id > after)
          .slice(0, limit)
          .map((content_id) => ({ content_id }));
        return { rows };
      },
    },
  };
}

test("isAttachmentPageHealthy checks zero missing and zero unknown", () => {
  assert.equal(isAttachmentPageHealthy({ counts: { primary: 3, replica: 1, missing: 0, unknown: 0 } }), true);
  assert.equal(isAttachmentPageHealthy({ counts: { primary: 3, replica: 0, missing: 1, unknown: 0 } }), false);
  assert.equal(isAttachmentPageHealthy({ counts: { primary: 3, replica: 0, missing: 0, unknown: 1 } }), false);
});

test("summarizeAttachmentAvailability aggregates multi-page counts, caps sampled IDs, and reports truncation", async () => {
  const ids = [1, 2, 3, 4, 5].map(makeId);
  const source = makeSource(ids);
  const plane = {
    partition: { jurisdiction: "us" as const, tier: "tenant-private" as const },
    async head(id: string) {
      if (id === ids[0]) return { contentId: id, sizeBytes: 10, servedFromReplica: 0 };
      if (id === ids[1]) return { contentId: id, sizeBytes: 10, servedFromReplica: 1 };
      if (id === ids[2]) return null;
      if (id === ids[3]) throw new Error("transient outage");
      return { contentId: id, sizeBytes: 10, servedFromReplica: 0 };
    },
  };

  let tick = 100;
  const now = () => (tick += 5);

  const partial = await summarizeAttachmentAvailability(source, plane, {
    limit: 2,
    maxPages: 2,
    maxCollectedIds: 1,
    now,
  });
  assert.equal(partial.ok, true);
  assert.equal(partial.value.pages, 2);
  assert.equal(partial.value.totalChecked, 4);
  assert.deepEqual(partial.value.counts, { primary: 1, replica: 1, missing: 1, unknown: 1 });
  assert.deepEqual(partial.value.missingIds, [ids[2]]);
  assert.deepEqual(partial.value.unknownIds, [ids[3]]);
  assert.equal(partial.value.truncated, true);
  assert.equal(partial.value.next, ids[3]);

  const invalid = await summarizeAttachmentAvailability(source, plane, { maxPages: 0 });
  assert.equal(invalid.ok, false);
});
