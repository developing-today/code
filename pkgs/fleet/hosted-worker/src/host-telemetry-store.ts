// High-frequency host telemetry store — ZERO D1 or R2 writes!
//
// Pluggable HTTP-only backends (selected automatically by Worker env vars):
//   1. Supabase PostgREST (`TELEMETRY_SUPABASE_URL` + `TELEMETRY_SUPABASE_SERVICE_KEY`)
//   2. Turso / libSQL Hrana HTTP (`TELEMETRY_TURSO_URL` + `TELEMETRY_TURSO_TOKEN`)
//   3. Neon Postgres SQL-over-HTTP (`TELEMETRY_NEON_HTTP_URL` + `TELEMETRY_NEON_AUTH`)
//   4. Ephemeral in-isolate memory ring buffer (default fallback; never touches D1/R2)

export type TelemetryBackendKind = "supabase_postgrest" | "turso_hrana" | "neon_http" | "ephemeral_memory";

export interface DiskVolumeTelemetry {
  mount: string;
  fs?: string;
  total_bytes: number;
  used_bytes: number;
  free_bytes: number;
  used_pct: number;
}

export interface DiskTelemetry {
  total_bytes: number;
  used_bytes: number;
  free_bytes: number;
  used_pct: number;
  volumes?: DiskVolumeTelemetry[];
}

export interface RamTelemetry {
  total_bytes: number;
  used_bytes: number;
  free_bytes: number;
  available_bytes?: number;
  swap_total_bytes?: number;
  swap_used_bytes?: number;
  used_pct: number;
}

export interface CpuTelemetry {
  model?: string;
  total_cores: number;
  logical_threads?: number;
  big_cores?: number;
  small_cores?: number;
  total_util_pct: number;
  big_util_pct?: number;
  small_util_pct?: number;
  load_1m?: number;
  load_5m?: number;
  load_15m?: number;
  freq_mhz?: number;
  big_max_mhz?: number;
  small_max_mhz?: number;
}

export interface NicTelemetry {
  name: string;
  mac?: string;
  ipv4?: string[];
  ipv6?: string[];
  cidrs?: string[];
  state?: string;
  speed_mbps?: number;
  rx_bps?: number;
  tx_bps?: number;
}

export interface NetworkTelemetry {
  estimated_download_mbps?: number;
  estimated_upload_mbps?: number;
  last_bandwidth_probe_at?: string;
  nics?: NicTelemetry[];
}

export interface OpenPortTelemetry {
  proto: string;
  address: string;
  port: number;
  pid?: number;
  pname?: string;
  state?: string;
}

export interface ServiceTelemetry {
  name: string;
  status: string;
  sub_state?: string;
  pid?: number;
  cpu_pct?: number;
  mem_bytes?: number;
  disk_read_bps?: number;
  disk_write_bps?: number;
}

export interface ProcessTelemetry {
  pid: number;
  pname: string;
  cmdline?: string;
  user?: string;
  cpu_pct?: number;
  mem_bytes?: number;
  disk_bps?: number;
}

export interface WatchedProcessTelemetry {
  pid?: number;
  pname?: string;
  alive: boolean;
  actual_pname?: string | null;
}

export interface HostTelemetrySnapshot {
  host_id: string;
  captured_at: string;
  hostname: string;
  os?: string;
  arch?: string;
  uptime_sec?: number;
  disk?: DiskTelemetry;
  ram?: RamTelemetry;
  cpu?: CpuTelemetry;
  network?: NetworkTelemetry;
  ports?: OpenPortTelemetry[];
  services?: ServiceTelemetry[];
  top_cpu?: ProcessTelemetry[];
  top_memory?: ProcessTelemetry[];
  top_disk?: ProcessTelemetry[];
  watched_processes?: WatchedProcessTelemetry[];
}

export interface HostTelemetryStore {
  readonly backend: TelemetryBackendKind;
  ingest(snapshot: HostTelemetrySnapshot): Promise<void>;
  latest(hostId: string): Promise<HostTelemetrySnapshot | null>;
  history(hostId: string, limit?: number): Promise<HostTelemetrySnapshot[]>;
  latestAll(hostIds?: readonly string[]): Promise<Map<string, HostTelemetrySnapshot>>;
}

