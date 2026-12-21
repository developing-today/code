// The actions-exec session store (#18230, slice of the #18230
// queue-door completion tracker; the engine is src/actions-exec.ts):
// the three tables of the native broker's actions-exec engine
// (pkgs/fleet/crates/fleet-queue/src/turso_queue/actions_exec.rs,
// #13774) — sessions, commands, IO chunks — behind an async
// boundary, with the same conditional-UPDATE discipline: every
// state transition is one guarded update whose guard re-checks the
// expected prior state, so racing verbs resolve to exactly one
// winner, exactly as at the native broker.
//
// This store is deliberately NOT part of the QueueStore interface:
// actions-exec rows are not queue rows, the libsql queue stores
// never created these tables (see libsql-queue-store.ts), and the
// door's queue parity suites stay untouched. The D1 implementation
// (src/d1-actions-exec-store.ts) shares the queue door's D1
// database and creates the tables lazily (CREATE TABLE IF NOT
// EXISTS on first use, the d1-decisions-store posture); the
// in-memory implementation below is the local/dev fixture and the
// second test peer.

/** One actions_exec_sessions row, native column names and shapes. */
export interface AeSessionRow {
  handle: string;
  host_repo: string;
  workflow: string;
  seat: string;
  state: string;
  hide_logs: number;
  run_id: number | null;
  run_attempt: number | null;
  lease_until: string;
  max_until: string;
  ext_state: string | null;
  ext_seconds: number | null;
  ext_count: number;
  ext_total_s: number;
  ext_tier: number | null;
  ext_decide_after: string | null;
  ext_reason: string | null;
  context: string | null;
  created_at: string;
  updated_at: string;
  closed_at: string | null;
}

/** One actions_exec_commands row. */
export interface AeCommandRow {
  cmd_id: string;
  handle: string;
  seq: number;
  text: string;
  timeout_s: number;
  state: string;
  exit_code: number | null;
  created_at: string;
  updated_at: string;
}

/** One actions_exec_io row. */
export interface AeIoRow {
  id: number;
  handle: string;
  cmd_id: string;
  seq: number;
  stream: string;
  data: string;
  created_at: string;
}

/**
 * The guard half of a conditional session update: every field set
 * here must hold on the stored row for the update to land. Mirrors
 * the native engine's WHERE clauses (state IN (...), state <>
 * 'closed', ext_state = 'pending', COALESCE(ext_state,'') <>
 * 'pending').
 */
export interface AeSessionGuard {
  /** state must be one of these. */
  statesIn?: string[];
  /** state must differ from this. */
  stateNot?: string;
  /** ext_state must equal this (null = IS NULL). */
  extState?: string | null;
  /** COALESCE(ext_state, '') <> 'pending' must hold. */
  extStateNotPending?: boolean;
}

/** The set half of a conditional session update. */
export interface AeSessionSet {
  fields: Partial<AeSessionRow>;
  /** Columns incremented by the given delta in the same statement
   * (the extension counters: ext_count +1, ext_total_s +extend_s). */
  inc?: Partial<Record<"ext_count" | "ext_total_s", number>>;
  /** Columns set only when currently NULL (register's run binding:
   * run_id = COALESCE(run_id, ?)). */
  coalesce?: Partial<AeSessionRow>;
}

export interface ActionsExecStore {
  getSession(handle: string): Promise<AeSessionRow | null>;
  insertSession(row: AeSessionRow): Promise<void>;
  /** One conditional UPDATE; returns the affected-row count. */
  updateSessionWhere(handle: string, guard: AeSessionGuard, set: AeSessionSet): Promise<number>;

  maxCommandSeq(handle: string): Promise<number>;
  insertCommand(row: AeCommandRow): Promise<void>;
  listCommands(handle: string): Promise<AeCommandRow[]>;
  queuedCommands(handle: string, limit: number): Promise<AeCommandRow[]>;
  /** Guarded command transition (io's queued->running, result's
   * queued|running->done); returns the affected-row count. */
  updateCommandWhere(cmdId: string, fromStates: string[], set: Partial<AeCommandRow>): Promise<number>;
  /** Close's sweep: this session's still-queued commands -> error. */
  errorQueuedCommands(handle: string, updatedAt: string): Promise<void>;

  insertIo(row: Omit<AeIoRow, "id">): Promise<number>;
  listIo(handle: string, afterId: number, cmdId: string | null, limit: number): Promise<AeIoRow[]>;
}

