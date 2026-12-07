/**
 * `QueryCache` Durable Object (#6788): one instance per distinct
 * query key. Holds the query, its embedding in the pinned
 * Snowflake space, and the cached fan-out result — retained
 * indefinitely (no TTL/eviction in v1, by Drew's order).
 *
 * The whole check-and-fill runs inside the DO's fetch handler, so
 * concurrent misses for the same query serialize on the DO's
 * single thread: the fan-out executes once, later requests are
 * hits.
 *
 * State machine per entry:
 *   (absent) --embed--> embedded --search--> complete
 * The embedding is stored BEFORE the search runs: if the search
 * fails, the entry stays `embedded`, the error propagates, and
 * the next request retries the search without re-embedding.
 * Nothing is ever deleted; a `complete` entry is served verbatim
 * forever.
 */
import { embedQuery, searchService, type ServiceEnv } from "./service";
import {
  CEILING,
  CONTEXT,
  EMBED_DIMS,
  EMBED_MODEL,
  isCeiling,
  isCorpusId,
  normalizeCorpora,
  type Ceiling,
  type DisclosureContext,
} from "./space";
import { MAX_K } from "./search";
import { applyEvent, stampFor, type ControlRecord } from "./cache_contract";
import { emptyControlRecord, parseControlEvent, parseResyncRecord } from "./control_feed";

function badQueryBody(message: string): Response {
  return Response.json({ error: { code: "bad_request", message } }, { status: 400 });
}

interface EntryRow {
  [key: string]: SqlStorageValue;
  query: string;
  k: number;
  embedding_json: string | null;
  result_json: string | null;
  created_at: string;
  searched_at: string | null;
  embed_ms: number | null;
  search_ms: number | null;
  hit_count: number;
  // #20619 stamp/identity columns; nullable on rows created before
  // the ALTER in the constructor lands (and on un-stamped fills).
  stamp_policy_epoch?: number | null;
  stamp_watermark?: number | null;
  tenant?: string | null;
  authorized_epoch?: number | null;
}

interface ControlRow {
  [key: string]: SqlStorageValue;
  sequence: number;
  gap: number;
  watermark: number | null;
  policy_epoch: number | null;
  lease_until: number;
}

export interface QueryOutcome {
  outcome: "hit" | "miss";
  result: Record<string, unknown>;
  meta: {
    created_at: string;
    searched_at: string;
    hit_count: number;
    embed_ms: number | null;
    search_ms: number | null;
    dims: number;
    model: string;
  };
}

export class QueryCache {
  private state: DurableObjectState;
  private env: ServiceEnv;

  constructor(state: DurableObjectState, env: ServiceEnv) {
    this.state = state;
    this.env = env;
    state.storage.sql.exec(
      `CREATE TABLE IF NOT EXISTS entry (
         id INTEGER PRIMARY KEY CHECK (id = 1),
         query TEXT NOT NULL,
         k INTEGER NOT NULL,
         embedding_json TEXT,
         result_json TEXT,
         created_at TEXT NOT NULL,
         searched_at TEXT,
         embed_ms INTEGER,
         search_ms INTEGER,
         hit_count INTEGER NOT NULL DEFAULT 0
       )`,
    );
    // #20619: entry stamp + tenant/epoch threading columns. SQLite
    // has no ADD COLUMN IF NOT EXISTS, so a duplicate-column error
    // on an already-migrated DO is expected and ignored.
    for (const col of [
      "stamp_policy_epoch INTEGER",
      "stamp_watermark INTEGER",
      "tenant TEXT",
      "authorized_epoch INTEGER",
    ]) {
      try {
        state.storage.sql.exec(`ALTER TABLE entry ADD COLUMN ${col}`);
      } catch {
        // already present
      }
    }
    state.storage.sql.exec(
      `CREATE TABLE IF NOT EXISTS control (
         id INTEGER PRIMARY KEY CHECK (id = 1),
         sequence INTEGER NOT NULL,
         gap INTEGER NOT NULL DEFAULT 0,
         watermark INTEGER,
         policy_epoch INTEGER,
         lease_until INTEGER NOT NULL DEFAULT 0
       )`,
    );
  }

