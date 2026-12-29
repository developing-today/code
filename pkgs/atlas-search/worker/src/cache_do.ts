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
 *
 * Control-record producer (#20619): the DO also durably holds the
 * bounded cache's control record (watermark, policy epoch, event
 * sequence, lease) in its own table. Internal callers push events
 * to POST /control, applied via `cache_contract.applyEvent` (a
 * skipped sequence sets the record's gap and fails it closed until
 * a resync), and each filled entry stores the stamp the record
 * justified at fill time.
 *
 * Bounded tenant-safe serving (#10166, contract #10154 in
 * cache_contract.ts): a request that carries a resolved cache
 * authorization (tenant + authorized policy epoch, keyed under
 * TENANT_KEY_SCHEMA in key.ts) never takes the indefinite path
 * above. Its stored result serves only when `decideCache` says so
 * against the control record and the entry's stamp: no record, an
 * event gap, an expired lease, an unknown or mismatched epoch, or
 * a stamp from an older epoch fails closed, and a fresh hit makes
 * no search-service (Turso) read. A source read is stored back only
 * when the decision admits it, the record justifies a stamp, and
 * the result fits MAX_CACHED_RESULT_BYTES. A stale stamp, or an
 * admissible answer too large to keep, evicts the stored result,
 * and the DO alarm deletes the whole instance once it has been idle
 * for CACHE_IDLE_EVICT_MS, so an authorized entry is bounded in
 * size, in freshness and in lifetime. Requests without an
 * authorization keep the legacy behavior until their callers
 * thread one.
 */
import { embedQuery, searchService, type ServiceEnv } from "./service";
import {
  CEILING,
  CONTEXT,
  EMBED_DIMS,
  EMBED_MODEL,
  isCeiling,
  isCorpusId,
  isLaunchpadUser,
  normalizeCorpora,
  type Ceiling,
  type DisclosureContext,
} from "./space";
import { MAX_K } from "./search";
import {
  decideCache,
  DEFAULT_CACHE_CONTRACT_CONFIG,
  stampFor,
  type BypassReason,
  type CachedStamp,
  type ControlRecord,
} from "./cache_contract";
import { applyControlEvent, initialControlRecord, parseControlEvent, type CacheAuthorization } from "./control_record";

/**
 * Largest serialized result an authorized entry keeps (#10166). A
 * larger answer is returned to its caller and not stored.
 */
export const MAX_CACHED_RESULT_BYTES = 256 * 1024;

/**
 * Idle time after which an authorized entry's DO deletes its stored
 * state (#10166). Every serve and every store pushes the alarm out.
 */
