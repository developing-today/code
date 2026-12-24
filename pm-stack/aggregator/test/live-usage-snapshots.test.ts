// Live source usage(): fleet-feed snapshot history is read without
// writing to the snapshot store, and background ingestion lands feed
// records idempotently. (Moved here from the retired Supabase-export
// suite when the export overlay was removed; the behaviour is generic.)
import { describe, expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadConfig } from "../src/config.ts";
import { extractSaasServices } from "../src/saas-extract.ts";
import type { SnapshotRecord } from "../src/model.ts";
import { SnapshotStore } from "../src/snapshots.ts";
import { readPendingSnapshotBatches, stageCollectorSnapshotBatch } from "../src/snapshot-delivery.ts";
import { liveSource } from "../src/sources/live.ts";

const VIEW = `
## Summary (b) — subscriptions, infrastructure, account tooling

| Service | Plan / price | Allowance sketch | Usage / status | Next date recorded |
|---|---|---|---|---|
| Turso | Starter Free | DB + rows read/written | manual dashboard read needed | unknown |

## Service details (b)

### Turso
- **Plan / price:** Starter Free.
- **Usage / dates:** Not measured — manual dashboard read needed.
- **Last checked:** 2026-10-28.
`;

function liveConfig(dir: string, feedFile: string, snapshotsDir: string) {
  return loadConfig({
    PM_AGG_SOURCE: "live",
    PM_AGG_FEED_FILE: feedFile,
    PM_AGG_SNAPSHOTS_DIR: snapshotsDir,
    PM_AGG_REGISTRY_FILE: join(dir, "registry.json"),
    PM_AGG_COMMENTS_FILE: join(dir, "comments.json"),
    PM_AGG_OPENCHAMBER_STATE: join(dir, "no-state.json"),
    PM_PROJECTOR_URL: "off",
    KANEO_ADMIN_EMAIL: "",
    KANEO_ADMIN_PASSWORD: "",
    GRIST_API_KEY: "",
  });
}

function feedWith(nowIso: string, record: SnapshotRecord): string {
  return JSON.stringify({
    version: 1,
    generatedAt: nowIso,
    quota: { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } },
    attention: [],
    saas: extractSaasServices(VIEW),
    snapshots: [record],
  });
}

function snapshotRecord(nowIso: string): SnapshotRecord {
  return {
    ts: nowIso,
    serviceId: "turso",
    metricId: "rows-read",
    value: 1154,
    unit: "count",
    source: "api",
    observedBy: "fleet-feed-collector",
  };
}