export interface TelemetryEnv {
  TELEMETRY_SUPABASE_URL?: string;
  TELEMETRY_SUPABASE_SERVICE_KEY?: string;
  TELEMETRY_TURSO_URL?: string;
  TELEMETRY_TURSO_TOKEN?: string;
  TELEMETRY_NEON_HTTP_URL?: string;
  TELEMETRY_NEON_AUTH?: string;
}

const MAX_PROCESS_LIST = 50;
const MEMORY_RING_LIMIT = 60;

function boundProcesses(list: ProcessTelemetry[] | undefined): ProcessTelemetry[] | undefined {
  if (!Array.isArray(list)) return undefined;
  return list.slice(0, MAX_PROCESS_LIST);
}

const MIN_CANONICAL_ISO_MS = Date.parse("0000-01-01T00:00:00.000Z");
const MAX_CANONICAL_ISO_MS = Date.parse("9999-12-31T23:59:59.999Z");

function normalizeCapturedAt(raw: string | undefined, fallbackNowMs: number): string {
  if (typeof raw === "string") {
    const trimmed = raw.trim();
    if (trimmed.length > 0) {
      const ms = Date.parse(trimmed);
      if (Number.isFinite(ms) && ms >= MIN_CANONICAL_ISO_MS && ms <= MAX_CANONICAL_ISO_MS) {
        return new Date(ms).toISOString();
      }
    }
  }
  return new Date(fallbackNowMs).toISOString();
}

export function normalizeTelemetrySnapshot(
  raw: HostTelemetrySnapshot,
  fallbackNowMs: number = Date.now(),
): HostTelemetrySnapshot {
  return {
    ...raw,
    host_id: raw.host_id.trim(),
    hostname: raw.hostname.trim(),
    captured_at: normalizeCapturedAt(raw.captured_at, fallbackNowMs),
    top_cpu: boundProcesses(raw.top_cpu),
    top_memory: boundProcesses(raw.top_memory),
    top_disk: boundProcesses(raw.top_disk),
  };
}

// ---------------------------------------------------------------------------
// 1. Ephemeral in-isolate memory ring buffer (never touches D1/R2)
// ---------------------------------------------------------------------------

export class MemoryHostTelemetryStore implements HostTelemetryStore {
  readonly backend: TelemetryBackendKind = "ephemeral_memory";
  private readonly samples = new Map<string, HostTelemetrySnapshot[]>();

  async ingest(snapshot: HostTelemetrySnapshot): Promise<void> {
    const clean = normalizeTelemetrySnapshot(snapshot);
    const list = this.samples.get(clean.host_id) ?? [];
    list.unshift(clean);
    if (list.length > MEMORY_RING_LIMIT) {
      list.length = MEMORY_RING_LIMIT;
    }
    this.samples.set(clean.host_id, list);
  }

  async latest(hostId: string): Promise<HostTelemetrySnapshot | null> {
    return this.samples.get(hostId)?.[0] ?? null;
  }

  async history(hostId: string, limit = 20): Promise<HostTelemetrySnapshot[]> {
    const bounded = Math.max(1, Math.min(limit, MEMORY_RING_LIMIT));
    return (this.samples.get(hostId) ?? []).slice(0, bounded);
  }

  async latestAll(hostIds?: readonly string[]): Promise<Map<string, HostTelemetrySnapshot>> {
    const out = new Map<string, HostTelemetrySnapshot>();
    const targets = hostIds ?? [...this.samples.keys()];
    for (const id of targets) {
      const snap = this.samples.get(id)?.[0];
      if (snap) out.set(id, snap);
    }
    return out;
  }
}

// Cloudflare Workers (`workerd`) throws `TypeError: Illegal invocation` if
// `globalThis.fetch` is invoked with `this` bound to a class instance (e.g.
// `this.fetchFn(...)`). Use a stable wrapper for the default so `WeakMap`
// caching in `resolveHostTelemetryStore` stays intact, and dispatch through
// `invokeFetch` so even a caller passing bare `globalThis.fetch` never binds
// `this` to the store instance.
const defaultFetch: typeof fetch = (input, init) => globalThis.fetch(input, init);

function invokeFetch(fetchFn: typeof fetch, input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  if (fetchFn === globalThis.fetch) {
    return globalThis.fetch(input, init);
  }
  return fetchFn(input, init);
}

