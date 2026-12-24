// Read-only, operator-side audit of one content_reference partition.
// A caller supplies a resolved binding, never a tenant selector or URL.
import type { D1Binding } from "./d1-bridge-store.ts";
import type { ObjectPlaneAdapter } from "./object-plane.ts";
import { parseContentId, type Partition } from "./references.ts";
import { type Checked, unavailable, verificationRefusal } from "./storage-contract.ts";

// Structural subset of @libsql/client, including the web client.
interface LibsqlReader {
  execute(stmt: { sql: string; args: (string | number)[] }): Promise<{ rows: readonly unknown[] }>;
}

export type AttachmentSource = { partition: Partition } & (
  | { backend: "d1"; db: Pick<D1Binding, "prepare"> }
  | { backend: "turso"; db: LibsqlReader }
);

type State = "primary" | "replica" | "missing" | "unknown";
export type AttachmentState = State;

export const DEFAULT_ATTACHMENT_PAGE_LIMIT = 12;
export const MAX_ATTACHMENT_PAGE_LIMIT = 20;
/** Default HEAD probe fanout aligned with Workers simultaneous-subrequest limits. */
export const DEFAULT_HEAD_CONCURRENCY = 6;

export interface AttachmentPage {
  items: { contentId: string; state: State }[];
  counts: Record<State, number>;
  next: string | null;
}

export interface AttachmentPageMetrics {
  listMs: number;
  headMs: number;
  totalMs: number;
  headCount: number;
  maxConcurrency: number;
  counts: Record<State, number>;
}

const CONTENT_ID_RE = /^[0-9a-f]{64}$/;

// Use the live-reference partial index, no OFFSET and no total COUNT.
// One attachment may have multiple writers or reference classes.
const SQL = `SELECT DISTINCT content_id FROM content_reference
  WHERE content_id > ? AND jurisdiction = ? AND sensitivity_tier = ? AND tombstoned_at IS NULL
  ORDER BY content_id LIMIT ?`;

async function availability(plane: Pick<ObjectPlaneAdapter, "head">, id: string): Promise<State> {
  try {
    const head = await plane.head(id);
    if (head === null) return "missing";
    if (head.contentId !== id || !Number.isSafeInteger(head.servedFromReplica) || head.servedFromReplica < 0) {
      return "unknown";
    }
    return head.servedFromReplica === 0 ? "primary" : "replica";
  } catch {
    // Never turn a provider outage into evidence of data loss.
    return "unknown";
  }
}

// The availability probe and verified export must enumerate exactly
// the same live references, including the lookahead and cursor rules.
export async function liveReferencePage(
  source: AttachmentSource,
  plane: Pick<ObjectPlaneAdapter, "partition">,
  opts: { after?: string; limit?: number },
): Promise<Checked<{ ids: string[]; next: string | null }>> {
  const { jurisdiction, tier } = source.partition;
  if (jurisdiction !== plane.partition.jurisdiction || tier !== plane.partition.tier || tier === "staging") {
    return { ok: false, refusal: unavailable("placement_unknown", "expected a matching published partition") };
  }
  const limit = opts.limit ?? DEFAULT_ATTACHMENT_PAGE_LIMIT;
  if (!Number.isInteger(limit) || limit < 1 || limit > MAX_ATTACHMENT_PAGE_LIMIT) {
    return {
      ok: false,
      refusal: verificationRefusal("malformed", `limit must be an integer from 1 to ${MAX_ATTACHMENT_PAGE_LIMIT}`),
    };
  }
  const after = opts.after ?? "";
  if (opts.after !== undefined && (typeof opts.after !== "string" || !CONTENT_ID_RE.test(opts.after))) {
    return { ok: false, refusal: verificationRefusal("malformed", "invalid attachment cursor") };
  }
  const args = [after, jurisdiction, tier, limit + 1];
  let rows: readonly unknown[];
  try {
    if (source.backend === "d1") {
      const result = await source.db
        .prepare(SQL)
        .bind(...args)
        .all();
      if ("success" in result && result.success !== true) throw new Error("query failed");
      rows = result.results;
    } else if (source.backend === "turso") {
      rows = (await source.db.execute({ sql: SQL, args })).rows;
    } else {
      return { ok: false, refusal: unavailable("placement_unknown", "unknown attachment source") };
    }
  } catch {
    return { ok: false, refusal: unavailable("store_unreachable", "could not read attachment references") };
  }

  const ids: string[] = [];
  try {
    if (!Array.isArray(rows) || rows.length > limit + 1) throw new Error();
    for (const row of rows) {
      const id = row?.content_id;
      if (typeof id !== "string" || id <= (ids.at(-1) ?? after)) throw new Error();
      ids.push(parseContentId(id));
    }
  } catch {
    return { ok: false, refusal: verificationRefusal("malformed", "invalid attachment reference page") };
  }

  return { ok: true, value: { ids: ids.slice(0, limit), next: ids.length > limit ? ids[limit - 1] : null } };
}

