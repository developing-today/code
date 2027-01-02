/**
 * Minimal libSQL HTTP client (the /v2/pipeline route every fleet
 * Turso writer uses: the Edge Function mirror, fleet-fetch, the
 * queue broker's Turso backend). Statements use typed args, never
 * string interpolation.
 */
export type TursoArg = { type: "null" } | { type: "text"; value: string } | { type: "integer"; value: string };

export const tArg = (v: string | null | undefined): TursoArg =>
  v === null || v === undefined ? { type: "null" } : { type: "text", value: v };
export const iArg = (v: number | null | undefined): TursoArg =>
  v === null || v === undefined || !Number.isFinite(v)
    ? { type: "null" }
    : { type: "integer", value: String(Math.trunc(v)) };

interface PipelineResult {
  type: string;
  error?: { message?: string };
  response?: {
    result?: {
      rows?: TursoArg[][];
      last_insert_rowid?: number;
    };
  };
}

/**
 * The d1-gateway Worker's service-binding entrypoint (Turso -> D1 move,
 * 2026-11-25). A URL of the form `d1gw://<database>` sends the same
 * pipeline body to env.D1GW.pipeline(<database>, body) instead of
 * fetching a Turso host.
 */
export interface D1Gateway {
  pipeline(db: string, body: unknown): Promise<{ results?: PipelineResult[] }>;
}

let gateway: D1Gateway | undefined;

/** Called once per request with the Worker env. */
export function configureTursoGateway(binding: D1Gateway | undefined): void {
  gateway = binding;
}

// Schema-ensure DDL memo (#37270): every webhook re-sent ~20
// CREATE TABLE/INDEX IF NOT EXISTS statements (~2.5k executions/h
// each, 2027-01-02) in DDL-only batches and mixed into write
// batches. The DDL is idempotent and changes only on deploy, so
// once this isolate has run a given statement against a given
// database URL, repeats within the TTL are stripped from the
// pipeline (a DDL-only batch then makes no pipeline call at all).
// Recorded only after a successful batch, so a failed ensure is
// never memoized. Bound: a table dropped out-of-band is not
// recreated by this isolate for up to the TTL.
const DDL_TTL_MS = 10 * 60 * 1000;
const ddlSeen = new Map<string, number>();

function isMemoizableDdl(sql: string): boolean {
  return /^create (table|index|unique index) if not exists\b/i.test(
    sql.replace(/\s+/g, " ").trim(),
  );
}

/** Test seam: drop the DDL memo between cases. */
export function resetDdlMemoForTests(): void {
  ddlSeen.clear();
}

export class Turso {
  constructor(
    private url: string,
    private token: string,
  ) {}

  /** Run statements in one pipeline; throws on any error result. */
  async batch(stmts: { sql: string; args?: TursoArg[] }[]): Promise<PipelineResult[]> {
    const now = Date.now();
    const fresh: typeof stmts = [];
    const freshIdx: number[] = [];
    stmts.forEach((s, i) => {
      const key = `${this.url}\n${s.sql.replace(/\s+/g, " ").trim().toLowerCase()}`;
      if (!s.args?.length && isMemoizableDdl(s.sql) && (ddlSeen.get(key) ?? 0) > now) return;
      fresh.push(s);
      freshIdx.push(i);
    });
    const okResult: PipelineResult = {
      type: "ok",
      response: { result: { rows: [] } },
    };
    if (fresh.length === 0) return stmts.map(() => okResult);
    const sent = await this.send(fresh);
    fresh.forEach((s) => {
      if (!s.args?.length && isMemoizableDdl(s.sql)) {
        if (ddlSeen.size >= 1024) ddlSeen.delete(ddlSeen.keys().next().value as string);
        ddlSeen.set(
          `${this.url}\n${s.sql.replace(/\s+/g, " ").trim().toLowerCase()}`,
          Date.now() + DDL_TTL_MS,
        );
      }
    });
    if (fresh.length === stmts.length) return sent;
    const out: PipelineResult[] = stmts.map(() => okResult);
    freshIdx.forEach((origIdx, k) => {
      out[origIdx] = sent[k];
    });
    return out;
  }

  private async send(stmts: { sql: string; args?: TursoArg[] }[]): Promise<PipelineResult[]> {
    if (this.url?.startsWith("d1gw://")) {
      if (!gateway) throw new Error("turso pipeline failed: d1gw URL but no D1GW binding");
      const body = {
        requests: [
          ...stmts.map((s) => ({
            type: "execute",
            stmt: s.args ? { sql: s.sql, args: s.args } : { sql: s.sql },
          })),
          { type: "close" },
        ],
      };
      const out = await gateway.pipeline(this.url.slice("d1gw://".length), body);
      if (!out || typeof out !== "object" || !Array.isArray(out.results)) {
        throw new Error("turso pipeline failed: malformed response (missing results)");
      }
      const failed = out.results.find((r) => r?.type === "error");
      if (failed) {
        throw new Error(`turso pipeline failed: ${failed.error?.message ?? "pipeline error"}`);
      }
      return out.results;
    }
    if (!this.url || !this.token) throw new Error("turso url/token unset");
    const res = await fetch(`${this.url}/v2/pipeline`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${this.token}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        requests: [
          ...stmts.map((s) => ({
            type: "execute",
            stmt: s.args ? { sql: s.sql, args: s.args } : { sql: s.sql },
          })),
          { type: "close" },
        ],
      }),
    });
    if (!res.ok) throw new Error(`turso pipeline failed: HTTP ${res.status}`);
    // The envelope is validated before anything reads it (#6949): a 200
    // whose body is not the pipeline shape (null, a scalar, an object
    // without a results array, non-JSON) must fail in this client's own
    // contract form, never resolve as a successful write or escape as a
    // raw TypeError/SyntaxError from a downstream dereference.
    let out: { results?: PipelineResult[] };
    try {
      out = (await res.json()) as { results?: PipelineResult[] };
    } catch {
      throw new Error("turso pipeline failed: malformed response (not JSON)");
    }
    if (!out || typeof out !== "object" || !Array.isArray(out.results)) {
      throw new Error("turso pipeline failed: malformed response (missing results)");
    }
    const failed = out.results.find((r) => r?.type === "error");
    if (failed) {
      throw new Error(`turso pipeline failed: ${failed.error?.message ?? "pipeline error"}`);
    }
    return out.results;
  }

  async execute(sql: string, args?: TursoArg[]): Promise<PipelineResult> {
    const results = await this.batch([{ sql, args }]);
    const first: PipelineResult | undefined = results[0];
    if (!first || typeof first !== "object") {
      throw new Error("turso pipeline failed: malformed response (missing statement result)");
    }
    return first;
  }

  /** First column of first row as text, or null when no row. */
  async queryText(sql: string, args?: TursoArg[]): Promise<string | null> {
    const r = await this.execute(sql, args);
    const rows = r.response?.result?.rows ?? [];
    const first = rows[0]?.[0];
    if (!first || first.type === "null") return null;
    return "value" in first ? String(first.value) : null;
  }
}