// ---------------------------------------------------------------------------
// 2. Supabase PostgREST HTTP backend (zero TCP driver overhead)
// ---------------------------------------------------------------------------

export class SupabasePostgrestTelemetryStore implements HostTelemetryStore {
  readonly backend: TelemetryBackendKind = "supabase_postgrest";
  private readonly baseUrl: string;

  constructor(
    url: string,
    private readonly serviceKey: string,
    private readonly fetchFn: typeof fetch = defaultFetch,
  ) {
    this.baseUrl = url.replace(/\/+$/, "");
  }

  private headers(extra?: Record<string, string>): Record<string, string> {
    return {
      apikey: this.serviceKey,
      authorization: `Bearer ${this.serviceKey}`,
      "content-type": "application/json",
      ...extra,
    };
  }

  async ingest(snapshot: HostTelemetrySnapshot): Promise<void> {
    const clean = normalizeTelemetrySnapshot(snapshot);
    const row = {
      host_id: clean.host_id,
      captured_at: clean.captured_at,
      hostname: clean.hostname,
      os: clean.os ?? null,
      arch: clean.arch ?? null,
      cpu_util_pct: clean.cpu?.total_util_pct ?? null,
      ram_used_pct: clean.ram?.used_pct ?? null,
      disk_used_pct: clean.disk?.used_pct ?? null,
      snapshot: clean,
    };
    const latestRes = await invokeFetch(
      this.fetchFn,
      `${this.baseUrl}/rest/v1/host_telemetry_latest?on_conflict=host_id`,
      {
        method: "POST",
        headers: this.headers({ prefer: "resolution=merge-duplicates,return=minimal" }),
        body: JSON.stringify(row),
      },
    );
    if (!latestRes.ok) {
      throw new Error(`supabase_telemetry_latest_failed: HTTP ${latestRes.status}`);
    }
    const sampleRes = await invokeFetch(this.fetchFn, `${this.baseUrl}/rest/v1/host_telemetry_samples`, {
      method: "POST",
      headers: this.headers({ prefer: "return=minimal" }),
      body: JSON.stringify(row),
    });
    if (!sampleRes.ok) {
      throw new Error(`supabase_telemetry_samples_failed: HTTP ${sampleRes.status}`);
    }
  }

  async latest(hostId: string): Promise<HostTelemetrySnapshot | null> {
    const res = await invokeFetch(
      this.fetchFn,
      `${this.baseUrl}/rest/v1/host_telemetry_latest?host_id=eq.${encodeURIComponent(hostId)}&select=snapshot&limit=1`,
      { method: "GET", headers: this.headers() },
    );
    if (!res.ok) throw new Error(`supabase_telemetry_read_failed: HTTP ${res.status}`);
    const rows = (await res.json()) as Array<{ snapshot?: HostTelemetrySnapshot }>;
    return rows[0]?.snapshot ?? null;
  }

  async history(hostId: string, limit = 20): Promise<HostTelemetrySnapshot[]> {
    const bounded = Math.max(1, Math.min(limit, 200));
    const res = await invokeFetch(
      this.fetchFn,
      `${this.baseUrl}/rest/v1/host_telemetry_samples?host_id=eq.${encodeURIComponent(hostId)}&select=snapshot&order=captured_at.desc&limit=${bounded}`,
      { method: "GET", headers: this.headers() },
    );
    if (!res.ok) throw new Error(`supabase_telemetry_history_failed: HTTP ${res.status}`);
    const rows = (await res.json()) as Array<{ snapshot?: HostTelemetrySnapshot }>;
    return rows.map((r) => r.snapshot).filter((s): s is HostTelemetrySnapshot => !!s);
  }

  async latestAll(hostIds?: readonly string[]): Promise<Map<string, HostTelemetrySnapshot>> {
    const filter =
      hostIds && hostIds.length > 0 ? `&host_id=in.(${hostIds.map((id) => encodeURIComponent(id)).join(",")})` : "";
    const res = await invokeFetch(
      this.fetchFn,
      `${this.baseUrl}/rest/v1/host_telemetry_latest?select=host_id,snapshot${filter}`,
      {
        method: "GET",
        headers: this.headers(),
      },
    );
    if (!res.ok) throw new Error(`supabase_telemetry_list_failed: HTTP ${res.status}`);
    const rows = (await res.json()) as Array<{ host_id: string; snapshot?: HostTelemetrySnapshot }>;
    const out = new Map<string, HostTelemetrySnapshot>();
    for (const row of rows) {
      if (row.host_id && row.snapshot) out.set(row.host_id, row.snapshot);
    }
    return out;
  }
}