describe("live source usage(): fleet-feed snapshot history", () => {
  test("usage reads feed history without writing to a read-only snapshot store", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-usage-readonly-"));
    const feedFile = join(dir, "fleet-feed.json");
    const snapshotsDir = join(dir, "snapshots");
    const nowIso = new Date().toISOString();
    try {
      await mkdir(snapshotsDir);
      await chmod(snapshotsDir, 0o555);
      await writeFile(feedFile, feedWith(nowIso, snapshotRecord(nowIso)));
      const usage = await liveSource(liveConfig(dir, feedFile, snapshotsDir)).usage();
      expect(usage.services.some((service) => service.id === "turso")).toBe(true);
      expect(await readdir(snapshotsDir)).toEqual([]);
    } finally {
      await chmod(snapshotsDir, 0o755).catch(() => {});
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("collector stages outbox records and recovers a crash-left drain", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-usage-outbox-transfer-"));
    const feedFile = join(dir, "fleet-feed.json");
    const outboxFile = join(dir, "snapshots.outbox.jsonl");
    const recordA = snapshotRecord(new Date().toISOString());
    const recordB = { ...snapshotRecord(new Date(Date.now() + 1000).toISOString()), value: 2200 };
    try {
      await writeFile(outboxFile, `${JSON.stringify(recordA)}\n`);
      expect(await stageCollectorSnapshotBatch({ feedFile, outboxFile, records: [recordB] })).toEqual([
        recordB,
        recordA,
      ]);
      expect(await readFile(outboxFile, "utf8").catch(() => "")).toBe("");
      await writeFile(`${outboxFile}.drain-crash`, `${JSON.stringify(recordA)}\n`);
      const pending = await readPendingSnapshotBatches(feedFile);
      expect(
        pending
          .flatMap((batch) => batch.records)
          .map((record) => record.value)
          .sort(),
      ).toEqual([1154, 2200]);
      expect(await stageCollectorSnapshotBatch({ feedFile, outboxFile, records: [] })).toEqual([recordA]);
      expect(await readdir(`${feedFile}.snapshot-batches`)).toHaveLength(2);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("background ingestion survives feed replacement with two pending batches", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-usage-batches-"));
    const feedFile = join(dir, "fleet-feed.json");
    const pendingDir = `${feedFile}.snapshot-batches`;
    const snapshotsDir = join(dir, "snapshots");
    const timeA = new Date(Date.now() - 1000).toISOString();
    const timeB = new Date().toISOString();
    const recordA = snapshotRecord(timeA);
    const recordB = { ...snapshotRecord(timeB), value: 2200 };
    try {
      const outboxFile = join(dir, "snapshots.outbox.jsonl");
      await stageCollectorSnapshotBatch({ feedFile, outboxFile, records: [recordA] });
      await writeFile(feedFile, feedWith(timeA, recordA));
      await stageCollectorSnapshotBatch({ feedFile, outboxFile, records: [recordB] });
      await writeFile(feedFile, feedWith(timeB, recordB));
      // The replace-only feed now exposes B; A survives in the durable batch queue.
      const source = liveSource(liveConfig(dir, feedFile, snapshotsDir));
      expect(await source.ingestSnapshots?.()).toBe(2);
      expect(await new SnapshotStore(snapshotsDir).byService()).toMatchObject({ turso: [recordA, recordB] });
      expect(await readdir(pendingDir)).toEqual([]);
      expect(await source.ingestSnapshots?.()).toBe(0);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("failed snapshot append keeps pending batches for the next tick", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-usage-retry-"));
    const feedFile = join(dir, "fleet-feed.json");
    const pendingDir = `${feedFile}.snapshot-batches`;
    const nowIso = new Date().toISOString();
    const record = snapshotRecord(nowIso);
    let failNextAppend = true;
    const stored: (typeof record)[] = [];
    const remote = {
      readAll: async () => stored,
      append: async (records: readonly (typeof record)[]) => {
        if (failNextAppend) {
          failNextAppend = false;
          throw new Error("temporary snapshot store outage");
        }
        const seen = new Set(stored.map((row) => `${row.ts}|${row.serviceId}|${row.metricId}`));
        let inserted = 0;
        for (const row of records) {
          const key = `${row.ts}|${row.serviceId}|${row.metricId}`;
          if (!seen.has(key)) {
            seen.add(key);
            stored.push(row);
            inserted += 1;
          }
        }
        return inserted;
      },
    };
    try {
      await stageCollectorSnapshotBatch({
        feedFile,
        outboxFile: join(dir, "snapshots.outbox.jsonl"),
        records: [record],
      });
      await writeFile(feedFile, feedWith(nowIso, record));
      const source = liveSource(liveConfig(dir, feedFile, join(dir, "snapshots")), { snapshotRemote: remote });
      expect(await source.ingestSnapshots?.()).toBe(0);
      expect(await readdir(pendingDir)).toHaveLength(1);
      expect(await source.ingestSnapshots?.()).toBe(1);
      expect(stored).toEqual([record]);
      expect(await readdir(pendingDir)).toEqual([]);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("background ingestion lands feed records idempotently", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-usage-ingest-"));
    const feedFile = join(dir, "fleet-feed.json");
    const snapshotsDir = join(dir, "snapshots");
    const nowIso = new Date().toISOString();
    const record = snapshotRecord(nowIso);
    try {
      await writeFile(feedFile, feedWith(nowIso, record));
      const source = liveSource(liveConfig(dir, feedFile, snapshotsDir));
      expect(await source.ingestSnapshots?.()).toBe(1);
      expect(await source.ingestSnapshots?.()).toBe(0);
      expect(await new SnapshotStore(snapshotsDir).byService()).toMatchObject({ turso: [record] });
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});
