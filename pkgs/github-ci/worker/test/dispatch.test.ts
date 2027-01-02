// Tests for the #32397 sync-queue dispatcher (src/dispatch.ts).
// Oracles:
//   - #32234 / REPLICATION-OBSERVABILITY.md rollout step 6 + P1-9: queued
//     syncs dispatch unattended to github-backup-rehost-sync.yml
//     with incremental=true (M3 conjunctive delta selection live on
//     git.security.cab) and reconcile to synced only on a
//     completed+success run for the dispatched generation.
//   - sync_queue.ts transitions + P0-6 bounded dead_letter auto-recovery:
//     failure goes through nextSyncStateOnFailure (bounded backoff,
//     dead_letter at max_attempts); success is markSyncSuccessStmt (a
//     generation that advanced mid-run returns to pending, not synced);
//     dead_letter rows auto-probe once every 6 hours anchored on
//     last_dispatched_at (immune to push webhooks bumping updated_at).
// The Turso/D1 store is an in-memory fake behind the D1GW pipeline
// shape; GitHub is a fetch stub keyed by URL. No network.

import { describe, expect, it, beforeAll } from "vitest";
import { configureTursoGateway, type D1Gateway, type TursoArg } from "../src/turso";
import {
  DEAD_LETTER_RECOVERY_COOLDOWN_MS,
  isDeadLetterRecoveryDue,
  runSyncDispatch,
  parseGitHubAppConfig,
  REHOST_SYNC_WORKFLOW_FILE,
  type SyncDispatchEnv,
} from "../src/dispatch";

const NOW = new Date("2026-12-26T12:00:00.000Z");
const NOW_ISO = "2026-12-26T12:00:00Z";

interface QRow {
  repo: string;
  generation_seq: number;
  dirty_refs_json: string;
  status: string;
  attempts: number;
  max_attempts: number;
  next_retry_at: string | null;
  last_error: string | null;
  last_dispatched_at: string | null;
  last_synced_at: string | null;
  source_provenance: string | null;
  updated_at: string;
}
interface DRow {
  repo: string;
  generation_seq: number;
  dispatched_at: string;
  run_id: number | null;
  updated_at: string;
}

const t = (v: string | null): TursoArg => (v === null ? { type: "null" } : { type: "text", value: v });
const i = (v: number | null): TursoArg => (v === null ? { type: "null" } : { type: "integer", value: String(v) });

class FakeQueueDb {
  queue = new Map<string, QRow>();
  dispatch = new Map<string, DRow>();

  seedQueue(row: Partial<QRow> & { repo: string }): void {
    this.queue.set(row.repo, {
      generation_seq: 1,
      dirty_refs_json: '["*"]',
      status: "pending",
      attempts: 0,
      max_attempts: 5,
      next_retry_at: null,
      last_error: null,
      last_dispatched_at: null,
      last_synced_at: null,
      source_provenance: "webhook:push",
      updated_at: NOW_ISO,
      ...row,
    });
  }

  async pipeline(_db: string, body: unknown): Promise<{ results: unknown[] }> {
    const requests = (body as { requests: { type: string; stmt?: { sql: string; args?: TursoArg[] } }[] }).requests;
    const results: unknown[] = [];
    for (const req of requests) {
      if (req.type === "close" || !req.stmt) {
        results.push({ type: "success" });
        continue;
      }
      results.push({ type: "success", response: { result: { rows: this.apply(req.stmt.sql, req.stmt.args ?? []) } } });
    }
    return { results };
  }