// ---------------------------------------------------------------------------
// 3. Turso / libSQL Hrana HTTP backend (/v2/pipeline, zero dependencies)
// ---------------------------------------------------------------------------

export const TELEMETRY_RETENTION_MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
export const TELEMETRY_RETENTION_MAX_SAMPLES_PER_HOST = 1000;
export const DEFAULT_TELEMETRY_PRUNE_EVERY = 10;
const TURSO_INGEST_COUNTS_MAX = 1024;

export interface TursoTelemetryRetentionOptions {
  /** Maximum sample age in milliseconds before pruning (default: 7 days). */
  maxAgeMs?: number;
  /** Maximum samples retained per host_id (default: 1000). */
  maxSamplesPerHost?: number;
  /** Run retention DELETE on first ingest per host in the isolate and every N ingests for that host thereafter (default: 10). */
  pruneEvery?: number;
  /** Clock provider for deterministic testing (default: Date.now). */
  now?: () => number;
}

const TURSO_DDL_LATEST = `CREATE TABLE IF NOT EXISTS host_telemetry_latest (
  host_id TEXT PRIMARY KEY,
  captured_at TEXT NOT NULL,
  hostname TEXT NOT NULL,
  snapshot_json TEXT NOT NULL
)`;

const TURSO_DDL_SAMPLES = `CREATE TABLE IF NOT EXISTS host_telemetry_samples (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  host_id TEXT NOT NULL,
  captured_at TEXT NOT NULL,
  hostname TEXT NOT NULL,
  snapshot_json TEXT NOT NULL
)`;

const TURSO_DDL_SAMPLES_IDX = `CREATE INDEX IF NOT EXISTS idx_host_telemetry_samples_host_time ON host_telemetry_samples(host_id, captured_at DESC)`;

interface HranaResult {
  results?: Array<{
    type?: string;
    response?: {
      type?: string;
      result?: {
        cols?: Array<{ name?: string }>;
        rows?: Array<Array<{ type?: string; value?: string | number | null }>>;
      };
    };
    error?: { message?: string };
  }>;
}

export class TursoHranaTelemetryStore implements HostTelemetryStore {
  readonly backend: TelemetryBackendKind = "turso_hrana";
  private readonly pipelineUrl: string;
  private readonly maxAgeMs: number;
  private readonly maxSamplesPerHost: number;
  private readonly pruneEvery: number;
  private readonly nowFn: () => number;
  private schemaInitialized = false;
  private readonly ingestCounts = new Map<string, number>();