  /** The durable control record (#20619), or null before any push. */
  private controlRecord(): ControlRecord | null {
    const rows = [...this.state.storage.sql.exec<ControlRow>("SELECT * FROM control WHERE id = 1")];
    const r = rows[0];
    if (!r) return null;
    return {
      sequence: r.sequence,
      gap: r.gap !== 0,
      watermark: r.watermark,
      policyEpoch: r.policy_epoch,
      leaseUntil: r.lease_until,
    };
  }

  private storeControlRecord(record: ControlRecord): void {
    this.state.storage.sql.exec(
      `INSERT INTO control (id, sequence, gap, watermark, policy_epoch, lease_until)
       VALUES (1, ?, ?, ?, ?, ?)
       ON CONFLICT(id) DO UPDATE SET sequence = excluded.sequence, gap = excluded.gap,
         watermark = excluded.watermark, policy_epoch = excluded.policy_epoch,
         lease_until = excluded.lease_until`,
      record.sequence,
      record.gap ? 1 : 0,
      record.watermark,
      record.policyEpoch,
      record.leaseUntil,
    );
  }

  private row(): EntryRow | undefined {
    const rows = [...this.state.storage.sql.exec<EntryRow>("SELECT * FROM entry WHERE id = 1")];
    return rows[0];
  }

