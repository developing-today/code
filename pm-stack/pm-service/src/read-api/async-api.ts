/**
 * The hosted read API over the async store (CF-5c, #14969): the
 * same #9060 §6 routes and shapes, plus the CF-5d read waves, and the same honest
 * rendering as api.ts — the only difference is that every load is
 * awaited from an AsyncSqlDb (the libSQL/Turso HTTP adapter), so
 * the handler can run where the synchronous bun:sqlite surface
 * cannot: in the pm-service Worker (src/worker.ts). One route is
 * hosted-only by design: /api/search.json (CF-7, #14947), the
 * indexed-projection search read, which has no synchronous twin
 * because the laptop's search is the unbounded read it replaces.
 *
 * Read-only, exactly like api.ts: GETs only, SELECTs only, and no
 * token is read, minted, or persisted on this path (E §2.3) — the
 * adapter's credential stays inside the adapter's closure.
 */
import type { AsyncSqlDb } from "../tenant-store/libsql-http.ts";
import { deriveGenealogy } from "./genealogy.ts";
import { eventsProjectionJson } from "./events-projection.ts";
import {
  conflictsProjectionJson,
  discussProjectionJson,
  sessionsProjectionJson,
} from "./heavy-projections.ts";
import { searchItemsAsync } from "./search.ts";
import {
  loadBoardSummariesAsync,
  loadDesignMatchAsync,
  loadItemCopiesAsync,
  loadPoolAsync,
  loadPrimaryEpicAsync,
  loadQuotaProjectionAsync,
  loadReleaseSnapshotsAsync,
  loadRoadmapRowsAsync,
} from "./async-store.ts";
import type { ProjectPoolItem } from "../collector/pool.ts";
import type { PoolItemCopy } from "./store.ts";
import { freshnessFromSummaries, overviewFromPool, programFromPool, queueFromPool } from "./waves.ts";

export interface AsyncReadApiDeps {
  db: AsyncSqlDb;
  /** Clock seam for generatedAt stamps (tests pin it). */
  now?: () => string;
}

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

export async function projectsJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const [projects, items] = await Promise.all([loadBoardSummariesAsync(deps.db), loadPoolAsync(deps.db)]);
  return { generatedAt: now(), projects, items };
}