  constructor(
    url: string,
    private readonly token: string,
    private readonly fetchFn: typeof fetch = defaultFetch,
    options: TursoTelemetryRetentionOptions = {},
  ) {
    const clean = url.replace(/^libsql:\/\//, "https://").replace(/\/+$/, "");
    this.pipelineUrl = clean.endsWith("/v2/pipeline") ? clean : `${clean}/v2/pipeline`;
    this.maxAgeMs =
      typeof options.maxAgeMs === "number" && Number.isFinite(options.maxAgeMs) && options.maxAgeMs > 0
        ? options.maxAgeMs
        : TELEMETRY_RETENTION_MAX_AGE_MS;
    this.maxSamplesPerHost =
      typeof options.maxSamplesPerHost === "number" &&
      Number.isFinite(options.maxSamplesPerHost) &&
      options.maxSamplesPerHost >= 1
        ? Math.trunc(options.maxSamplesPerHost)
        : TELEMETRY_RETENTION_MAX_SAMPLES_PER_HOST;
    this.pruneEvery =
      typeof options.pruneEvery === "number" && Number.isFinite(options.pruneEvery) && options.pruneEvery >= 1
        ? Math.trunc(options.pruneEvery)
        : DEFAULT_TELEMETRY_PRUNE_EVERY;
    this.nowFn = options.now ?? (() => Date.now());
  }

  private async exec(statements: Array<{ sql: string; args?: Array<string | number | null> }>): Promise<HranaResult> {
    const requests = [
      ...statements.map((stmt) => ({
        type: "execute",
        stmt: {
          sql: stmt.sql,
          args: (stmt.args ?? []).map((arg) =>
            arg === null
              ? { type: "null" }
              : typeof arg === "number"
                ? { type: "integer", value: String(Math.trunc(arg)) }
                : { type: "text", value: arg },
          ),
        },
      })),
      { type: "close" },
    ];
    const res = await invokeFetch(this.fetchFn, this.pipelineUrl, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        ...(this.token ? { authorization: `Bearer ${this.token}` } : {}),
      },
      body: JSON.stringify({ requests }),
    });
    if (!res.ok) {
      throw new Error(`turso_telemetry_failed: HTTP ${res.status}`);
    }
    const body = (await res.json()) as HranaResult;
    for (const r of body.results ?? []) {
      if (r.type === "error") {
        throw new Error(`turso_telemetry_sql_error: ${r.error?.message ?? "unknown"}`);
      }
    }
    return body;
  }

  private async ensureSchema(): Promise<void> {
    if (this.schemaInitialized) return;
    await this.exec([
      { sql: TURSO_DDL_LATEST },
      { sql: TURSO_DDL_SAMPLES },
      { sql: TURSO_DDL_SAMPLES_IDX },
    ]);
    this.schemaInitialized = true;
  }

  async ingest(snapshot: HostTelemetrySnapshot): Promise<void> {
    await this.ensureSchema();
    const clean = normalizeTelemetrySnapshot(snapshot, this.nowFn());
    const json = JSON.stringify(clean);
    const hostCount = this.ingestCounts.get(clean.host_id) ?? 0;
    const shouldPrune = hostCount % this.pruneEvery === 0;
    const statements: Array<{ sql: string; args?: Array<string | number | null> }> = [
      {
        sql: `INSERT INTO host_telemetry_latest (host_id, captured_at, hostname, snapshot_json)
              VALUES (?, ?, ?, ?)
              ON CONFLICT(host_id) DO UPDATE SET
                captured_at = excluded.captured_at,
                hostname = excluded.hostname,
                snapshot_json = excluded.snapshot_json`,
        args: [clean.host_id, clean.captured_at, clean.hostname, json],
      },
      {
        sql: `INSERT INTO host_telemetry_samples (host_id, captured_at, hostname, snapshot_json)
              VALUES (?, ?, ?, ?)`,
        args: [clean.host_id, clean.captured_at, clean.hostname, json],
      },
    ];
    if (shouldPrune) {
      const cutoffIso = new Date(this.nowFn() - this.maxAgeMs).toISOString();
      statements.push({
        sql: `DELETE FROM host_telemetry_samples
              WHERE host_id = ?
                AND (
                  captured_at < ?
                  OR id NOT IN (
                    SELECT id
                    FROM host_telemetry_samples
                    WHERE host_id = ?
                    ORDER BY captured_at DESC, id DESC
                    LIMIT ?
                  )
                )`,
        args: [clean.host_id, cutoffIso, clean.host_id, this.maxSamplesPerHost],
      });
    }
    await this.exec(statements);
    if (!this.ingestCounts.has(clean.host_id) && this.ingestCounts.size >= TURSO_INGEST_COUNTS_MAX) {
      const oldestHost = this.ingestCounts.keys().next().value;
      if (oldestHost !== undefined) this.ingestCounts.delete(oldestHost);
    }
    this.ingestCounts.set(clean.host_id, (this.ingestCounts.get(clean.host_id) ?? hostCount) + 1);
  }

  async latest(hostId: string): Promise<HostTelemetrySnapshot | null> {
    await this.ensureSchema();
    const res = await this.exec([
      { sql: `SELECT snapshot_json FROM host_telemetry_latest WHERE host_id = ? LIMIT 1`, args: [hostId] },
    ]);
    const val = res.results?.[0]?.response?.result?.rows?.[0]?.[0]?.value;
    if (typeof val !== "string") return null;
    return JSON.parse(val) as HostTelemetrySnapshot;
  }

  async history(hostId: string, limit = 20): Promise<HostTelemetrySnapshot[]> {
    await this.ensureSchema();
    const bounded = Math.max(1, Math.min(limit, 200));
    const res = await this.exec([
      {
        sql: `SELECT snapshot_json FROM host_telemetry_samples WHERE host_id = ? ORDER BY captured_at DESC, id DESC LIMIT ?`,
        args: [hostId, bounded],
      },
    ]);
    const rows = res.results?.[0]?.response?.result?.rows ?? [];
    const out: HostTelemetrySnapshot[] = [];
    for (const row of rows) {
      const val = row?.[0]?.value;
      if (typeof val === "string") out.push(JSON.parse(val) as HostTelemetrySnapshot);
    }
    return out;
  }

  async latestAll(hostIds?: readonly string[]): Promise<Map<string, HostTelemetrySnapshot>> {
    await this.ensureSchema();
    const out = new Map<string, HostTelemetrySnapshot>();
    const stmt =
      hostIds && hostIds.length > 0
        ? {
            sql: `SELECT host_id, snapshot_json FROM host_telemetry_latest WHERE host_id IN (${hostIds.map(() => "?").join(",")})`,
            args: [...hostIds],
          }
        : { sql: `SELECT host_id, snapshot_json FROM host_telemetry_latest` };
    const res = await this.exec([stmt]);
    const rows = res.results?.[0]?.response?.result?.rows ?? [];
    for (const row of rows) {
      const id = row?.[0]?.value;
      const json = row?.[1]?.value;
      if (typeof id === "string" && typeof json === "string") {
        out.set(id, JSON.parse(json) as HostTelemetrySnapshot);
      }
    }
    return out;
  }
}

