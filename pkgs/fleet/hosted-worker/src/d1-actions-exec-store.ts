// The D1 ActionsExecStore (#18230): the actions-exec session
// tables over the queue door's Cloudflare D1 database — the same
// database D1QueueStore serves (wrangler QUEUE_D1 binding), so a
// session opened at the hosted door and the queue rows it cites
// live in one store. The tables are NOT part of the shared queue
// schema (the libsql queue stores never created them); this store
// creates them lazily on first use with the native engine's own
// DDL (CREATE TABLE IF NOT EXISTS — against a database where the
// deployment already provisioned them it is a no-op), the
// d1-decisions-store posture. Guard translation is one WHERE
// clause per conditional update, atomic at the DB, exactly the
// native engine's statements.

import type { SqlParam } from "./libsql-queue-store.ts";
import { D1DatabaseClient, type D1Client, type D1DatabaseLike, type D1Result } from "./d1-queue-store.ts";
import {
  ACTIONS_EXEC_DDL,
  type ActionsExecStore,
  type AeCommandRow,
  type AeIoRow,
  type AeSessionGuard,
  type AeSessionRow,
  type AeSessionSet,
} from "./actions-exec-store.ts";

const SESSION_COLS =
  "handle, host_repo, workflow, seat, state, hide_logs, run_id, run_attempt, " +
  "lease_until, max_until, ext_state, ext_seconds, ext_count, ext_total_s, ext_tier, " +
  "ext_decide_after, ext_reason, context, created_at, updated_at, closed_at";
const COMMAND_COLS = "cmd_id, handle, seq, text, timeout_s, state, exit_code, created_at, updated_at";
const IO_COLS = "id, handle, cmd_id, seq, stream, data, created_at";

function num(v: unknown): number | null {
  return typeof v === "number" ? v : null;
}

function readSession(r: Record<string, unknown>): AeSessionRow {
  return {
    handle: r["handle"] as string,
    host_repo: r["host_repo"] as string,
    workflow: r["workflow"] as string,
    seat: r["seat"] as string,
    state: r["state"] as string,
    hide_logs: (r["hide_logs"] as number) ?? 0,
    run_id: num(r["run_id"]),
    run_attempt: num(r["run_attempt"]),
    lease_until: r["lease_until"] as string,
    max_until: r["max_until"] as string,
    ext_state: (r["ext_state"] as string | null) ?? null,
    ext_seconds: num(r["ext_seconds"]),
    ext_count: (r["ext_count"] as number) ?? 0,
    ext_total_s: (r["ext_total_s"] as number) ?? 0,
    ext_tier: num(r["ext_tier"]),
    ext_decide_after: (r["ext_decide_after"] as string | null) ?? null,
    ext_reason: (r["ext_reason"] as string | null) ?? null,
    context: (r["context"] as string | null) ?? null,
    created_at: r["created_at"] as string,
    updated_at: r["updated_at"] as string,
    closed_at: (r["closed_at"] as string | null) ?? null,
  };
}

function readCommand(r: Record<string, unknown>): AeCommandRow {
  return {
    cmd_id: r["cmd_id"] as string,
    handle: r["handle"] as string,
    seq: r["seq"] as number,
    text: r["text"] as string,
    timeout_s: r["timeout_s"] as number,
    state: r["state"] as string,
    exit_code: num(r["exit_code"]),
    created_at: r["created_at"] as string,
    updated_at: r["updated_at"] as string,
  };
}

function readIo(r: Record<string, unknown>): AeIoRow {
  return {
    id: r["id"] as number,
    handle: r["handle"] as string,
    cmd_id: r["cmd_id"] as string,
    seq: r["seq"] as number,
    stream: r["stream"] as string,
    data: r["data"] as string,
    created_at: r["created_at"] as string,
  };
}

function guardSql(guard: AeSessionGuard, args: SqlParam[]): string {
  const parts: string[] = [];
  if (guard.statesIn) {
    parts.push(`state IN (${guard.statesIn.map(() => "?").join(", ")})`);
    args.push(...guard.statesIn);
  }
  if (guard.stateNot !== undefined) {
    parts.push("state <> ?");
    args.push(guard.stateNot);
  }
  if (guard.extState !== undefined) {
    if (guard.extState === null) parts.push("ext_state IS NULL");
    else {
      parts.push("ext_state = ?");
      args.push(guard.extState);
    }
  }
  if (guard.extStateNotPending) {
    parts.push("COALESCE(ext_state, '') <> 'pending'");
  }
  return parts.length > 0 ? ` AND ${parts.join(" AND ")}` : "";
}

export class D1ActionsExecStore implements ActionsExecStore {
  private schemaReady: Promise<void> | null = null;

  constructor(private readonly client: D1Client) {}

  private ready(): Promise<void> {
    this.schemaReady ??= (async () => {
      for (const stmt of ACTIONS_EXEC_DDL) {
        await this.client.execute({ sql: stmt, args: [] });
      }
    })();
    return this.schemaReady;
  }

  private async exec(sql: string, ...args: SqlParam[]): Promise<D1Result> {
    await this.ready();
    return this.client.execute({ sql, args });
  }

  async getSession(handle: string): Promise<AeSessionRow | null> {
    const { rows } = await this.exec(`SELECT ${SESSION_COLS} FROM actions_exec_sessions WHERE handle = ?`, handle);
    return rows.length === 0 ? null : readSession(rows[0] as Record<string, unknown>);
  }

