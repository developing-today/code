import { describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import {
  backfillFeedToRemote,
  parseFeedBackfillFile,
  type FeedRemote,
  type FeedSnapshotRow,
} from "../src/feed-backfill.ts";

function feedText(overrides: Record<string, unknown> = {}): string {
  return JSON.stringify({
    version: 1,
    generatedAt: "2026-11-30T12:00:00Z",
    quota: { pools: [] },
    attention: { items: [] },
    ...overrides,
  });
}

function remoteWith(initial: FeedSnapshotRow[], calls: string[] = []): FeedRemote {
  const state: FeedSnapshotRow[] = initial.map((row) => ({ ...row }));
  return {
    async loadAll() {
      return state.map((row) => ({ ...row }));
    },
    async insertSnapshots(rows: readonly FeedSnapshotRow[]) {
      calls.push("snapshots");
      state.push(...rows.map((row) => ({ ...row })));
    },
  };
}

describe("agg_feed_snapshots backfill", () => {
  test("the snapshot hash is the sha256 of the file's exact bytes", () => {
    const text = feedText();
    const row = parseFeedBackfillFile(text);
    expect(row.hash).toBe(createHash("sha256").update(text, "utf8").digest("hex"));
    expect(row.hash).toMatch(/^[0-9a-f]{64}$/);
    expect(row.version).toBe(1);
    expect(row.generatedAt).toBe("2026-11-30T12:00:00.000Z");
  });

  test("dry-run plans the import and preserves remote-only snapshots", async () => {
    const older = parseFeedBackfillFile(feedText({ generatedAt: "2026-11-23T12:00:00Z" }));
    const remote = remoteWith([older]);
    const result = await backfillFeedToRemote(parseFeedBackfillFile(feedText()), remote, false);

    expect(result).toMatchObject({ mode: "dry-run", sourceCount: 1, alreadyPresent: 0, imported: 1, verified: false });
    expect(result.conflictingKeys).toEqual([]);
    expect(await remote.loadAll()).toHaveLength(1);
  });

  test("apply inserts the snapshot and verifies it on fresh readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith([], calls);
    const result = await backfillFeedToRemote(parseFeedBackfillFile(feedText()), remote, true);

    expect(result).toMatchObject({ mode: "apply", imported: 1, verified: true });
    expect(calls).toEqual(["snapshots"]);
    expect(await remote.loadAll()).toHaveLength(1);
  });

  test("re-applying the same file is already-present, not a conflict", async () => {
    const remote = remoteWith([]);
    const source = parseFeedBackfillFile(feedText());
    await backfillFeedToRemote(source, remote, true);
    const again = await backfillFeedToRemote(source, remote, true);
    expect(again).toMatchObject({ alreadyPresent: 1, imported: 0, verified: true });
  });

  test("a payload read back with reordered keys still counts as the same snapshot", async () => {
    const source = parseFeedBackfillFile(feedText());
    const reordered: FeedSnapshotRow = {
      ...source,
      payload: { attention: { items: [] }, quota: { pools: [] }, generatedAt: "2026-11-30T12:00:00Z", version: 1 },
    };
    const remote = remoteWith([reordered]);
    const result = await backfillFeedToRemote(source, remote, false);
    expect(result).toMatchObject({ alreadyPresent: 1, imported: 0 });
    expect(result.conflictingKeys).toEqual([]);
  });

  test("different content under the same generatedAt is a conflict and writes nothing", async () => {
    const calls: string[] = [];
    const remote = remoteWith([parseFeedBackfillFile(feedText())], calls);
    const changed = parseFeedBackfillFile(feedText({ quota: { pools: [{ id: "other" }] } }));
    const result = await backfillFeedToRemote(changed, remote, true);

    expect(result.conflictingKeys).toEqual(["2026-11-30T12:00:00.000Z"]);
    expect(result.imported).toBe(0);
    expect(result.verified).toBe(false);
    expect(calls).toEqual([]);
  });

  test("rejects a document whose version is not the literal 1", () => {
    expect(() => parseFeedBackfillFile(feedText({ version: 2 }))).toThrow(/literal version 1/);
  });

  test("rejects a non-object document and invalid JSON", () => {
    expect(() => parseFeedBackfillFile("[1,2]")).toThrow(/JSON object document/);
    expect(() => parseFeedBackfillFile("{nope")).toThrow(/not valid JSON/);
  });

  test("rejects an unparseable generatedAt", () => {
    expect(() => parseFeedBackfillFile(feedText({ generatedAt: "not a date" }))).toThrow(/not parseable/);
  });
});