/** The native DDL, verbatim (actions_exec.rs ACTIONS_EXEC_DDL_*). */
export const ACTIONS_EXEC_DDL: string[] = [
  "CREATE TABLE IF NOT EXISTS actions_exec_sessions (" +
    "handle TEXT PRIMARY KEY, host_repo TEXT NOT NULL, workflow TEXT NOT NULL, " +
    "seat TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'open', " +
    "hide_logs INTEGER NOT NULL DEFAULT 0, " +
    "run_id INTEGER, run_attempt INTEGER, " +
    "lease_until TEXT NOT NULL, max_until TEXT NOT NULL, " +
    "ext_state TEXT, ext_seconds INTEGER, " +
    "ext_count INTEGER NOT NULL DEFAULT 0, ext_total_s INTEGER NOT NULL DEFAULT 0, " +
    "ext_tier INTEGER, ext_decide_after TEXT, ext_reason TEXT, context TEXT, " +
    "created_at TEXT NOT NULL, updated_at TEXT NOT NULL, closed_at TEXT)",
  "CREATE TABLE IF NOT EXISTS actions_exec_commands (" +
    "cmd_id TEXT PRIMARY KEY, handle TEXT NOT NULL, seq INTEGER NOT NULL, " +
    "text TEXT NOT NULL, timeout_s INTEGER NOT NULL DEFAULT 60, " +
    "state TEXT NOT NULL DEFAULT 'queued', exit_code INTEGER, " +
    "created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
  "CREATE INDEX IF NOT EXISTS actions_exec_commands_handle ON actions_exec_commands(handle, seq)",
  "CREATE TABLE IF NOT EXISTS actions_exec_io (" +
    "id INTEGER PRIMARY KEY AUTOINCREMENT, handle TEXT NOT NULL, " +
    "cmd_id TEXT NOT NULL, seq INTEGER NOT NULL, stream TEXT NOT NULL, " +
    "data TEXT NOT NULL, created_at TEXT NOT NULL)",
  "CREATE INDEX IF NOT EXISTS actions_exec_io_cmd ON actions_exec_io(cmd_id, id)",
];

function guardHolds(row: AeSessionRow, guard: AeSessionGuard): boolean {
  if (guard.statesIn && !guard.statesIn.includes(row.state)) return false;
  if (guard.stateNot !== undefined && row.state === guard.stateNot) return false;
  if (guard.extState !== undefined && row.ext_state !== guard.extState) return false;
  if (guard.extStateNotPending && (row.ext_state ?? "") === "pending") return false;
  return true;
}

function applySet(row: AeSessionRow, set: AeSessionSet): void {
  const target = row as unknown as Record<string, unknown>;
  for (const [k, v] of Object.entries(set.fields)) target[k] = v;
  if (set.inc) {
    for (const [k, d] of Object.entries(set.inc)) {
      target[k] = ((target[k] as number | null) ?? 0) + (d as number);
    }
  }
  if (set.coalesce) {
    for (const [k, v] of Object.entries(set.coalesce)) {
      if (target[k] === null || target[k] === undefined) target[k] = v;
    }
  }
}

const cloneRow = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

/** The in-memory fixture: local/dev stand-in and test peer with the
 * same guard semantics as the D1 store's SQL. */
export class MemoryActionsExecStore implements ActionsExecStore {
  private sessions = new Map<string, AeSessionRow>();
  private commands = new Map<string, AeCommandRow>();
  private io: AeIoRow[] = [];
  private nextIoId = 1;

  async getSession(handle: string): Promise<AeSessionRow | null> {
    const row = this.sessions.get(handle);
    return row ? cloneRow(row) : null;
  }

  async insertSession(row: AeSessionRow): Promise<void> {
    if (this.sessions.has(row.handle)) {
      throw new Error(`UNIQUE constraint failed: actions_exec_sessions.handle`);
    }
    this.sessions.set(row.handle, cloneRow(row));
  }

  async updateSessionWhere(handle: string, guard: AeSessionGuard, set: AeSessionSet): Promise<number> {
    const row = this.sessions.get(handle);
    if (!row || !guardHolds(row, guard)) return 0;
    applySet(row, set);
    return 1;
  }

  async maxCommandSeq(handle: string): Promise<number> {
    let max = 0;
    for (const c of this.commands.values()) {
      if (c.handle === handle && c.seq > max) max = c.seq;
    }
    return max;
  }

  async insertCommand(row: AeCommandRow): Promise<void> {
    if (this.commands.has(row.cmd_id)) {
      throw new Error(`UNIQUE constraint failed: actions_exec_commands.cmd_id`);
    }
    this.commands.set(row.cmd_id, cloneRow(row));
  }

  async listCommands(handle: string): Promise<AeCommandRow[]> {
    return [...this.commands.values()]
      .filter((c) => c.handle === handle)
      .sort((a, b) => a.seq - b.seq)
      .map(cloneRow);
  }

  async queuedCommands(handle: string, limit: number): Promise<AeCommandRow[]> {
    return (await this.listCommands(handle)).filter((c) => c.state === "queued").slice(0, limit);
  }

  async updateCommandWhere(cmdId: string, fromStates: string[], set: Partial<AeCommandRow>): Promise<number> {
    const row = this.commands.get(cmdId);
    if (!row || !fromStates.includes(row.state)) return 0;
    Object.assign(row, set);
    return 1;
  }

  async errorQueuedCommands(handle: string, updatedAt: string): Promise<void> {
    for (const c of this.commands.values()) {
      if (c.handle === handle && c.state === "queued") {
        c.state = "error";
        c.updated_at = updatedAt;
      }
    }
  }

  async insertIo(row: Omit<AeIoRow, "id">): Promise<number> {
    const id = this.nextIoId++;
    this.io.push({ ...row, id });
    return id;
  }

  async listIo(handle: string, afterId: number, cmdId: string | null, limit: number): Promise<AeIoRow[]> {
    return this.io
      .filter((r) => r.handle === handle && r.id > afterId && (cmdId === null || r.cmd_id === cmdId))
      .sort((a, b) => a.id - b.id)
      .slice(0, limit)
      .map(cloneRow);
  }
}