  private apply(sql: string, args: TursoArg[]): TursoArg[][] {
    const argText = (idx: number): string | null => {
      const a = args[idx];
      return !a || a.type === "null" ? null : "value" in a ? String(a.value) : null;
    };
    const argInt = (idx: number): number | null => {
      const v = argText(idx);
      return v === null ? null : Number(v);
    };
    if (sql.startsWith("CREATE TABLE") || sql.startsWith("CREATE INDEX")) return [];
    if (sql.startsWith("DELETE FROM github_rehost_sync_dispatch")) {
      this.dispatch.delete(argText(0) ?? "");
      return [];
    }
    if (sql.startsWith("SELECT") && sql.includes("FROM github_rehost_sync_queue")) {
      return [...this.queue.values()]
        .sort((a, b) => a.repo.localeCompare(b.repo))
        .map((r) => [
          t(r.repo),
          i(r.generation_seq),
          t(r.dirty_refs_json),
          t(r.status),
          i(r.attempts),
          i(r.max_attempts),
          t(r.next_retry_at),
          t(r.last_error),
          t(r.last_dispatched_at),
          t(r.last_synced_at),
          t(r.source_provenance),
          t(r.updated_at),
        ]);
    }
    if (sql.startsWith("SELECT") && sql.includes("FROM github_rehost_sync_dispatch")) {
      return [...this.dispatch.values()]
        .sort((a, b) => a.repo.localeCompare(b.repo))
        .map((r) => [t(r.repo), i(r.generation_seq), t(r.dispatched_at), i(r.run_id)]);
    }
    if (sql.includes("status = 'running'")) {
      const row = this.queue.get(argText(2) ?? "");
      if (row) {
        row.status = "running";
        row.last_dispatched_at = argText(0);
        row.updated_at = argText(1) ?? row.updated_at;
      }
      return [];
    }
    if (sql.includes("SET status = ?, attempts = ?")) {
      const row = this.queue.get(argText(5) ?? "");
      if (row) {
        row.status = argText(0) ?? row.status;
        row.attempts = argInt(1) ?? row.attempts;
        row.next_retry_at = argText(2);
        row.last_error = argText(3);
        row.updated_at = argText(4) ?? row.updated_at;
      }
      return [];
    }
    if (sql.includes("UPDATE github_rehost_sync_queue SET last_dispatched_at = ?")) {
      const row = this.queue.get(argText(1) ?? "");
      if (row) {
        row.last_dispatched_at = argText(0);
      }
      return [];
    }
    if (sql.includes("last_synced_at = ?")) {
      const gen = argInt(0) ?? 0;
      const row = this.queue.get(argText(4) ?? "");
      if (row) {
        row.status = row.generation_seq > gen ? "pending" : "synced";
        if (row.generation_seq <= gen) row.dirty_refs_json = "[]";
        row.attempts = 0;
        row.next_retry_at = null;
        row.last_error = null;
        row.last_synced_at = argText(2);
        row.updated_at = argText(3) ?? row.updated_at;
      }
      return [];
    }
    if (sql.startsWith("INSERT INTO github_rehost_sync_dispatch")) {
      const repo = argText(0) ?? "";
      this.dispatch.set(repo, {
        repo,
        generation_seq: argInt(1) ?? 0,
        dispatched_at: argText(2) ?? "",
        run_id: argInt(3),
        updated_at: argText(4) ?? "",
      });
      return [];
    }
    if (sql.startsWith("UPDATE github_rehost_sync_dispatch")) {
      const rec = this.dispatch.get(argText(2) ?? "");
      if (rec) {
        rec.run_id = argInt(0);
        rec.updated_at = argText(1) ?? rec.updated_at;
      }
      return [];
    }
    throw new Error(`FakeQueueDb: unhandled SQL: ${sql.slice(0, 120)}`);
  }
}

interface GhCall {
  method: string;
  url: string;
  body: string;
  userAgent: string | null;
}

