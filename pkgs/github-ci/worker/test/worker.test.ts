import { createExecutionContext, env, waitOnExecutionContext } from "cloudflare:test";
import { readFileSync } from "node:fs";
import { fetchMock } from "./fetch-mock";
import { describe, expect, it, beforeAll, afterEach, vi } from "vitest";
import worker from "../src/index";

const SECRET = "test-webhook-secret";
const PLATFORM = "https://fleet-platform-dezren39.aws-us-east-1.turso.io";
const QUEUE = "https://fleet-queue-dezren39.aws-us-east-1.turso.io";

async function sign(body: string, secret = SECRET): Promise<string> {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(body));
  return "sha256=" + [...new Uint8Array(sig)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function tursoOk() {
  return JSON.stringify({
    results: [{ type: "success", response: { type: "execute", result: { rows: [] } } }, { type: "success" }],
  });
}

async function post(
  body: string,
  event: string,
  sig?: string,
  webhookSecret: string | null = SECRET,
): Promise<Response> {
  const req = new Request("https://github-ci.test/", {
    method: "POST",
    headers: {
      "x-github-event": event,
      ...(sig ? { "x-hub-signature-256": sig } : {}),
    },
    body,
  });
  const ctx = createExecutionContext();
  const workerEnv = { ...env } as unknown as Record<string, unknown>;
  if (webhookSecret === null) {
    delete workerEnv.GITHUB_WEBHOOK_SECRET;
  } else {
    workerEnv.GITHUB_WEBHOOK_SECRET = webhookSecret;
  }
  const res = await worker.fetch(req, workerEnv as unknown as Parameters<typeof worker.fetch>[1]);
  await waitOnExecutionContext(ctx);
  return res;
}

const runPayload = JSON.stringify({
  action: "completed",
  workflow_run: {
    id: 999,
    run_attempt: 1,
    name: "CI",
    workflow_id: 5,
    head_branch: "main",
    head_sha: "deadbeef",
    status: "completed",
    conclusion: "success",
    actor: { login: "dezren39" },
    html_url: "https://example.invalid/run/999",
    run_started_at: "2026-11-07T10:00:00Z",
    updated_at: "2026-11-07T10:01:00Z",
  },
  repository: { full_name: "developing-today/code" },
});

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
});
afterEach(() => {
  vi.restoreAllMocks();
  fetchMock.assertNoPendingInterceptors();
});