export async function itemJsonAsync(deps: AsyncReadApiDeps, ref: string): Promise<{ status: number; body: unknown }> {
  // CF-7 (#14947): the indexed genealogy traversal. A known ref no
  // longer materialises the whole pool: the item's board copies come
  // from pm_items_ref_idx, the parent chain is walked ref by ref,
  // historical parents are fetched by ref, and the derivation's two
  // label finds (primary epic, spawned-by design) run as bounded
  // first-match reads. The rows gathered are exactly the rows
  // deriveGenealogy can consult — every board copy of every ref it
  // can reach, plus the two first-match rows — re-ordered into pool
  // order, so the derivation runs over the same effective pool and
  // the served body is the whole-pool oracle's, byte for byte
  // (pinned by test/read-api-async.test.ts against the sync handler,
  // duplicate-board copies included). Negative lookups stay the
  // single indexed probe they were: zero rows, no traversal.
  const copies = await loadItemCopiesAsync(deps.db, ref);
  if (copies.length === 0) return { status: 404, body: { error: `no pool item with ref ${ref}` } };
  const item = (copies[0] as PoolItemCopy).item;

  const included = new Map<string, PoolItemCopy>();
  const copiesByRef = new Map<string, PoolItemCopy[]>();
  const addCopies = (rows: readonly PoolItemCopy[]) => {
    for (const row of rows) {
      const key = `${row.boardId}\n${row.item.ref}`;
      if (included.has(key)) continue;
      included.set(key, row);
      const list = copiesByRef.get(row.item.ref) ?? [];
      list.push(row);
      copiesByRef.set(row.item.ref, list);
    }
  };
  addCopies(copies);
  const fetchCopies = async (target: string) => {
    if (!copiesByRef.has(target)) addCopies(await loadItemCopiesAsync(deps.db, target));
    return copiesByRef.get(target) ?? [];
  };
  // The derivation's byRef merge over one ref's copies, in pool
  // order: the first copy wins, a populated Kind fills from a later
  // satellite copy that omits it (genealogy.ts).
  const merged = (rows: readonly PoolItemCopy[]): ProjectPoolItem | undefined => {
    let current: ProjectPoolItem | undefined;
    for (const row of rows) {
      current = current ? { ...current, kind: current.kind ?? row.item.kind } : row.item;
    }
    return current;
  };

  // Walk the parent chain exactly as the derivation does, fetching
  // each ancestor's copies by ref; the walk also collects the chain
  // so the design fallback below knows whether the chain already
  // carries a design, as the derivation checks the chain first.
  const chain: ProjectPoolItem[] = [];
  const seen = new Set<string>([item.ref]);
  let cursor = item.parentRef ? merged(await fetchCopies(item.parentRef)) : undefined;
  while (cursor && !seen.has(cursor.ref)) {
    chain.push(cursor);
    seen.add(cursor.ref);
    cursor = cursor.parentRef ? merged(await fetchCopies(cursor.parentRef)) : undefined;
  }
  for (const historicalRef of item.historicalParentRefs ?? []) await fetchCopies(historicalRef);

  const labelTarget = (labels: string[], prefix: string): string | null =>
    labels.find((label) => label.startsWith(prefix))?.slice(prefix.length) ?? null;
  const primarySlug = labelTarget(item.labels ?? [], "primary-parent/");
  if (primarySlug) {
    const epic = await loadPrimaryEpicAsync(deps.db, `epic/${primarySlug}`);
    if (epic) addCopies([epic]);
  }
  const chainHasDesign = chain.some((entry) => (entry.labels ?? []).includes("kind/design") || entry.kind === "Design");
  if (!chainHasDesign) {
    const designLabel = labelTarget(item.labels ?? [], "design/");
    if (designLabel) {
      const design = await loadDesignMatchAsync(deps.db, `design/${designLabel}`);
      if (design) addCopies([design]);
    }
  }

  const pool = [...included.values()]
    .sort((a, b) => a.boardId.localeCompare(b.boardId) || a.item.ref.localeCompare(b.item.ref))
    .map((row) => row.item);
  const genealogy = deriveGenealogy(item, pool);
  return {
    status: 200,
    body: {
      item,
      ancestors: genealogy.ancestors,
      release: genealogy.release,
      genealogySentence: genealogy.sentence,
    },
  };
}

/** Hosted search (CF-7, #14947): the FTS5-indexed projection read
 * over the pool — bounded and ranked, never a pool scan. `q` is
 * required; a request without it is a caller error, said as one. */
export async function searchJsonAsync(deps: AsyncReadApiDeps, params: URLSearchParams) {
  const now = deps.now ?? (() => new Date().toISOString());
  const q = params.get("q");
  if (q === null || q.trim() === "") return { status: 400, body: { error: "q: a search query is required" } };
  const num = (name: string) => {
    const raw = params.get(name);
    if (raw === null) return null;
    const n = Number(raw);
    return Number.isFinite(n) ? n : null;
  };
  const result = await searchItemsAsync(deps.db, q, { limit: num("limit"), offset: num("offset") });
  return { status: 200, body: { generatedAt: now(), ...result } };
}

export async function roadmapJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const pool = await loadPoolAsync(deps.db);
  return { generatedAt: now(), rows: await loadRoadmapRowsAsync(deps.db, pool) };
}

/** CF-5d program view over Epic ancestry already present in the pool. */
export async function programJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const [summaries, pool] = await Promise.all([loadBoardSummariesAsync(deps.db), loadPoolAsync(deps.db)]);
  return { generatedAt: now(), freshness: freshnessFromSummaries(summaries), ...programFromPool(pool) };
}

/** CF-5d (#14970) wave, async twin of api.ts's overviewJson. */
export async function overviewJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const [summaries, pool] = await Promise.all([loadBoardSummariesAsync(deps.db), loadPoolAsync(deps.db)]);
  return {
    generatedAt: now(),
    freshness: freshnessFromSummaries(summaries),
    ...overviewFromPool(pool, summaries),
    projects: summaries,
  };
}

/** CF-5d (#14970) wave, async twin of api.ts's queueJson. */
export async function queueJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const [summaries, pool] = await Promise.all([loadBoardSummariesAsync(deps.db), loadPoolAsync(deps.db)]);
  return { generatedAt: now(), freshness: freshnessFromSummaries(summaries), queue: queueFromPool(pool) };
}