// ---------------------------------------------------------------------------
// 4. Neon Postgres SQL-over-HTTP backend (POST /sql)
// ---------------------------------------------------------------------------

export class NeonHttpTelemetryStore implements HostTelemetryStore {
  readonly backend: TelemetryBackendKind = "neon_http";

  constructor(
    private readonly sqlUrl: string,
    private readonly authHeader: string,
    private readonly fetchFn: typeof fetch = defaultFetch,
  ) {}

  private async query<T = Record<string, unknown>>(sql: string, params: unknown[] = []): Promise<T[]> {
    const res = await invokeFetch(this.fetchFn, this.sqlUrl, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "neon-connection-string": this.authHeader,
      },
      body: JSON.stringify({ query: sql, params }),
    });
    if (!res.ok) {
      throw new Error(`neon_telemetry_failed: HTTP ${res.status}`);
    }
    const body = (await res.json()) as { rows?: T[] };
    return body.rows ?? [];
  }

  async ingest(snapshot: HostTelemetrySnapshot): Promise<void> {
    const clean = normalizeTelemetrySnapshot(snapshot);
    const json = JSON.stringify(clean);
    await this.query(
      `INSERT INTO public.host_telemetry_latest (host_id, captured_at, hostname, os, arch, cpu_util_pct, ram_used_pct, disk_used_pct, snapshot)
       VALUES ($1, $2::timestamptz, $3, $4, $5, $6, $7, $8, $9::jsonb)
       ON CONFLICT (host_id) DO UPDATE SET
         captured_at = EXCLUDED.captured_at,
         hostname = EXCLUDED.hostname,
         os = EXCLUDED.os,
         arch = EXCLUDED.arch,
         cpu_util_pct = EXCLUDED.cpu_util_pct,
         ram_used_pct = EXCLUDED.ram_used_pct,
         disk_used_pct = EXCLUDED.disk_used_pct,
         snapshot = EXCLUDED.snapshot,
         updated_at = now()`,
      [
        clean.host_id,
        clean.captured_at,
        clean.hostname,
        clean.os ?? null,
        clean.arch ?? null,
        clean.cpu?.total_util_pct ?? null,
        clean.ram?.used_pct ?? null,
        clean.disk?.used_pct ?? null,
        json,
      ],
    );
    await this.query(
      `INSERT INTO public.host_telemetry_samples (host_id, captured_at, hostname, os, arch, cpu_util_pct, ram_used_pct, disk_used_pct, snapshot)
       VALUES ($1, $2::timestamptz, $3, $4, $5, $6, $7, $8, $9::jsonb)`,
      [
        clean.host_id,
        clean.captured_at,
        clean.hostname,
        clean.os ?? null,
        clean.arch ?? null,
        clean.cpu?.total_util_pct ?? null,
        clean.ram?.used_pct ?? null,
        clean.disk?.used_pct ?? null,
        json,
      ],
    );
  }

  async latest(hostId: string): Promise<HostTelemetrySnapshot | null> {
    const rows = await this.query<{ snapshot?: HostTelemetrySnapshot }>(
      `SELECT snapshot FROM public.host_telemetry_latest WHERE host_id = $1 LIMIT 1`,
      [hostId],
    );
    return rows[0]?.snapshot ?? null;
  }

  async history(hostId: string, limit = 20): Promise<HostTelemetrySnapshot[]> {
    const bounded = Math.max(1, Math.min(limit, 200));
    const rows = await this.query<{ snapshot?: HostTelemetrySnapshot }>(
      `SELECT snapshot FROM public.host_telemetry_samples WHERE host_id = $1 ORDER BY captured_at DESC LIMIT $2`,
      [hostId, bounded],
    );
    return rows.map((r) => r.snapshot).filter((s): s is HostTelemetrySnapshot => !!s);
  }

  async latestAll(hostIds?: readonly string[]): Promise<Map<string, HostTelemetrySnapshot>> {
    const rows =
      hostIds && hostIds.length > 0
        ? await this.query<{ host_id: string; snapshot?: HostTelemetrySnapshot }>(
            `SELECT host_id, snapshot FROM public.host_telemetry_latest WHERE host_id = ANY($1::text[])`,
            [hostIds],
          )
        : await this.query<{ host_id: string; snapshot?: HostTelemetrySnapshot }>(
            `SELECT host_id, snapshot FROM public.host_telemetry_latest`,
          );
    const out = new Map<string, HostTelemetrySnapshot>();
    for (const row of rows) {
      if (row.host_id && row.snapshot) out.set(row.host_id, row.snapshot);
    }
    return out;
  }
}