describe("github-ci worker", () => {
  it.each([
    ["unset", null],
    ["empty", ""],
  ])("rejects unsigned webhooks when the secret is %s and logs the configuration error", async (_name, secret) => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const res = await post(runPayload, "workflow_run", undefined, secret);

    expect(res.status).toBe(503);
    expect(await res.text()).toBe("webhook secret not configured");
    expect(log).toHaveBeenCalledWith("github-ci worker rejected webhook: GITHUB_WEBHOOK_SECRET is not configured");
    log.mockRestore();
  });

  it.each([
    ["unset", null],
    ["empty", ""],
  ])("rejects ping when the secret is %s", async (_name, secret) => {
    const res = await post("{}", "ping", undefined, secret);
    expect(res.status).toBe(503);
    expect(await res.text()).toBe("webhook secret not configured");
  });

  it("rejects a signature made with the wrong secret", async () => {
    const res = await post(runPayload, "workflow_run", await sign(runPayload, "wrong-secret"));
    expect(res.status).toBe(401);
  });

  it("rejects a bad signature with 401", async () => {
    const res = await post(runPayload, "workflow_run", "sha256=00");
    expect(res.status).toBe(401);
  });

  it("refuses an oversized unsigned body with 413 before reading it all (#11335)", async () => {
    const chunk = new Uint8Array(1024 * 1024);
    let pulled = 0;
    const body = new ReadableStream<Uint8Array>(
      {
        pull(c) {
          if (pulled >= 30 * chunk.byteLength) return c.close();
          pulled += chunk.byteLength;
          c.enqueue(chunk);
        },
      },
      { highWaterMark: 0 },
    );
    const req = new Request("https://github-ci.test/", {
      method: "POST",
      headers: { "x-github-event": "workflow_run", "x-hub-signature-256": "sha256=00" },
      body,
    });
    const res = await worker.fetch(req, env as unknown as Parameters<typeof worker.fetch>[1]);
    expect(res.status).toBe(413);
    expect(pulled).toBeLessThan(30 * chunk.byteLength);
  });

  it("rejects a signed null body with 400 for workflow_run (#6946)", async () => {
    const body = "null";
    const res = await post(body, "workflow_run", await sign(body));
    expect(res.status).toBe(400);
  });

  it("rejects a signed null body with 400 for push (#6946)", async () => {
    const body = "null";
    const res = await post(body, "push", await sign(body));
    expect(res.status).toBe(400);
  });

  it("rejects a signed array body with 400 (#6946)", async () => {
    const body = "[]";
    const res = await post(body, "workflow_run", await sign(body));
    expect(res.status).toBe(400);
  });

  it("rejects a signed scalar body with 400 (#6946)", async () => {
    const body = '"hello"';
    const res = await post(body, "push", await sign(body));
    expect(res.status).toBe(400);
  });

  it("answers ping", async () => {
    const body = JSON.stringify({ zen: "ok" });
    const res = await post(body, "ping", await sign(body));
    expect(res.status).toBe(200);
    expect(await res.text()).toBe("pong");
  });

  it("stores a completed workflow_run into ci_events via INSERT OR IGNORE, id unset", async () => {
    let sqlSeen = "";
    fetchMock
      .get(PLATFORM)
      .intercept({ path: "/v2/pipeline", method: "POST" })
      .reply(200, (opts) => {
        sqlSeen = String(opts.body);
        return tursoOk();
      });
    const res = await post(runPayload, "workflow_run", await sign(runPayload));
    expect(res.status).toBe(200);
    expect(sqlSeen).toContain("INSERT OR IGNORE INTO ci_events");
    expect(sqlSeen).not.toContain("INSERT OR IGNORE INTO ci_events (id");
    expect(sqlSeen).toContain("github:developing-today/code:999:1:completed");
  });

  it("fails the delivery (500) when Turso answers a results-less 200 for the ci_events insert (#6949)", async () => {
    fetchMock.get(PLATFORM).intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, "{}");
    const res = await post(runPayload, "workflow_run", await sign(runPayload));
    expect(res.status).toBe(500);
    expect(await res.text()).toContain("turso pipeline failed: malformed response");
  });

  it("skips non-completed runs without touching Turso", async () => {
    const p = JSON.stringify({
      action: "requested",
      workflow_run: { id: 1, conclusion: null },
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "workflow_run", await sign(p));
    expect(res.status).toBe(200);
    expect((await res.json()) as { skipped?: string }).toMatchObject({
      skipped: "not_completed",
    });
  });

  it("ignores unknown events with 202", async () => {
    const p = JSON.stringify({
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "star", await sign(p));
    expect(res.status).toBe(202);
  });

  it("push on a fleet repo advances the snapshot and appends a sink event", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // snapshot read (1 pipeline) + upsert (1) + event insert (1)
    for (let i = 0; i < 3; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoOk();
      });
    }
    const p = JSON.stringify({
      ref: "refs/heads/main",
      after: "cafe1234",
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "push", await sign(p));
    expect(res.status).toBe(200);
    const all = seen.join("\n");
    expect(all).toContain("agent_repo_snapshots");
    expect(all).toContain("INSERT INTO events");
    expect(all).toContain("github-webhook");
  });

  it("issues on a fleet repo upserts the #8580 mirror row", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // sink event insert (1) + watermark (1) + mirror DDL batch (1)
    // + mirror column probe (1) + stored-row read for the Q7
    // history diff (1) + mirror writes batch (1) + C2-S1 derived
    // issue_new row (1) + drain count-leg reads — cursor (1) +
    // depth (1); the depth read answers no rows (0), below the
    // count threshold, so no drain-due write follows.
    for (let i = 0; i < 9; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoOk();
      });
    }
    const p = JSON.stringify({
      action: "opened",
      issue: {
        number: 8580,
        title: "Fleet unification slice 2",
        body: "mirror everything",
        state: "open",
        labels: [{ name: "task/small-fix" }],
        assignees: [],
        comments: 0,
        user: { login: "dezren39" },
        html_url: "https://example.invalid/issues/8580",
        created_at: "2026-11-11T01:00:00Z",
        updated_at: "2026-11-11T01:00:00Z",
      },
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "issues", await sign(p));
    expect(res.status).toBe(200);
    const all = seen.join("\n");
    expect(all).toContain("INSERT INTO github_mirror_issues");
    expect(all).toContain("INSERT INTO github_mirror_meta");
    expect(all).toContain("Fleet unification slice 2");
  });

  it("issue_comment refreshes the mirror comments count and agent-note pointer", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // sink event insert (1) + watermark (1) + mirror DDL batch (1)
    // + mirror column probe (1) + stored-row read for the Q7
    // history diff (1) + mirror writes batch (1)
    for (let i = 0; i < 6; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoOk();
      });
    }
    const p = JSON.stringify({
      action: "created",
      issue: { number: 8580, comments: 7 },
      comment: {
        id: 31337,
        html_url: "https://example.invalid/issues/8580#c31337",
        body: "🤖 **Agent note** · checkpoint\n<!-- agent-note:v1 agent=repo-worker-code -->",
      },
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "issue_comment", await sign(p));
    expect(res.status).toBe(200);
    const all = seen.join("\n");
    expect(all).toContain("UPDATE github_mirror_issues SET");
    expect(all).toContain("31337");
  });

  it("sub_issues on a fleet repo moves the mirror parent projection (#14170 Q7)", async () => {
    const seen: string[] = [];
    const queueMock = fetchMock.get(QUEUE);
    // sink event insert (1) + watermark (1) + mirror DDL batch (1)
    // + mirror column probe (1) + stored-row read (1) + mirror
    // writes batch (1)
    for (let i = 0; i < 6; i++) {
      queueMock.intercept({ path: "/v2/pipeline", method: "POST" }).reply(200, (opts) => {
        seen.push(String(opts.body));
        return tursoOk();
      });
    }
    const p = JSON.stringify({
      action: "parent_issue_added",
      sub_issue: { number: 8581, updated_at: "2026-11-11T03:00:00Z" },
      parent_issue: { number: 8580 },
      repository: { full_name: "developing-today/code" },
    });
    const res = await post(p, "sub_issues", await sign(p));
    expect(res.status).toBe(200);
    const all = seen.join("\n");
    // The mock answers every read with no rows, so the child is a
    // first sight: seeded minimal with its parent projection.
    expect(all).toContain("parent_number");
    expect(all).toContain("INSERT INTO github_mirror_meta");
  });
});