function makeGitHubStub(opts: {
  dispatchStatus?: number;
  runs?: { id: number; status: string; conclusion: string | null; created_at: string }[];
  runsById?: Map<number, { status: string; conclusion: string | null; created_at: string }>;
}) {
  const calls: GhCall[] = [];
  const fetchFn = async (url: string, init?: RequestInit): Promise<Response> => {
    const method = init?.method ?? "GET";
    const body = typeof init?.body === "string" ? init.body : "";
    calls.push({ method, url, body, userAgent: new Headers(init?.headers).get("user-agent") });
    const tokenMatch = /\/app\/installations\/(\d+)\/access_tokens$/.exec(url);
    if (tokenMatch) {
      return new Response(
        JSON.stringify({ token: `tok-${tokenMatch[1]}`, expires_at: new Date(NOW.getTime() + 3600_000).toISOString() }),
        { status: 201, headers: { "content-type": "application/json" } },
      );
    }
    const instMatch = /\/app\/installations\/(\d+)$/.exec(url);
    if (instMatch) {
      const login = instMatch[1] === "111" ? "developing-today" : "developing-today-forks";
      return new Response(JSON.stringify({ id: Number(instMatch[1]), account: { login } }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    if (url.endsWith(`/actions/workflows/${REHOST_SYNC_WORKFLOW_FILE}/dispatches`)) {
      return new Response(null, { status: opts.dispatchStatus ?? 204 });
    }
    if (url.includes(`/actions/workflows/${REHOST_SYNC_WORKFLOW_FILE}/runs?`)) {
      return new Response(JSON.stringify({ workflow_runs: opts.runs ?? [] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    const runMatch = /\/actions\/runs\/(\d+)$/.exec(url);
    if (runMatch) {
      const run = opts.runsById?.get(Number(runMatch[1]));
      if (!run) return new Response(JSON.stringify({ message: "Not Found" }), { status: 404 });
      return new Response(JSON.stringify({ id: Number(runMatch[1]), ...run }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    throw new Error(`GitHub stub: unhandled ${method} ${url}`);
  };
  return { fetchFn, calls };
}

let appPkcs8B64Url = "";

beforeAll(async () => {
  const pair = (await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  )) as CryptoKeyPair;
  const der = new Uint8Array((await crypto.subtle.exportKey("pkcs8", pair.privateKey)) as ArrayBuffer);
  let bin = "";
  for (const b of der) bin += String.fromCharCode(b);
  appPkcs8B64Url = btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
});

function makeEnv(db: FakeQueueDb, withApp = true): SyncDispatchEnv {
  configureTursoGateway(db as unknown as D1Gateway);
  return {
    TURSO_QUEUE_URL: "d1gw://fleet-queue",
    TURSO_QUEUE_TOKEN: "test-token",
    ...(withApp
      ? {
          GITHUB_APP_ID: "5612056",
          GITHUB_APP_PRIVATE_KEY_PKCS8: appPkcs8B64Url,
          GITHUB_APP_INSTALLATION_IDS: "111,222",
        }
      : {}),
  };
}

describe("sync-queue dispatcher (#32397)", () => {
  it("no-ops when the GitHub App is not configured", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({ repo: "developing-today/code" });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db, false), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.configured).toBe(false);
    expect(gh.calls).toHaveLength(0);
    expect(db.queue.get("developing-today/code")?.status).toBe("pending");
    expect(parseGitHubAppConfig(makeEnv(db, false))).toBeNull();
  });

  it("dispatches a due pending row with the pilot-proven inputs and marks it running", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({ repo: "developing-today/code", generation_seq: 7 });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary).toMatchObject({ configured: true, dispatched: 1, failed: 0 });
    const dispatch = gh.calls.find((c) => c.url.endsWith("/dispatches"));
    expect(dispatch).toBeDefined();
    const sent = JSON.parse(dispatch!.body) as { ref: string; inputs: Record<string, string> };
    expect(sent.ref).toBe("main");
    expect(sent.inputs).toEqual({
      repo: "developing-today/code",
      incremental: "true",
      include_pull_refs: "true",
      reason: "dispatcher:gen-7",
    });
    const row = db.queue.get("developing-today/code");
    expect(row?.status).toBe("running");
    expect(row?.last_dispatched_at).toBe(NOW_ISO);
    expect(db.dispatch.get("developing-today/code")).toMatchObject({ generation_seq: 7, run_id: null });
    // GitHub 403s UA-less requests (proven live on #32398): every
    // call the dispatcher made must carry the User-Agent.
    expect(gh.calls.length).toBeGreaterThan(0);
    expect(gh.calls.every((c) => c.userAgent === "github-ci-dispatcher")).toBe(true);
  });

  it("never dispatches repos outside the rehost workflow allowlist", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({ repo: "dezren39/nix" });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.dispatched).toBe(0);
    expect(gh.calls.some((c) => c.url.endsWith("/dispatches"))).toBe(false);
    expect(db.queue.get("dezren39/nix")?.status).toBe("pending");
  });

  it("respects retry backoff: a retry row dispatches only once next_retry_at passes", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/fleet",
      status: "retry",
      attempts: 1,
      next_retry_at: "2026-12-26T12:10:00Z",
    });
    db.seedQueue({
      repo: "developing-today-forks/opencode",
      status: "retry",
      attempts: 1,
      next_retry_at: "2026-12-26T11:50:00Z",
    });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.dispatched).toBe(1);
    const dispatchedRepos = gh.calls
      .filter((c) => c.url.endsWith("/dispatches"))
      .map((c) => (JSON.parse(c.body) as { inputs: { repo: string } }).inputs.repo);
    expect(dispatchedRepos).toEqual(["developing-today-forks/opencode"]);
    expect(db.queue.get("developing-today/fleet")?.status).toBe("retry");
  });

  it("a refused dispatch (HTTP 422) fails the row through the backoff transition", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({ repo: "developing-today/code", generation_seq: 3 });
    const gh = makeGitHubStub({ dispatchStatus: 422 });
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.failed).toBe(1);
    const row = db.queue.get("developing-today/code");
    expect(row?.status).toBe("retry");
    expect(row?.attempts).toBe(1);
    expect(row?.next_retry_at).toBe("2026-12-26T12:00:30Z");
    expect(row?.last_error).toContain("422");
    expect(db.dispatch.has("developing-today/code")).toBe(false);
  });

  it("reconciles a running row to synced when its run completes successfully", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 7,
      status: "running",
      last_dispatched_at: "2026-12-26T11:55:00Z",
    });
    db.dispatch.set("developing-today/code", {
      repo: "developing-today/code",
      generation_seq: 7,
      dispatched_at: "2026-12-26T11:55:00Z",
      run_id: null,
      updated_at: "2026-12-26T11:55:00Z",
    });
    const gh = makeGitHubStub({
      runs: [{ id: 9001, status: "completed", conclusion: "success", created_at: "2026-12-26T11:55:20Z" }],
    });
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.reconciledSynced).toBe(1);
    const row = db.queue.get("developing-today/code");
    expect(row?.status).toBe("synced");
    expect(row?.last_synced_at).toBe(NOW_ISO);
    expect(db.dispatch.has("developing-today/code")).toBe(false);
  });

  it("a generation that advanced mid-run returns to pending, not synced", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 9,
      status: "running",
      last_dispatched_at: "2026-12-26T11:55:00Z",
    });
    db.dispatch.set("developing-today/code", {
      repo: "developing-today/code",
      generation_seq: 7,
      dispatched_at: "2026-12-26T11:55:00Z",
      run_id: 9002,
      updated_at: "2026-12-26T11:55:00Z",
    });
    const gh = makeGitHubStub({
      runsById: new Map([[9002, { status: "completed", conclusion: "success", created_at: "2026-12-26T11:55:20Z" }]]),
    });
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.reconciledSynced).toBe(1);
    expect(db.queue.get("developing-today/code")?.status).toBe("pending");
    expect(db.queue.get("developing-today/code")?.last_synced_at).toBe(NOW_ISO);
  });

  it("a failed run fails the row with backoff; a missing run past the grace fails it too", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 4,
      status: "running",
      attempts: 1,
      last_dispatched_at: "2026-12-26T11:30:00Z",
    });
    db.dispatch.set("developing-today/code", {
      repo: "developing-today/code",
      generation_seq: 4,
      dispatched_at: "2026-12-26T11:30:00Z",
      run_id: 9003,
      updated_at: "2026-12-26T11:30:00Z",
    });
    db.seedQueue({
      repo: "developing-today/fleet",
      generation_seq: 2,
      status: "running",
      attempts: 0,
      last_dispatched_at: "2026-12-26T11:40:00Z",
    });
    db.dispatch.set("developing-today/fleet", {
      repo: "developing-today/fleet",
      generation_seq: 2,
      dispatched_at: "2026-12-26T11:40:00Z",
      run_id: null,
      updated_at: "2026-12-26T11:40:00Z",
    });
    const gh = makeGitHubStub({
      runs: [],
      runsById: new Map([[9003, { status: "completed", conclusion: "failure", created_at: "2026-12-26T11:30:30Z" }]]),
    });
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.failed).toBe(2);
    const code = db.queue.get("developing-today/code");
    expect(code?.status).toBe("retry");
    expect(code?.attempts).toBe(2);
    expect(code?.last_error).toContain("conclusion failure");
    const fleet = db.queue.get("developing-today/fleet");
    expect(fleet?.status).toBe("retry");
    expect(fleet?.last_error).toContain("no workflow run appeared");
    expect(db.dispatch.size).toBe(0);
  });

  it("a run still in progress inside the timeout leaves the row running (waiting)", async () => {
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 5,
      status: "running",
      last_dispatched_at: "2026-12-26T11:50:00Z",
    });
    db.dispatch.set("developing-today/code", {
      repo: "developing-today/code",
      generation_seq: 5,
      dispatched_at: "2026-12-26T11:50:00Z",
      run_id: 9004,
      updated_at: "2026-12-26T11:50:00Z",
    });
    const gh = makeGitHubStub({
      runsById: new Map([[9004, { status: "in_progress", conclusion: null, created_at: "2026-12-26T11:50:30Z" }]]),
    });
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary.waiting).toBe(1);
    expect(db.queue.get("developing-today/code")?.status).toBe("running");
    expect(db.dispatch.get("developing-today/code")?.run_id).toBe(9004);
  });

  it("skips a dead_letter row whose 6-hour recovery cooldown has not elapsed", async () => {
    // Oracle: P0-6 bounded dead_letter auto-recovery — a dead_letter row with
    // last_dispatched_at less than DEAD_LETTER_RECOVERY_COOLDOWN_MS (6h) ago
    // must be skipped (revivedDeadLetter === 0, dispatched === 0).
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 42,
      status: "dead_letter",
      attempts: 5,
      max_attempts: 5,
      last_dispatched_at: new Date(NOW.getTime() - DEAD_LETTER_RECOVERY_COOLDOWN_MS + 60_000).toISOString(),
      updated_at: NOW_ISO,
    });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary).toMatchObject({ configured: true, dispatched: 0, revivedDeadLetter: 0, skipped: 1 });
    expect(gh.calls.some((c) => c.url.endsWith("/dispatches"))).toBe(false);
    expect(db.queue.get("developing-today/code")?.status).toBe("dead_letter");
  });

  it("dispatches a dead_letter row past 6h cooldown even when push webhooks recently bumped updated_at", async () => {
    // Oracle: P0-6 webhook-starvation invariant — enqueueRehostSyncStmt() bumps
    // updated_at on every push webhook while preserving dead_letter; anchoring
    // recovery on last_dispatched_at ensures busy repos like developing-today/code
    // still auto-probe after 6h with incremental="true" and dead-letter-recovery reason.
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 99,
      status: "dead_letter",
      attempts: 5,
      max_attempts: 5,
      last_dispatched_at: new Date(NOW.getTime() - DEAD_LETTER_RECOVERY_COOLDOWN_MS).toISOString(),
      // Simulates a push webhook arriving 30 seconds before this cron tick.
      updated_at: new Date(NOW.getTime() - 30_000).toISOString(),
    });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary).toMatchObject({ configured: true, dispatched: 1, revivedDeadLetter: 1, failed: 0 });
    const dispatch = gh.calls.find((c) => c.url.endsWith("/dispatches"));
    expect(dispatch).toBeDefined();
    const sent = JSON.parse(dispatch!.body) as { ref: string; inputs: Record<string, string> };
    expect(sent.inputs).toEqual({
      repo: "developing-today/code",
      incremental: "true",
      include_pull_refs: "true",
      reason: "dispatcher:dead-letter-recovery:gen-99",
    });
    const row = db.queue.get("developing-today/code");
    expect(row?.status).toBe("running");
    expect(row?.last_dispatched_at).toBe(NOW_ISO);
  });

  it("returns a failed dead_letter recovery probe immediately to dead_letter with refreshed cooldown", async () => {
    // Oracle: P0-6 self-bounding failure semantics — whether a recovery probe
    // fails at dispatch time (HTTP 500) or during workflow reconciliation, the
    // row returns directly to dead_letter with last_dispatched_at stamped to now
    // so the next 5-minute cron tick does NOT thrash-retry it.
    const db = new FakeQueueDb();
    const sevenHoursAgo = new Date(NOW.getTime() - 7 * 3600_000).toISOString();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 12,
      status: "dead_letter",
      attempts: 5,
      max_attempts: 5,
      last_dispatched_at: sevenHoursAgo,
      updated_at: NOW_ISO,
    });
    const ghRefused = makeGitHubStub({ dispatchStatus: 500 });
    const first = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: ghRefused.fetchFn });
    expect(first).toMatchObject({ dispatched: 0, revivedDeadLetter: 0, failed: 1 });
    const afterRefusal = db.queue.get("developing-today/code");
    expect(afterRefusal?.status).toBe("dead_letter");
    expect(afterRefusal?.last_dispatched_at).toBe(NOW_ISO);
    expect(afterRefusal?.attempts).toBe(6);

    // Next 5-minute cron tick must skip it (cooldown refreshed).
    const fiveMinLater = new Date(NOW.getTime() + 5 * 60_000);
    const ghNext = makeGitHubStub({});
    const second = await runSyncDispatch(makeEnv(db), { now: fiveMinLater, fetchFn: ghNext.fetchFn });
    expect(second).toMatchObject({ dispatched: 0, revivedDeadLetter: 0, skipped: 1 });
    expect(ghNext.calls.some((c) => c.url.endsWith("/dispatches"))).toBe(false);

    // Also verify run-level failure after a dispatched recovery probe refreshes cooldown.
    const sevenHoursAfter = new Date(NOW.getTime() + 7 * 3600_000);
    const ghDispatchOk = makeGitHubStub({});
    const third = await runSyncDispatch(makeEnv(db), { now: sevenHoursAfter, fetchFn: ghDispatchOk.fetchFn });
    expect(third).toMatchObject({ dispatched: 1, revivedDeadLetter: 1 });
    const runFailTime = new Date(sevenHoursAfter.getTime() + 10 * 60_000);
    const ghRunFailed = makeGitHubStub({
      runs: [
        {
          id: 9500,
          status: "completed",
          conclusion: "failure",
          created_at: new Date(sevenHoursAfter.getTime() + 15_000).toISOString(),
        },
      ],
    });
    const fourth = await runSyncDispatch(makeEnv(db), { now: runFailTime, fetchFn: ghRunFailed.fetchFn });
    expect(fourth).toMatchObject({ failed: 1 });
    expect(db.queue.get("developing-today/code")?.status).toBe("dead_letter");
    expect(db.queue.get("developing-today/code")?.last_dispatched_at).toBe("2026-12-26T19:10:00Z");

    const fiveMinAfterFail = new Date(runFailTime.getTime() + 5 * 60_000);
    const ghPostFail = makeGitHubStub({});
    const fifth = await runSyncDispatch(makeEnv(db), { now: fiveMinAfterFail, fetchFn: ghPostFail.fetchFn });
    expect(fifth).toMatchObject({ dispatched: 0, revivedDeadLetter: 0, skipped: 1 });
  });

  it("clears dead_letter and resets attempts to 0 when a recovery probe succeeds", async () => {
    // Oracle: sync_queue.ts markSyncSuccessStmt contract — a completed+success
    // recovery probe clears dead_letter, resets attempts to 0 and last_error to
    // null, and transitions to synced (when generation matches).
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      generation_seq: 15,
      status: "dead_letter",
      attempts: 5,
      max_attempts: 5,
      last_error: "prior Cloudflare 1010",
      last_dispatched_at: new Date(NOW.getTime() - 8 * 3600_000).toISOString(),
      updated_at: NOW_ISO,
    });
    const ghDispatch = makeGitHubStub({});
    const dispatched = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: ghDispatch.fetchFn });
    expect(dispatched).toMatchObject({ dispatched: 1, revivedDeadLetter: 1 });

    const reconcileTime = new Date(NOW.getTime() + 10 * 60_000);
    const ghSuccess = makeGitHubStub({
      runs: [
        {
          id: 9600,
          status: "completed",
          conclusion: "success",
          created_at: new Date(NOW.getTime() + 20_000).toISOString(),
        },
      ],
    });
    const reconciled = await runSyncDispatch(makeEnv(db), { now: reconcileTime, fetchFn: ghSuccess.fetchFn });
    expect(reconciled).toMatchObject({ reconciledSynced: 1, failed: 0 });
    const row = db.queue.get("developing-today/code");
    expect(row?.status).toBe("synced");
    expect(row?.attempts).toBe(0);
    expect(row?.last_error).toBeNull();
    expect(row?.dirty_refs_json).toBe("[]");
    expect(db.dispatch.has("developing-today/code")).toBe(false);
  });

  it("fails safe on malformed, missing, or future dead_letter timestamps without thrashing", async () => {
    // Oracle: P0-6 fail-safe timestamp handling — malformed/NaN/empty or future
    // anchor timestamps must never trigger recovery dispatches.
    const db = new FakeQueueDb();
    db.seedQueue({
      repo: "developing-today/code",
      status: "dead_letter",
      attempts: 5,
      last_dispatched_at: "not-a-timestamp",
      updated_at: "2020-01-01T00:00:00Z",
    });
    db.seedQueue({
      repo: "developing-today/fleet",
      status: "dead_letter",
      attempts: 5,
      last_dispatched_at: null,
      updated_at: "",
    });
    db.seedQueue({
      repo: "developing-today-forks/opencode",
      status: "dead_letter",
      attempts: 5,
      last_dispatched_at: new Date(NOW.getTime() + 3600_000).toISOString(),
      updated_at: NOW_ISO,
    });
    const gh = makeGitHubStub({});
    const summary = await runSyncDispatch(makeEnv(db), { now: NOW, fetchFn: gh.fetchFn });
    expect(summary).toMatchObject({ dispatched: 0, revivedDeadLetter: 0, skipped: 3 });
    expect(gh.calls.some((c) => c.url.endsWith("/dispatches"))).toBe(false);
    expect(
      isDeadLetterRecoveryDue(
        {
          repo: "developing-today/code",
          generation_seq: 1,
          dirty_refs: ["*"],
          status: "dead_letter",
          attempts: 5,
          max_attempts: 5,
          next_retry_at: null,
          last_error: null,
          last_dispatched_at: "not-a-date",
          last_synced_at: null,
          source_provenance: null,
          updated_at: "2020-01-01T00:00:00Z",
        },
        NOW.getTime(),
      ),
    ).toBe(false);
  });
});