const defaultMemoryTelemetry = new MemoryHostTelemetryStore();
const TURSO_STORE_CACHE_MAX = 16;
const tursoStoresByFetch = new WeakMap<typeof fetch, Map<string, { token: string; store: TursoHranaTelemetryStore }>>();

function getOrCreateTursoStore(tursoUrl: string, tursoToken: string, fetchFn: typeof fetch): TursoHranaTelemetryStore {
  let byUrl = tursoStoresByFetch.get(fetchFn);
  if (!byUrl) {
    byUrl = new Map();
    tursoStoresByFetch.set(fetchFn, byUrl);
  }
  const existing = byUrl.get(tursoUrl);
  if (existing && existing.token === tursoToken) {
    return existing.store;
  }
  if (!existing && byUrl.size >= TURSO_STORE_CACHE_MAX) {
    const oldest = byUrl.keys().next().value;
    if (oldest !== undefined) byUrl.delete(oldest);
  }
  const store = new TursoHranaTelemetryStore(tursoUrl, tursoToken, fetchFn);
  byUrl.set(tursoUrl, { token: tursoToken, store });
  return store;
}

/**
 * Select the telemetry backend from env vars. Never falls back to D1 or R2.
 */
export function resolveHostTelemetryStore(
  env: TelemetryEnv,
  fetchFn: typeof fetch = defaultFetch,
): HostTelemetryStore {
  const supaUrl = env.TELEMETRY_SUPABASE_URL?.trim();
  const supaKey = env.TELEMETRY_SUPABASE_SERVICE_KEY?.trim();
  if (supaUrl && supaKey) {
    return new SupabasePostgrestTelemetryStore(supaUrl, supaKey, fetchFn);
  }
  const tursoUrl = env.TELEMETRY_TURSO_URL?.trim();
  const tursoToken = env.TELEMETRY_TURSO_TOKEN?.trim();
  if (tursoUrl && tursoToken) {
    return getOrCreateTursoStore(tursoUrl, tursoToken, fetchFn);
  }
  const neonUrl = env.TELEMETRY_NEON_HTTP_URL?.trim();
  const neonAuth = env.TELEMETRY_NEON_AUTH?.trim();
  if (neonUrl && neonAuth) {
    return new NeonHttpTelemetryStore(neonUrl, neonAuth, fetchFn);
  }
  return defaultMemoryTelemetry;
}
