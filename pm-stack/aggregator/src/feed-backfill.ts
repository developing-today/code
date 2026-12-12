import { createHash } from "node:crypto";

/** One agg_feed_snapshots row: one published fleet-feed.json document
 * under its (generated_at, hash) identity — generated_at is the key,
 * hash is the sha256 of the file, version is the document's literal
 * version (1), and payload is the document exactly as written
 * (migration 20261129_0007). */
export interface FeedSnapshotRow {
  generatedAt: string;
  version: 1;
  hash: string;
  payload: Record<string, unknown>;
}

/** Backfill and the later live writer share this narrow remote contract. */
export interface FeedRemote {
  loadAll(): Promise<FeedSnapshotRow[]>;
  insertSnapshots(rows: readonly FeedSnapshotRow[]): Promise<void>;
}

export interface FeedBackfillReport {
  mode: "dry-run" | "apply";
  sourceCount: number;
  alreadyPresent: number;
  imported: number;
  conflictingKeys: string[];
  verified: boolean;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizedInstant(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`${what} is not a timestamp string`);
  const epoch = Date.parse(value);
  if (!Number.isFinite(epoch)) throw new Error(`${what} is not parseable`);
  return new Date(epoch).toISOString();
}

/** Deterministic JSON for content comparison: a payload read back
 * from jsonb may carry its keys in any order, so rows compare by
 * canonical form, never by raw text. */
export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value) ?? "null";
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  const entries = Object.entries(value as Record<string, unknown>)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([key, entry]) => `${JSON.stringify(key)}:${canonicalJson(entry)}`);
  return `{${entries.join(",")}}`;
}

function canonicalSnapshot(row: FeedSnapshotRow): string {
  return canonicalJson({
    generatedAt: new Date(row.generatedAt).toISOString(),
    version: row.version,
    hash: row.hash,
    payload: row.payload,
  });
}

/** Parse without the feed reader's sanitizing recovery behavior
 * (loadFeed drops malformed sections and reads on): a backfill
 * either imports the whole published document faithfully or refuses
 * it. The hash covers the file's exact bytes, so the parse takes
 * the file text, not a pre-parsed value. */
export function parseFeedBackfillFile(text: string): FeedSnapshotRow {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    throw new Error("feed file is not valid JSON");
  }
  if (!isRecord(value)) throw new Error("feed file must be a JSON object document");
  if (value.version !== 1) throw new Error("feed file must carry the literal version 1");
  const generatedAt = normalizedInstant(value.generatedAt, "feed generatedAt");
  const hash = createHash("sha256").update(text, "utf8").digest("hex");
  return { generatedAt, version: 1, hash, payload: value };
}

export interface FeedBackfillPlan {
  imports: FeedSnapshotRow[];
  alreadyPresent: number;
  conflictingKeys: string[];
}

/** generated_at-keyed merge oracle: an identical snapshot stays, an
 * absent one appends, and different content under the same
 * generated_at is an all-or-nothing conflict. A published snapshot
 * is immutable (its hash covers its bytes), so a backfill never
 * overwrites a row already in the table. */
export function planFeedBackfill(source: FeedSnapshotRow, existing: readonly FeedSnapshotRow[]): FeedBackfillPlan {
  const byKey = new Map<string, FeedSnapshotRow>();
  for (const row of existing) {
    const key = new Date(row.generatedAt).toISOString();
    if (byKey.has(key)) throw new Error(`duplicate remote feed snapshot key ${JSON.stringify(key)}`);
    byKey.set(key, row);
  }
  const current = byKey.get(source.generatedAt);
  if (!current) return { imports: [source], alreadyPresent: 0, conflictingKeys: [] };
  if (canonicalSnapshot(current) === canonicalSnapshot(source)) {
    return { imports: [], alreadyPresent: 1, conflictingKeys: [] };
  }
  return { imports: [], alreadyPresent: 0, conflictingKeys: [source.generatedAt] };
}

export async function backfillFeedToRemote(
  source: FeedSnapshotRow,
  remote: FeedRemote,
  apply: boolean,
): Promise<FeedBackfillReport> {
  const initial = planFeedBackfill(source, await remote.loadAll());
  const hasConflicts = initial.conflictingKeys.length > 0;
  const report: FeedBackfillReport = {
    mode: apply ? "apply" : "dry-run",
    sourceCount: 1,
    alreadyPresent: initial.alreadyPresent,
    imported: hasConflicts ? 0 : initial.imports.length,
    conflictingKeys: initial.conflictingKeys,
    verified: false,
  };
  if (hasConflicts || !apply) return report;

  if (initial.imports.length > 0) await remote.insertSnapshots(initial.imports);

  const verified = planFeedBackfill(source, await remote.loadAll());
  if (verified.conflictingKeys.length > 0 || verified.alreadyPresent !== 1) {
    throw new Error(
      `agg_feed_snapshots readback mismatch (present ${verified.alreadyPresent}, conflicts ${verified.conflictingKeys.length})`,
    );
  }
  report.verified = true;
  return report;
}