async function probeWithBoundedConcurrency(
  plane: Pick<ObjectPlaneAdapter, "head">,
  ids: readonly string[],
  concurrency: number,
): Promise<State[]> {
  const states = new Array<State>(ids.length);
  if (ids.length === 0) return states;
  const workerCount = Math.min(concurrency, ids.length);
  let nextIndex = 0;
  async function worker(): Promise<void> {
    while (true) {
      const idx = nextIndex++;
      if (idx >= ids.length) return;
      states[idx] = await availability(plane, ids[idx]!);
    }
  }
  await Promise.all(Array.from({ length: workerCount }, () => worker()));
  return states;
}

export async function attachmentPageWithMetrics(
  source: AttachmentSource,
  plane: Pick<ObjectPlaneAdapter, "partition" | "head">,
  opts: { after?: string; limit?: number; concurrency?: number; now?: () => number } = {},
): Promise<Checked<{ page: AttachmentPage; metrics: AttachmentPageMetrics }>> {
  const concurrency = opts.concurrency ?? DEFAULT_HEAD_CONCURRENCY;
  if (!Number.isInteger(concurrency) || concurrency < 1 || concurrency > MAX_ATTACHMENT_PAGE_LIMIT) {
    return {
      ok: false,
      refusal: verificationRefusal(
        "malformed",
        `concurrency must be an integer from 1 to ${MAX_ATTACHMENT_PAGE_LIMIT}`,
      ),
    };
  }
  const clock = opts.now ?? Date.now;
  const startedAt = clock();
  const page = await liveReferencePage(source, plane, opts);
  const afterList = clock();
  if (!page.ok) return page;
  const states = await probeWithBoundedConcurrency(plane, page.value.ids, concurrency);
  const finishedAt = clock();
  const items: AttachmentPage["items"] = [];
  const counts = { primary: 0, replica: 0, missing: 0, unknown: 0 };
  for (let i = 0; i < page.value.ids.length; i++) {
    const state = states[i]!;
    counts[state]++;
    items.push({ contentId: page.value.ids[i]!, state });
  }
  const listMs = Math.max(0, afterList - startedAt);
  const headMs = Math.max(0, finishedAt - afterList);
  const totalMs = Math.max(0, finishedAt - startedAt);
  return {
    ok: true,
    value: {
      page: { items, counts, next: page.value.next },
      metrics: {
        listMs,
        headMs,
        totalMs,
        headCount: page.value.ids.length,
        maxConcurrency: Math.min(concurrency, page.value.ids.length),
        counts: { ...counts },
      },
    },
  };
}

export async function attachmentPage(
  source: AttachmentSource,
  plane: Pick<ObjectPlaneAdapter, "partition" | "head">,
  opts: { after?: string; limit?: number; concurrency?: number } = {},
): Promise<Checked<AttachmentPage>> {
  const result = await attachmentPageWithMetrics(source, plane, opts);
  if (!result.ok) return result;
  return { ok: true, value: result.value.page };
}