  async insertSession(row: AeSessionRow): Promise<void> {
    const cols = SESSION_COLS.split(", ");
    const values: Record<string, unknown> = { ...row };
    await this.exec(
      `INSERT INTO actions_exec_sessions (${SESSION_COLS}) VALUES (${cols.map(() => "?").join(", ")})`,
      ...cols.map((c) => values[c] as SqlParam),
    );
  }

  async updateSessionWhere(handle: string, guard: AeSessionGuard, set: AeSessionSet): Promise<number> {
    const sets: string[] = [];
    const args: SqlParam[] = [];
    for (const [k, v] of Object.entries(set.fields)) {
      sets.push(`${k} = ?`);
      args.push(v as SqlParam);
    }
    if (set.inc) {
      for (const [k, d] of Object.entries(set.inc)) {
        sets.push(`${k} = COALESCE(${k}, 0) + ?`);
        args.push(d as number);
      }
    }
    if (set.coalesce) {
      for (const [k, v] of Object.entries(set.coalesce)) {
        sets.push(`${k} = COALESCE(${k}, ?)`);
        args.push(v as SqlParam);
      }
    }
    const guardArgs: SqlParam[] = [];
    const guardClause = guardSql(guard, guardArgs);
    const res = await this.exec(
      `UPDATE actions_exec_sessions SET ${sets.join(", ")} WHERE handle = ?${guardClause}`,
      ...args,
      handle,
      ...guardArgs,
    );
    return res.affectedRowCount;
  }

  async maxCommandSeq(handle: string): Promise<number> {
    const { rows } = await this.exec(
      "SELECT COALESCE(MAX(seq), 0) AS next_seq FROM actions_exec_commands WHERE handle = ?",
      handle,
    );
    return rows.length === 0 ? 0 : ((rows[0]["next_seq"] as number) ?? 0);
  }

  async insertCommand(row: AeCommandRow): Promise<void> {
    const cols = COMMAND_COLS.split(", ");
    const values: Record<string, unknown> = { ...row };
    await this.exec(
      `INSERT INTO actions_exec_commands (${COMMAND_COLS}) VALUES (${cols.map(() => "?").join(", ")})`,
      ...cols.map((c) => values[c] as SqlParam),
    );
  }

  async listCommands(handle: string): Promise<AeCommandRow[]> {
    const { rows } = await this.exec(
      `SELECT ${COMMAND_COLS} FROM actions_exec_commands WHERE handle = ? ORDER BY seq`,
      handle,
    );
    return rows.map((r) => readCommand(r as Record<string, unknown>));
  }

  async queuedCommands(handle: string, limit: number): Promise<AeCommandRow[]> {
    const { rows } = await this.exec(
      `SELECT ${COMMAND_COLS} FROM actions_exec_commands WHERE handle = ? AND state = 'queued' ORDER BY seq LIMIT ?`,
      handle,
      limit,
    );
    return rows.map((r) => readCommand(r as Record<string, unknown>));
  }

  async updateCommandWhere(cmdId: string, fromStates: string[], set: Partial<AeCommandRow>): Promise<number> {
    const sets: string[] = [];
    const args: SqlParam[] = [];
    for (const [k, v] of Object.entries(set)) {
      sets.push(`${k} = ?`);
      args.push(v as SqlParam);
    }
    const res = await this.exec(
      `UPDATE actions_exec_commands SET ${sets.join(", ")} WHERE cmd_id = ? AND state IN (${fromStates.map(() => "?").join(", ")})`,
      ...args,
      cmdId,
      ...fromStates,
    );
    return res.affectedRowCount;
  }

  async errorQueuedCommands(handle: string, updatedAt: string): Promise<void> {
    await this.exec(
      "UPDATE actions_exec_commands SET state = 'error', updated_at = ? WHERE handle = ? AND state = 'queued'",
      updatedAt,
      handle,
    );
  }

  async insertIo(row: Omit<AeIoRow, "id">): Promise<number> {
    const res = await this.exec(
      "INSERT INTO actions_exec_io (handle, cmd_id, seq, stream, data, created_at) VALUES (?, ?, ?, ?, ?, ?)",
      row.handle,
      row.cmd_id,
      row.seq,
      row.stream,
      row.data,
      row.created_at,
    );
    return res.lastInsertRowId ?? 0;
  }

  async listIo(handle: string, afterId: number, cmdId: string | null, limit: number): Promise<AeIoRow[]> {
    const { rows } =
      cmdId !== null
        ? await this.exec(
            `SELECT ${IO_COLS} FROM actions_exec_io WHERE handle = ? AND cmd_id = ? AND id > ? ORDER BY id LIMIT ?`,
            handle,
            cmdId,
            afterId,
            limit,
          )
        : await this.exec(
            `SELECT ${IO_COLS} FROM actions_exec_io WHERE handle = ? AND id > ? ORDER BY id LIMIT ?`,
            handle,
            afterId,
            limit,
          );
    return rows.map((r) => readIo(r as Record<string, unknown>));
  }
}

/** Open the D1 actions-exec store over a Worker D1 binding. */
export function openD1ActionsExecStore(db: D1DatabaseLike): D1ActionsExecStore {
  return new D1ActionsExecStore(new D1DatabaseClient(db));
}