  async fetch(req: Request): Promise<Response> {
    const url = new URL(req.url);
    try {
      if (url.pathname === "/control") {
        // #20619 control-record producer route (internal; the Worker
        // is the only caller). GET reads the record; POST applies one
        // validated event via cache_contract.applyEvent, or a resync
        // that is the only way a gapped record clears. Malformed
        // pushes are refused before anything is stored.
        if (req.method === "GET") {
          return Response.json({ record: this.controlRecord() });
        }
        if (req.method !== "POST") {
          return Response.json({ error: { code: "method_not_allowed", message: "use GET or POST for /control" } }, { status: 405 });
        }
        let body: unknown;
        try {
          body = await req.json();
        } catch {
          return badQueryBody("body must be JSON");
        }
        if (typeof body !== "object" || body === null || Array.isArray(body)) {
          return badQueryBody("body must be a JSON object");
        }
        const { event, resync } = body as { event?: unknown; resync?: unknown };
        if (resync !== undefined) {
          const record = parseResyncRecord(resync);
          if (record === null) return badQueryBody("resync must carry non-negative integer sequence, watermark, policyEpoch and leaseUntil");
          this.storeControlRecord(record);
          return Response.json({ record });
        }
        const parsed = parseControlEvent(event);
        if (parsed === null) return badQueryBody("event must be a watermark/policy/lease event with a positive integer sequence and a non-negative integer value");
        const next = applyEvent(this.controlRecord() ?? emptyControlRecord(), parsed);
        this.storeControlRecord(next);
        return Response.json({ record: next });
      }
      if (req.method === "POST" && url.pathname === "/query") {
        // #7983 item 5: the Worker is the only caller, but this body is
        // what the entry row is created from, so it is checked before
        // anything is stored: a malformed one is refused, not persisted.
        let body: unknown;
        try {
          body = await req.json();
        } catch {
          return badQueryBody("body must be JSON");
        }
        if (typeof body !== "object" || body === null || Array.isArray(body)) {
          return badQueryBody("body must be a JSON object");
        }
        const { query, k, ceiling, context, corpora, no_cache, realtime, tenant, authorized_epoch } = body as {
          query?: unknown;
          k?: unknown;
          ceiling?: unknown;
          context?: unknown;
          corpora?: unknown;
          no_cache?: unknown;
          realtime?: unknown;
          tenant?: unknown;
          authorized_epoch?: unknown;
        };
        // Tenant identity + authorized policy epoch (#20619):
        // present must be well-formed, refused before storage.
        // Absent either one is NOT a permissive default: the fill
        // below stores no stamp, so the entry is
        // unauthorized-for-cache under the #10154 contract (a null
        // stamp can never serve once #10166 gates on it).
        if (tenant !== undefined && (typeof tenant !== "string" || tenant.length === 0 || tenant.length > 128)) {
          return badQueryBody("tenant must be a non-empty string of at most 128 chars");
        }
        if (
          authorized_epoch !== undefined &&
          (typeof authorized_epoch !== "number" || !Number.isSafeInteger(authorized_epoch) || authorized_epoch < 0)
        ) {
          return badQueryBody("authorized_epoch must be a non-negative integer");
        }
        // Cache flags (#9092 A3, issue #18629): absent = false;
        // present must be a boolean, refused before anything is
        // stored, in the same fail-closed style as ceiling /
        // context above. Neither flag is part of the DO key.
        if (no_cache !== undefined && typeof no_cache !== "boolean") {
          return badQueryBody("no_cache must be a boolean");
        }
        if (realtime !== undefined && typeof realtime !== "boolean") {
          return badQueryBody("realtime must be a boolean");
        }
        if (typeof query !== "string" || query.length === 0) {
          return badQueryBody("query must be a non-empty string");
        }
        if (typeof k !== "number" || !Number.isInteger(k) || k < 1 || k > MAX_K) {
          return badQueryBody(`k must be an integer from 1 to ${MAX_K}`);
        }
        // The ceiling and context ride with the request (#8625
        // slice: ceilings) so the fan-out below enforces exactly
        // what the cache key names. Absent means the surface pins
        // (backward compatibility with older callers in the same
        // deployment); present-but-unknown fails closed before any
        // scheduling or storage, never resolved to a default.
        let resolvedCeiling: Ceiling = CEILING;
        if (ceiling !== undefined) {
          if (!isCeiling(ceiling)) return badQueryBody("ceiling must be a known sensitivity tier");
          resolvedCeiling = ceiling;
        }
        let resolvedContext: DisclosureContext = CONTEXT;
        if (context !== undefined) {
          if (
            context !== "fleet-internal" &&
            context !== "hosted-per-user" &&
            context !== "public-surface" &&
            context !== "local-owner"
          ) {
            return badQueryBody("context must be a known disclosure context");
          }
          resolvedContext = context;
        }
        // The corpus scope (#16880) rides the same way: absent =
        // unscoped; present must be a non-empty array of
        // well-formed corpus ids, canonicalized here so the
        // fan-out below enforces exactly what the cache key names.
        let resolvedCorpora: readonly string[] | undefined;
        if (corpora !== undefined) {
          if (!Array.isArray(corpora) || corpora.length === 0 || corpora.length > 64) {
            return badQueryBody("corpora must be a non-empty array of at most 64 corpus ids");
          }
          if (!corpora.every((c) => isCorpusId(c))) {
            return badQueryBody("corpora entries must be corpus ids ([A-Za-z0-9._-], 1-128 chars)");
          }
          resolvedCorpora = normalizeCorpora(corpora as string[]);
        }
        return Response.json(
          await this.query(query, k, resolvedCeiling, resolvedContext, resolvedCorpora, {
            noCache: no_cache === true,
            realtime: realtime === true,
            tenant: typeof tenant === "string" ? tenant : undefined,
            authorizedEpoch: typeof authorized_epoch === "number" ? authorized_epoch : undefined,
          }),
        );
      }
      if (req.method === "GET" && url.pathname === "/inspect") {
        return Response.json(this.inspect());
      }
      if (req.method === "POST" && url.pathname === "/purge") {
        const existed = this.row() !== undefined;
        this.state.storage.sql.exec("DELETE FROM entry WHERE id = 1");
        return Response.json({ purged: existed });
      }
      return Response.json({ error: { code: "not_found", message: "no route" } }, { status: 404 });
    } catch (e) {
      const status = (e as { status?: number }).status ?? 500;
      return Response.json({ error: { code: "query_failed", message: String((e as Error).message ?? e) } }, { status });
    }
  }

