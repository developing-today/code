// The jobs store for pm-dispatch-hosted (#16886): the D1
// `fleet-dispatch-jobs` database (0beba01a-cb88-45eb-b0f6-7d69e961d04f),
// reached exactly the way #14840 wired it — through the d1-gateway
// Worker (pkgs/d1-gateway/worker). Over the Gateway service-binding
// entrypoint no token is needed: `env.D1GW.pipeline("<db>", body)`
// runs a Hrana v2 JSON pipeline against the gateway's D1 binding.
//
// This slice is READ-ONLY over the `jobs` table. The single write it
// ever issues is its own heartbeat row in its own table
// (`dispatch_hosted_meta`), from the Cron Trigger — no scheduling,
// no launches, no writes to `jobs`.
//
// The `jobs` table (14 columns; schema of record:
// pkgs/fleet/book/concepts/dispatch-jobs-store.md):
//   id, created_at, name, target_repo, target_ref, script, status,
//   run_id, run_url, exit_code, output_tail, updated_at, submodule,
//   commands

export const JOBS_DATABASE = "fleet-dispatch-jobs";

export const JOB_COLUMNS = [
  "id",
  "created_at",
  "name",
  "target_repo",
  "target_ref",
  "script",
  "status",
  "run_id",
  "run_url",
  "exit_code",
  "output_tail",
  "updated_at",
  "submodule",
  "commands",
] as const;

/** Columns whose values are integers in the store; decoded to number. */
const INTEGER_COLUMNS = new Set(["exit_code"]);

export interface Job {
  id: string;
  created_at: string | null;
  name: string | null;
  target_repo: string | null;
  target_ref: string | null;
  script: string | null;
  status: string | null;
  run_id: string | null;
  run_url: string | null;
  exit_code: number | null;
  output_tail: string | null;
  updated_at: string | null;
  submodule: string | null;
  commands: string | null;
}

/** The Gateway entrypoint's shape (pkgs/d1-gateway/worker/src/index.js). */
export interface GatewayBinding {
  pipeline(db: string, body: unknown): Promise<HranaPipelineResult>;
}

// ---- Hrana v2 wire shapes (pkgs/d1-gateway/worker/src/hrana.js) ----

export type HranaValue =
  | { type: "null" }
  | { type: "integer"; value: string }
  | { type: "float"; value: number }
  | { type: "text"; value: string }
  | { type: "blob"; base64: string };

export interface HranaPipelineResult {
  baton: string | null;
  base_url: string | null;
  results: Array<
    | { type: "ok"; response: { type: "execute"; result: HranaExecuteResult } | { type: "close" } }
    | { type: "error"; error: { message: string } }
  >;
}

export interface HranaExecuteResult {
  cols: Array<{ name: string; decltype: string | null }>;
  rows: HranaValue[][];
  affected_row_count: number;
  last_insert_rowid: string | null;
}

export function encodeValue(v: string | number | null): HranaValue {
  if (v === null) return { type: "null" };
  if (typeof v === "number") {
    return Number.isInteger(v) ? { type: "integer", value: String(v) } : { type: "float", value: v };
  }
  return { type: "text", value: v };
}

export function decodeValue(v: HranaValue): string | number | null {
  switch (v.type) {
    case "null":
      return null;
    case "integer":
      return Number(v.value);
    case "float":
      return v.value;
    case "text":
      return v.value;
    case "blob":
      return v.base64;
  }
}

function executeRequest(sql: string, args: Array<string | number | null>) {
  return { type: "execute" as const, stmt: { sql, args: args.map(encodeValue), want_rows: true } };
}

/** Build one pipeline body: the given statements, then close. */
export function pipelineBody(statements: Array<{ sql: string; args?: Array<string | number | null> }>) {
  return {
    requests: [...statements.map((s) => executeRequest(s.sql, s.args ?? [])), { type: "close" as const }],
  };
}

/**
 * Run a pipeline and return each execute step's result, in order.
 * Oracle: a step the gateway marks `error` (or a short results list)
 * throws — a partial or failed read is never decoded as data.
 */
export async function runStatements(
  gateway: GatewayBinding,
  statements: Array<{ sql: string; args?: Array<string | number | null> }>,
): Promise<HranaExecuteResult[]> {
  const out = await gateway.pipeline(JOBS_DATABASE, pipelineBody(statements));
  const results: HranaExecuteResult[] = [];
  for (const r of out.results) {
    if (r.type === "error") throw new Error(`d1-gateway pipeline error: ${r.error.message}`);
    if (r.response.type === "execute") results.push(r.response.result);
  }
  if (results.length !== statements.length) {
    throw new Error(
      `d1-gateway pipeline returned ${results.length} execute results for ${statements.length} statements`,
    );
  }
  return results;
}

function rowsToJobs(result: HranaExecuteResult): Job[] {
  const names = result.cols.map((c) => c.name);
  return result.rows.map((row) => {
    const job: Record<string, string | number | null> = {};
    names.forEach((name, i) => {
      const v = decodeValue(row[i]);
      job[name] = INTEGER_COLUMNS.has(name) && typeof v === "string" ? Number(v) : v;
    });
    return job as unknown as Job;
  });
}

export interface JobsStore {
  /** Cheap reachability probe for /health: one trivial read. */
  ping(): Promise<boolean>;
  listJobs(opts: { limit: number; status?: string }): Promise<Job[]>;
  getJob(id: string): Promise<Job | null>;
  /** The cron heartbeat: the ONLY write this Worker ever issues. */
  heartbeat(atIso: string, cron: string): Promise<void>;
}

export class GatewayJobsStore implements JobsStore {
  constructor(private readonly gateway: GatewayBinding) {}

  async ping(): Promise<boolean> {
    try {
      const [r] = await runStatements(this.gateway, [{ sql: "SELECT 1 AS one" }]);
      return r.rows.length === 1;
    } catch {
      return false;
    }
  }

  async listJobs(opts: { limit: number; status?: string }): Promise<Job[]> {
    const cols = JOB_COLUMNS.join(", ");
    const stmt =
      opts.status !== undefined
        ? {
            sql: `SELECT ${cols} FROM jobs WHERE status = ? ORDER BY created_at DESC LIMIT ?`,
            args: [opts.status, opts.limit] as Array<string | number | null>,
          }
        : {
            sql: `SELECT ${cols} FROM jobs ORDER BY created_at DESC LIMIT ?`,
            args: [opts.limit] as Array<string | number | null>,
          };
    const [r] = await runStatements(this.gateway, [stmt]);
    return rowsToJobs(r);
  }

  async getJob(id: string): Promise<Job | null> {
    const cols = JOB_COLUMNS.join(", ");
    const [r] = await runStatements(this.gateway, [{ sql: `SELECT ${cols} FROM jobs WHERE id = ?`, args: [id] }]);
    const jobs = rowsToJobs(r);
    return jobs.length > 0 ? jobs[0] : null;
  }

  async heartbeat(atIso: string, cron: string): Promise<void> {
    await runStatements(this.gateway, [
      {
        sql: "CREATE TABLE IF NOT EXISTS dispatch_hosted_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL)",
      },
      {
        sql: "INSERT INTO dispatch_hosted_meta (key, value, updated_at) VALUES ('heartbeat', ?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        args: [cron, atIso],
      },
    ]);
  }
}