export const CACHE_IDLE_EVICT_MS = 7 * 24 * 60 * 60_000;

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
  stamp_policy_epoch: number | null;
  stamp_watermark: number | null;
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
  /**
   * The vector this fill used, present only when the fill called
   * the embed door or read a stored one for a not-yet-complete
   * entry (#34352): the Worker feeds it to the hot list's
   * admission path. `executeSearch` strips it from the response
   * envelope — it is internal bookkeeping, never an answer.
   */
  fill_embedding?: number[];
  meta: {
    created_at: string;
    searched_at: string;
    hit_count: number;
    embed_ms: number | null;
    search_ms: number | null;
    dims: number;
    model: string;
    /**
     * Where this fill's embedding came from (#34352):
     * "hot-list" (the Worker's hot list supplied it; no embed
     * call and no shard lookup happened), "stored" (the entry
     * already held it — an earlier fill embedded it, or the
     * shard tier answered the service's own cache), or "service"
     * (this fill called the embed door). Absent on a result hit:
     * no fill ran. The Worker feeds it to the hot list's
     * admission counter; it is evidence, not an answer.
     */
    embed_source?: "hot-list" | "stored" | "service";
    /** The bounded-cache decision (#10166); absent on the legacy path. */
    cache_policy?: {
      decision: "serve" | BypassReason;
      /** Whether this request's source read was kept in the entry. */
      stored: boolean;
      /** Whether this request evicted a stored result. */
      evicted: boolean;
    };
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
         hit_count INTEGER NOT NULL DEFAULT 0,
         stamp_policy_epoch INTEGER,
         stamp_watermark INTEGER
       )`,
    );
    // Existing DOs predate the stamp columns (#20619); add them
    // where missing. A duplicate-column error just means they are
    // already there.
    for (const column of ["stamp_policy_epoch", "stamp_watermark"]) {
      try {
        state.storage.sql.exec(`ALTER TABLE entry ADD COLUMN ${column} INTEGER`);
      } catch {
        // Column already present.
      }
    }
    state.storage.sql.exec(
      `CREATE TABLE IF NOT EXISTS control_record (
         id INTEGER PRIMARY KEY CHECK (id = 1),
         sequence INTEGER NOT NULL,
         gap INTEGER NOT NULL DEFAULT 0,
         watermark INTEGER,
         policy_epoch INTEGER,
         lease_until INTEGER NOT NULL DEFAULT 0
       )`,
    );
  }

  private controlRecord(): ControlRecord | null {
    const rows = [...this.state.storage.sql.exec<ControlRow>("SELECT * FROM control_record WHERE id = 1")];
    const row = rows[0];
    if (!row) return null;
    return {
      sequence: row.sequence,
      gap: row.gap !== 0,
      watermark: row.watermark,
      policyEpoch: row.policy_epoch,
      leaseUntil: row.lease_until,
    };
  }

  private storeControlRecord(record: ControlRecord): void {
    this.state.storage.sql.exec(
      `INSERT INTO control_record (id, sequence, gap, watermark, policy_epoch, lease_until)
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
        const {
          query,
          k,
          ceiling,
          context,
          corpora,
          no_cache,
          realtime,
          tenant,
          authorized_epoch,
          launchpad_user,
          embedding,
        } = body as {
          query?: unknown;
          k?: unknown;
          ceiling?: unknown;
          context?: unknown;
          corpora?: unknown;
          no_cache?: unknown;
          realtime?: unknown;
          tenant?: unknown;
          authorized_epoch?: unknown;
          launchpad_user?: unknown;
          embedding?: unknown;
        };
        // A hot-list embedding (#34352) rides optionally: present
        // must be a full-width finite vector in the pinned space —
        // validated exactly like a service embed response, refused
        // before anything is stored, never defaulted. Absent keeps
        // the embed path below byte-identical.
        let hotEmbedding: number[] | undefined;
        if (embedding !== undefined) {
          if (
            !Array.isArray(embedding) ||
            embedding.length !== EMBED_DIMS ||
            !embedding.every((x) => typeof x === "number" && Number.isFinite(x))
          ) {
            return badQueryBody(`embedding must be a ${EMBED_DIMS}-element array of finite numbers`);
          }
          hotEmbedding = embedding as number[];
        }
        // Tenant/epoch threading (#20619): the pair is optional for
        // pre-threading callers, but when either half is present
        // both must be well-formed — a stated tenant without a
        // valid authorized epoch (or vice versa) is refused before
        // anything is stored, never resolved to a permissive
        // default. The DO records the pair nowhere on the entry:
        // it rides the request only, as the ceiling/context do.
        if (tenant !== undefined || authorized_epoch !== undefined) {
          if (typeof tenant !== "string" || tenant.length === 0) {
            return badQueryBody("tenant must be a non-empty string when threading is present");
          }
          if (typeof authorized_epoch !== "number" || !Number.isSafeInteger(authorized_epoch) || authorized_epoch < 0) {
            return badQueryBody("authorized_epoch must be a non-negative integer when threading is present");
          }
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
        // The Launchpad scope (#30921) rides the same way:
        // absent = unscoped; present must be a well-formed
        // identity, refused before anything is stored, never
        // resolved to a default. The DO is addressed by a key
        // that already binds the user (key.ts schema 9), so the
        // entry this body creates can only ever answer the same
        // user's same query.
        let resolvedLaunchpadUser: string | undefined;
        if (launchpad_user !== undefined) {
          if (!isLaunchpadUser(launchpad_user)) {
            return badQueryBody("launchpad_user must be a valid identity (1-128 chars of [A-Za-z0-9._:-])");
          }
          resolvedLaunchpadUser = launchpad_user;
        }
        const flags = { noCache: no_cache === true, realtime: realtime === true };
        if (typeof tenant === "string" && typeof authorized_epoch === "number") {
          return Response.json(
            await this.boundedQuery(
              query,
              k,
              resolvedCeiling,
              resolvedContext,
              resolvedCorpora,
              flags,
              {
                tenant,
                authorizedEpoch: authorized_epoch,
              },
              resolvedLaunchpadUser,
              hotEmbedding,
            ),
          );
        }
        return Response.json(
          await this.query(
            query,
            k,
            resolvedCeiling,
            resolvedContext,
            resolvedCorpora,
            flags,
            resolvedLaunchpadUser,
            hotEmbedding,
          ),
        );
      }
      if (url.pathname === "/control") {
        if (req.method === "GET") {
          return Response.json({ record: this.controlRecord() });
        }
        if (req.method === "POST") {
          let body: unknown;
          try {
            body = await req.json();
          } catch {
            return badQueryBody("body must be JSON");
          }
          const rawEvent =
            typeof body === "object" && body !== null && !Array.isArray(body) && "event" in body
              ? (body as { event: unknown }).event
              : body;
          const event = parseControlEvent(rawEvent);
          if (event === null) {
            return badQueryBody(
              "event must be a watermark, policy, or lease control event with a positive integer sequence",
            );
          }
          const next = applyControlEvent(this.controlRecord() ?? initialControlRecord(), event);
          this.storeControlRecord(next);
          return Response.json({ record: next });
        }
        return Response.json(
          { error: { code: "method_not_allowed", message: "use GET or POST for /control" } },
          { status: 405 },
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
    flags?: { noCache?: boolean; realtime?: boolean },
    launchpadUser?: string,
    hotEmbedding?: number[],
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
        // Hits also report the stored embedding (#34352): every
        // served repeat is a hot-list sighting in the Worker.
        meta: { ...this.meta(row), embed_source: "stored" as const },
        fill_embedding: row.embedding_json ? (JSON.parse(row.embedding_json) as number[]) : undefined,
      };
    }

    if (!row) {
      const now = new Date().toISOString();
      this.state.storage.sql.exec("INSERT INTO entry (id, query, k, created_at) VALUES (1, ?, ?, ?)", query, k, now);
      row = this.row()!;
    }

    // Embed first, and persist it before any searching: the DO
    // is born holding the query's embedding (Drew's spec), even
    // if the fan-out below then fails. A hot-list embedding
    // (#34352) is stored in the same step and the embed door is
    // never called — that is the entire point of the hot list.
    let embedSource: "hot-list" | "stored" | "service" = "stored";
    if (!row.embedding_json) {
      if (hotEmbedding !== undefined) {
        this.state.storage.sql.exec(
          "UPDATE entry SET embedding_json = ?, embed_ms = ? WHERE id = 1",
          JSON.stringify(hotEmbedding),
          0,
        );
        embedSource = "hot-list";
      } else {
        const { embed, ms } = await embedQuery(this.env, query);
        this.state.storage.sql.exec(
          "UPDATE entry SET embedding_json = ?, embed_ms = ? WHERE id = 1",
          JSON.stringify(embed.vector),
          ms,
        );
        embedSource = "service";
      }
      row = this.row()!;
    }

    const { result, ms } = await searchService(this.env, query, k, ceiling, context, corpora, launchpadUser);
    const searchedAt = new Date().toISOString();
    // Stamp the fill with what the control record justifies now
    // (#20619): no record, a gap, or an unknown epoch/watermark
    // stamps null, so a later serve-gate (#10166) fails this entry
    // closed instead of guessing.
    const stamp = stampFor(this.controlRecord() ?? initialControlRecord());
    this.state.storage.sql.exec(
      "UPDATE entry SET result_json = ?, searched_at = ?, search_ms = ?, stamp_policy_epoch = ?, stamp_watermark = ? WHERE id = 1",
      JSON.stringify(result),
      searchedAt,
      ms,
      stamp?.policyEpoch ?? null,
      stamp?.watermark ?? null,
    );
    row = this.row()!;
    return {
      outcome: "miss",
      result,
      meta: { ...this.meta(row), embed_source: embedSource },
      fill_embedding: row.embedding_json ? (JSON.parse(row.embedding_json) as number[]) : undefined,
    };
  }

  /**
   * The bounded, tenant-safe read-through (#10166). Serving follows
   * `decideCache` exactly; see the file header for what is stored
   * and what is evicted.
   */
  private async boundedQuery(
    query: string,
    k: number,
    ceiling: Ceiling,
    context: DisclosureContext,
    corpora: readonly string[] | undefined,
    flags: { noCache: boolean; realtime: boolean },
    authorization: CacheAuthorization,
    launchpadUser?: string,
    hotEmbedding?: number[],
  ): Promise<QueryOutcome> {
    const now = Date.now();
    let row = this.row();
    const record = this.controlRecord();
    const decision = decideCache(
      {
        flags: { realtime: flags.realtime, cacheDisabled: flags.noCache },
        authorizedEpoch: authorization.authorizedEpoch,
      },
      record,
      entryStamp(row),
      now,
      DEFAULT_CACHE_CONTRACT_CONFIG,
    );

    if (decision.action === "serve" && row?.result_json) {
      const stored = row.result_json;
      this.state.storage.sql.exec("UPDATE entry SET hit_count = hit_count + 1 WHERE id = 1");
      await this.keepAlive(now);
      row = this.row()!;
      return {
        outcome: "hit",
        result: JSON.parse(stored),
        meta: {
          ...this.meta(row),
          cache_policy: { decision: "serve", stored: false, evicted: false },
          embed_source: "stored" as const,
        },
        fill_embedding: row.embedding_json ? (JSON.parse(row.embedding_json) as number[]) : undefined,
      };
    }
    const reason: BypassReason = decision.action === "bypass" ? decision.reason : "miss";
    const admit = decision.action === "bypass" && decision.admit;

    // A stamp from an older epoch or too far behind the watermark is
    // removed before the source read, so a failed read cannot leave
    // it behind.
    let evicted = false;
    if (row?.result_json && (reason === "policy_epoch_stale" || reason === "watermark_lag")) {
      this.clearResult();
      evicted = true;
    }

    if (!row) {
      this.state.storage.sql.exec(
        "INSERT INTO entry (id, query, k, created_at) VALUES (1, ?, ?, ?)",
        query,
        k,
        new Date(now).toISOString(),
      );
    }
    row = this.row()!;
    let embedSource: "hot-list" | "stored" | "service" = "stored";
    if (!row.embedding_json) {
      if (hotEmbedding !== undefined) {
        this.state.storage.sql.exec(
          "UPDATE entry SET embedding_json = ?, embed_ms = ? WHERE id = 1",
          JSON.stringify(hotEmbedding),
          0,
        );
        embedSource = "hot-list";
      } else {
        const { embed, ms } = await embedQuery(this.env, query);
        this.state.storage.sql.exec(
          "UPDATE entry SET embedding_json = ?, embed_ms = ? WHERE id = 1",
          JSON.stringify(embed.vector),
          ms,
        );
        embedSource = "service";
      }
    }

    const { result, ms } = await searchService(this.env, query, k, ceiling, context, corpora, launchpadUser);
    const searchedAt = new Date().toISOString();
    const serialized = JSON.stringify(result);
    const stamp = admit && record !== null ? stampFor(record) : null;
    const fits = new TextEncoder().encode(serialized).length <= MAX_CACHED_RESULT_BYTES;
    let stored = false;
    if (stamp !== null && fits) {
      this.state.storage.sql.exec(
        "UPDATE entry SET result_json = ?, searched_at = ?, search_ms = ?, stamp_policy_epoch = ?, stamp_watermark = ? WHERE id = 1",
        serialized,
        searchedAt,
        ms,
        stamp.policyEpoch,
        stamp.watermark,
      );
      stored = true;
      await this.keepAlive(now);
    } else if (admit && this.row()?.result_json) {
      // Admissible but not keepable (too large, or the record could
      // not justify a stamp): whatever was stored is no longer the
      // current answer for this key.
      this.clearResult();
      evicted = true;
    }
    row = this.row()!;
    return {
      outcome: "miss",
      result,
      meta: {
        ...this.meta(row),
        searched_at: searchedAt,
        search_ms: ms,
        embed_source: embedSource,
        cache_policy: { decision: reason, stored, evicted },
      },
      fill_embedding: row.embedding_json ? (JSON.parse(row.embedding_json) as number[]) : undefined,
    };
  }

  private clearResult(): void {
    this.state.storage.sql.exec(
      "UPDATE entry SET result_json = NULL, stamp_policy_epoch = NULL, stamp_watermark = NULL WHERE id = 1",
    );
  }

  /** Push the idle-eviction alarm out (#10166). */
  private async keepAlive(now: number): Promise<void> {
    await this.state.storage.setAlarm(now + CACHE_IDLE_EVICT_MS);
  }

  /**
   * Idle eviction (#10166): only the bounded path sets an alarm, so
   * this deletes an authorized entry's stored result and control
   * record once nothing has served or filled it for
   * CACHE_IDLE_EVICT_MS. A later request starts from an empty DO.
   */
  async alarm(): Promise<void> {
    this.state.storage.sql.exec("DELETE FROM entry WHERE id = 1");
    this.state.storage.sql.exec("DELETE FROM control_record WHERE id = 1");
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
    if (!row) return { exists: false, control_record: this.controlRecord() };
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
      stamp_policy_epoch: row.stamp_policy_epoch,
      stamp_watermark: row.stamp_watermark,
      control_record: this.controlRecord(),
    };
  }
}

/** The stamp a stored result carries, or null when there is none. */
function entryStamp(row: EntryRow | undefined): CachedStamp | null {
  if (!row?.result_json || row.stamp_policy_epoch === null || row.stamp_watermark === null) return null;
  return { policyEpoch: row.stamp_policy_epoch, watermark: row.stamp_watermark };
}