describe("GET /version (#15793)", () => {
  // Oracle: the edge probe (pm-stack/console/edge/src/worker-checks.ts
  // commitOf) reads the `version` field, and #15793 criterion 1 requires
  // each in-service Worker to name its deployed commit there,
  // unauthenticated.
  async function getVersion(extraEnv: Record<string, unknown> = {}): Promise<Response> {
    const req = new Request("https://github-ci.test/version", { method: "GET" });
    const ctx = createExecutionContext();
    const workerEnv = { ...env, ...extraEnv } as unknown as Parameters<typeof worker.fetch>[1];
    const res = await worker.fetch(req, workerEnv);
    await waitOnExecutionContext(ctx);
    return res;
  }

  it("answers unauthenticated with the deployed commit", async () => {
    const res = await getVersion({ VERSION: "abc123def456" });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ ok: true, service: "github-ci", version: "abc123def456" });
  });

  it("names no commit when the deploy did not stamp one", async () => {
    const res = await getVersion();
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ ok: true, service: "github-ci", version: "unknown" });
  });
});

describe("github-ci scheduled retention (#6581)", () => {
  it("keeps the manual prune on the same normalized 90-day SQLite boundary", () => {
    // Oracle: the scheduled Worker SQL below is the deployed policy. The
    // operator script must normalize ISO timestamps and use that same cutoff.
    const script = readFileSync(new URL("../scripts/prune-ci-events.py", import.meta.url), "utf8");
    expect(script).toContain("datetime(received_at) < datetime('now', '-{args.days} days')");
  });

  it("prunes ci_events older than 90 days on the daily cron only", async () => {
    // Oracle: #5693 defines the 90-day hot window, so the daily
    // scheduled path must issue the matching idempotent DELETE.
    const calls: { db: string; sql: string }[] = [];
    const d1gw = {
      async pipeline(db: string, body: unknown) {
        const requests = (body as { requests: { stmt?: { sql?: string } }[] }).requests;
        for (const request of requests) {
          if (request.stmt?.sql) calls.push({ db, sql: request.stmt.sql });
        }
        return { results: [{ type: "success", response: { result: { rows: [] } } }, { type: "success" }] };
      },
    };
    const workerEnv = {
      ...env,
      TURSO_PLATFORM_URL: "d1gw://fleet-platform",
      TURSO_QUEUE_URL: "d1gw://fleet-queue",
      D1GW: d1gw,
    } as unknown as Parameters<NonNullable<typeof worker.scheduled>>[1];

    await worker.scheduled!({ cron: "17 4 * * *", scheduledTime: Date.UTC(2026, 11, 10) } as ScheduledEvent, workerEnv);

    expect(calls).toEqual([
      {
        db: "fleet-platform",
        sql: "DELETE FROM ci_events WHERE datetime(received_at) < datetime('now', '-90 days')",
      },
    ]);

    calls.length = 0;
    await worker.scheduled!(
      { cron: "*/5 * * * *", scheduledTime: Date.UTC(2026, 11, 10) } as ScheduledEvent,
      workerEnv,
    );
    expect(calls.some(({ db }) => db === "fleet-queue")).toBe(true);
    expect(calls.some(({ sql }) => sql.startsWith("DELETE FROM ci_events"))).toBe(false);

    calls.length = 0;
    await worker.scheduled!({ cron: "0 * * * *", scheduledTime: Date.UTC(2026, 11, 10) } as ScheduledEvent, workerEnv);
    expect(calls).toHaveLength(0);
  });
});