  private async query(
    query: string,
    k: number,
    ceiling: Ceiling,
    context: DisclosureContext,
    corpora?: readonly string[],
    flags?: { noCache?: boolean; realtime?: boolean; tenant?: string; authorizedEpoch?: number },
  ): Promise<QueryOutcome> {
    let row = this.row();
    // Cache flags (design #9092 s5.3): `no_cache` never reads the
    // stored result — the fan-out runs and its result refreshes
    // the entry below. `realtime` serves only a fresh entry; an
    // entry here records no corpus watermark yet (the publisher
    // is A4, the staleness rule A5), so its freshness cannot be
    // proven and the flag fails closed exactly as s5.2 rule 4
    // prescribes for an unknown watermark: the request runs and
    // refreshes the entry. The stored embedding is reused in
    // both cases — it is an input to the fan-out, not a cached
    // answer.
    const bypassRead = flags?.noCache === true || flags?.realtime === true;
    if (row?.result_json && !bypassRead) {
      const stored = row.result_json;
      this.state.storage.sql.exec("UPDATE entry SET hit_count = hit_count + 1 WHERE id = 1");
      row = this.row()!;
      return {
        outcome: "hit",
        result: JSON.parse(stored),
        meta: this.meta(row),
      };
    }

    if (!row) {
      const now = new Date().toISOString();
      this.state.storage.sql.exec("INSERT INTO entry (id, query, k, created_at) VALUES (1, ?, ?, ?)", query, k, now);
      row = this.row()!;
    }

    // Embed first, and persist it before any searching: the DO
    // is born holding the query's embedding (Drew's spec), even
    // if the fan-out below then fails.
    if (!row.embedding_json) {
      const { embed, ms } = await embedQuery(this.env, query);
      this.state.storage.sql.exec(
        "UPDATE entry SET embedding_json = ?, embed_ms = ? WHERE id = 1",
        JSON.stringify(embed.vector),
        ms,
      );
      row = this.row()!;
    }

    const { result, ms } = await searchService(this.env, query, k, ceiling, context, corpora);
    const searchedAt = new Date().toISOString();
    // #20619 stamp: store the contract stamp for this fill only
    // when the request carried BOTH a tenant and an authorized
    // epoch AND the control record's epoch matches that
    // authorization. Anything else stores a null stamp —
    // unauthorized-for-cache, never a permissive default. This
    // slice only records the stamp; serve-gating on it is #10166.
    const record = this.controlRecord();
    const stamp =
      flags?.tenant !== undefined && flags?.authorizedEpoch !== undefined && record !== null && record.policyEpoch === flags.authorizedEpoch
        ? stampFor(record)
        : null;
    this.state.storage.sql.exec(
      "UPDATE entry SET result_json = ?, searched_at = ?, search_ms = ?, stamp_policy_epoch = ?, stamp_watermark = ?, tenant = ?, authorized_epoch = ? WHERE id = 1",
      JSON.stringify(result),
      searchedAt,
      ms,
      stamp?.policyEpoch ?? null,
      stamp?.watermark ?? null,
      flags?.tenant ?? null,
      flags?.authorizedEpoch ?? null,
    );
    row = this.row()!;
    return { outcome: "miss", result, meta: this.meta(row) };
  }

  private meta(row: EntryRow): QueryOutcome["meta"] {
    return {
      created_at: row.created_at,
      searched_at: row.searched_at ?? row.created_at,
      hit_count: row.hit_count,
      embed_ms: row.embed_ms,
      search_ms: row.search_ms,
      dims: EMBED_DIMS,
      model: EMBED_MODEL,
    };
  }

  /** Readback surface for proofs/audits: metadata only, no result body. */
  private inspect(): Record<string, unknown> {
    const row = this.row();
    if (!row) return { exists: false };
    let embeddingOk = false;
    let embeddingDims = 0;
    if (row.embedding_json) {
      try {
        const v = JSON.parse(row.embedding_json) as number[];
        embeddingDims = v.length;
        embeddingOk = v.length === EMBED_DIMS && v.every((x) => Number.isFinite(x));
      } catch {
        embeddingOk = false;
      }
    }
    return {
      exists: true,
      query: row.query,
      k: row.k,
      has_embedding: row.embedding_json !== null,
      embedding_dims: embeddingDims,
      embedding_valid: embeddingOk,
      has_result: row.result_json !== null,
      result_bytes: row.result_json ? new TextEncoder().encode(row.result_json).length : 0,
      created_at: row.created_at,
      searched_at: row.searched_at,
      embed_ms: row.embed_ms,
      search_ms: row.search_ms,
      hit_count: row.hit_count,
      stamp_policy_epoch: row.stamp_policy_epoch ?? null,
      stamp_watermark: row.stamp_watermark ?? null,
      tenant: row.tenant ?? null,
      authorized_epoch: row.authorized_epoch ?? null,
      control_record: this.controlRecord(),
    };
  }
}