export async function releasesJsonAsync(deps: AsyncReadApiDeps) {
  const now = deps.now ?? (() => new Date().toISOString());
  const pool = await loadPoolAsync(deps.db);
  return {
    generatedAt: now(),
    source: "tenant DB milestone snapshots + pool accounting (#9060 §4)",
    releases: await loadReleaseSnapshotsAsync(deps.db, pool),
  };
}

/** CF-5d quota projection reader, async twin of api.ts. */
export async function quotaJsonAsync(deps: AsyncReadApiDeps): Promise<{ status: number; body: unknown }> {
  const snapshot = await loadQuotaProjectionAsync(deps.db);
  if (!snapshot) {
    return {
      status: 503,
      body: { error: "quota projection is not loaded", freshness: { latestSnapshotAt: null } },
    };
  }
  const now = deps.now ?? (() => new Date().toISOString());
  return {
    status: 200,
    body: {
      generatedAt: now(),
      source: snapshot.source,
      freshness: { latestSnapshotAt: snapshot.generatedAt, snapshotId: snapshot.snapshotId },
      quota: snapshot.quota,
    },
  };
}

const ITEM_PATH = /^\/api\/item\/(.+)\.json$/;
const DISCUSS_PATH = /^\/api\/discuss\/(.+)\.json$/;

/** The fetch handler the Worker entry mounts. Only the read API's
 * GET routes exist (the §6 routes plus the CF-5d overview, queue,
 * program, quota, and CF-7 heavy-surface projection routes); anything
 * else is a JSON 404. */
export function createAsyncReadApiHandler(deps: AsyncReadApiDeps): (req: Request) => Promise<Response> {
  return async (req) => {
    const url = new URL(req.url);
    const path = url.pathname;
    if (req.method === "GET" && path === "/api/projects.json") return json(await projectsJsonAsync(deps));
    const itemMatch = ITEM_PATH.exec(path);
    if (req.method === "GET" && itemMatch) {
      let ref: string;
      try {
        ref = decodeURIComponent(itemMatch[1] as string);
      } catch {
        return json({ error: `malformed percent-encoding in path segment: ${itemMatch[1]}` }, 400);
      }
      const { status, body } = await itemJsonAsync(deps, ref);
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/search.json") {
      const { status, body } = await searchJsonAsync(deps, url.searchParams);
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/sessions.json") {
      const { status, body } = await sessionsProjectionJson(
        deps.db,
        url.searchParams,
        deps.now ?? (() => new Date().toISOString()),
      );
      return json(body, status);
    }
    const discussMatch = DISCUSS_PATH.exec(path);
    if (req.method === "GET" && discussMatch) {
      let ref: string;
      try {
        ref = decodeURIComponent(discussMatch[1] as string);
      } catch {
        return json({ error: `malformed percent-encoding in path segment: ${discussMatch[1]}` }, 400);
      }
      const { status, body } = await discussProjectionJson(
        deps.db,
        ref,
        url.searchParams,
        deps.now ?? (() => new Date().toISOString()),
      );
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/conflicts.json") {
      const { status, body } = await conflictsProjectionJson(
        deps.db,
        url.searchParams,
        deps.now ?? (() => new Date().toISOString()),
      );
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/roadmap.json") return json(await roadmapJsonAsync(deps));
    if (req.method === "GET" && path === "/api/releases.json") return json(await releasesJsonAsync(deps));
    if (req.method === "GET" && path === "/api/events.json") {
      const { status, body } = await eventsProjectionJson(
        deps.db,
        url.searchParams,
        deps.now ?? (() => new Date().toISOString()),
      );
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/quota.json") {
      const { status, body } = await quotaJsonAsync(deps);
      return json(body, status);
    }
    if (req.method === "GET" && path === "/api/program.json") return json(await programJsonAsync(deps));
    if (req.method === "GET" && path === "/api/overview.json") return json(await overviewJsonAsync(deps));
    if (req.method === "GET" && path === "/api/queue.json") return json(await queueJsonAsync(deps));
    return json({ error: `not found: ${path}` }, 404);
  };
}
