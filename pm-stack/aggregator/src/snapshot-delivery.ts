import { randomUUID } from "node:crypto";
import { readdir, readFile, rename, rm, mkdir, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { SnapshotRecord } from "./model.ts";
import { isSnapshotRecord, snapshotKey } from "./snapshots.ts";

export interface PendingSnapshotBatch {
  path: string;
  records: SnapshotRecord[];
}

/** Immutable collector batches live beside the replace-only feed until ingestion acknowledges them. */
export function snapshotBatchDirectory(feedFile: string): string {
  return `${feedFile}.snapshot-batches`;
}

export async function stagePendingSnapshotBatch(feedFile: string, records: readonly SnapshotRecord[]): Promise<void> {
  const valid = records.filter(isSnapshotRecord);
  if (valid.length === 0) return;

  const directory = snapshotBatchDirectory(feedFile);
  await mkdir(directory, { recursive: true });
  const id = randomUUID();
  const target = join(directory, `${id}.json`);
  const temporary = `${target}.tmp`;
  try {
    await writeFile(temporary, JSON.stringify(valid), { flag: "wx" });
    await rename(temporary, target);
  } catch (error) {
    await rm(temporary, { force: true }).catch(() => {});
    throw error;
  }
}

/**
 * Transfer the collector's rename-claimed outbox into the durable batch queue.
 * Drain files are intentionally retained until the batch file is atomically
 * published, so a collector crash at any point can be recovered next run.
 */
export async function stageCollectorSnapshotBatch(input: {
  feedFile: string;
  outboxFile: string;
  records: readonly SnapshotRecord[];
}): Promise<SnapshotRecord[]> {
  const drainPath = `${input.outboxFile}.drain-${randomUUID()}`;
  try {
    await rename(input.outboxFile, drainPath);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
  }

  const outboxDirectory = dirname(input.outboxFile);
  const drainPrefix = `${basename(input.outboxFile)}.drain-`;
  const names = await readdir(outboxDirectory).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  });
  const drainFiles = names
    .filter((name) => name.startsWith(drainPrefix))
    .map((name) => join(outboxDirectory, name))
    .sort();
  const all = [...input.records];
  for (const path of drainFiles) {
    const text = await readFile(path, "utf8");
    for (const line of text.split("\n")) {
      if (!line.trim()) continue;
      try {
        const parsed: unknown = JSON.parse(line);
        if (isSnapshotRecord(parsed)) all.push(parsed);
      } catch {
        // Preserve the existing behavior: one malformed JSONL entry does not block valid observations.
      }
    }
  }

  const seen = new Set<string>();
  const records: SnapshotRecord[] = [];
  for (const record of all) {
    if (!isSnapshotRecord(record)) continue;
    const key = snapshotKey(record);
    if (seen.has(key)) continue;
    seen.add(key);
    records.push(record);
  }

  // If this fails, drain files remain and the next collector run retries them.
  await stagePendingSnapshotBatch(input.feedFile, records);
  await Promise.all(drainFiles.map((path) => rm(path)));
  return records;
}

export async function readPendingSnapshotBatches(feedFile: string): Promise<PendingSnapshotBatch[]> {
  const directory = snapshotBatchDirectory(feedFile);
  const names = await readdir(directory).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  });
  const batches: PendingSnapshotBatch[] = [];
  for (const name of names.filter((entry) => entry.endsWith(".json")).sort()) {
    const path = join(directory, name);
    const parsed: unknown = JSON.parse(await readFile(path, "utf8"));
    if (!Array.isArray(parsed) || !parsed.every(isSnapshotRecord)) {
      throw new Error(`invalid pending snapshot batch: ${path}`);
    }
    batches.push({ path, records: parsed });
  }
  return batches;
}

/** A failed remove only causes an idempotent replay on the next ingestion tick. */
export async function acknowledgePendingSnapshotBatch(batch: PendingSnapshotBatch): Promise<void> {
  await rm(batch.path, { force: true });
}
