import { afterAll, describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  buildQuotaAnalytics,
  primeActivityCounts,
  primeAttemptAggregates,
  type ActivityCounts,
} from "../src/analytics-store.ts";
import type { QuotaView, UsageView } from "../src/model.ts";

// #17163: the /quota activity counts ride the OpenCode server's
// session-activity API (opencode#2967) instead of a direct read-only
// open of opencode.db. Parity oracle: the pre-#17163 direct-read SQL,
// run here over a fixture ledger — the same SQL the server's endpoint
// mirrors verbatim. The fake server answers the API from that oracle;
// the expected ActivityCounts is the old aggregator assemble over the
// same oracle rows. If the wire shape or the client fold drifts from
// the direct-read semantics, this test fails.

const emptyQuota = (): QuotaView =>
  ({ pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } }) as QuotaView;
const emptyUsage = (): UsageView =>
  ({
    services: [],
    uninstrumentedServices: [],
    payg: [],
    charges: [],
    attention: [],
    domains: null,
    subscriptions: [],
    history: {},
  }) as unknown as UsageView;

const DAY_MS = 86_400_000;
const now = Date.now();
const H = 3_600_000;

const dir = mkdtempSync(join(tmpdir(), "agg-activity-17163-"));
const dbPath = join(dir, "opencode.db");
const ledgerDir = join(dir, "mcpx-ledger");
const fleetLedgerFile = join(dir, "no-such-invocations.jsonl");
const quotaCurrentPath = join(dir, "quota-current.json");
writeFileSync(quotaCurrentPath, JSON.stringify({ providers: [] }));

const tool = (name: string, input: Record<string, unknown> = {}) => ({
  type: "tool",
  name,
  state: { input },
});

function seedFixture(): Database {
  const db = new Database(dbPath, { create: true });
  db.run(
    `CREATE TABLE session_message (id TEXT, session_id TEXT, type TEXT, time_created INTEGER, data TEXT);
     CREATE TABLE session_v2 (id TEXT, parent_id TEXT, time_created INTEGER);`,
  );
  const msg = db.prepare(`INSERT INTO session_message VALUES (?, ?, ?, ?, ?)`);
  const parts = (list: unknown[]) => JSON.stringify({ content: list });
  msg.run(
    "m1",
    "s1",
    "assistant",
    now - 1 * H,
    parts([
      tool("shell", { command: "fleet queue dispatch --repo x/y" }),
      tool("skill", { id: "diagnosing-bugs" }),
      tool("skill", { name: "legacy-skill" }),
      tool("read"),
    ]),
  );
  msg.run(
    "m2",
    "s1",
    "assistant",
    now - 2 * H,
    parts([
      tool("shell", { command: "cd /tmp && fleet agent next; ./fleet shell" }),
      tool("shell", { command: "echo hello" }),
      tool("skill", { id: "diagnosing-bugs" }),
      tool("skill", { id: "other-skill" }),
      tool("mcpx_exec"),
      tool("execute"),
    ]),
  );
  // Outside the 7d window: excluded from every count.
  msg.run("m3", "s9", "assistant", now - 8 * DAY_MS, parts([tool("shell", { command: "fleet old" }), tool("read")]));
  msg.run("u1", "s1", "user", now - 1 * H, parts([]));
  msg.run("u2", "s1", "user", now - 2 * H, parts([]));
  msg.run("u3", "s2", "user", now - 3 * H, parts([]));
  msg.run("u4", "s9", "user", now - 8 * DAY_MS, parts([]));
  const ses = db.prepare(`INSERT INTO session_v2 VALUES (?, ?, ?)`);
  ses.run("s1", null, now - 1 * H);
  ses.run("s2", null, now - 2 * H);
  ses.run("s3", "s1", now - 3 * H);
  ses.run("s9", null, now - 8 * DAY_MS);
  return db;
}

const fixtureDb = seedFixture();

/** The pre-#17163 direct-read queries, verbatim — the parity oracle.
 * The server endpoint runs the same SQL; this stand-in serves its
 * results in the endpoint's wire shape. */
function oracleActivity(db: Database, since: number, until: number) {
  const tools = db
    .query(
      `SELECT json_extract(j.value, '$.name') AS name, COUNT(*) AS c
         FROM session_message sm, json_each(sm.data, '$.content') j
        WHERE sm.type = 'assistant' AND sm.time_created >= ? AND sm.time_created < ?
          AND json_extract(j.value, '$.type') = 'tool'
        GROUP BY name`,
    )
    .all(since, until) as { name: string | null; c: number }[];
  const skills = db
    .query(
      `SELECT COALESCE(json_extract(j.value, '$.state.input.id'), json_extract(j.value, '$.state.input.name')) AS name, COUNT(*) AS c
         FROM session_message sm, json_each(sm.data, '$.content') j
        WHERE sm.type = 'assistant' AND sm.time_created >= ? AND sm.time_created < ?
          AND json_extract(j.value, '$.type') = 'tool'
          AND json_extract(j.value, '$.name') = 'skill'
        GROUP BY name`,
    )
    .all(since, until) as { name: string | null; c: number }[];
  const shells = db
    .query(
      `SELECT json_extract(j.value, '$.state.input.command') AS command
         FROM session_message sm, json_each(sm.data, '$.content') j
        WHERE sm.type = 'assistant' AND sm.time_created >= ? AND sm.time_created < ?
          AND json_extract(j.value, '$.type') = 'tool'
          AND json_extract(j.value, '$.name') = 'shell'
          AND json_extract(j.value, '$.state.input.command') LIKE '%fleet%'`,
    )
    .all(since, until) as { command: string | null }[];
  const sessions = db
    .query(
      `SELECT COUNT(*) AS total,
              SUM(parent_id IS NULL) AS roots,
              SUM(parent_id IS NOT NULL) AS subs
         FROM session_v2 WHERE time_created >= ?`,
    )
    .get(since) as { total: number; roots: number; subs: number };
  const turns = db
    .query(`SELECT COUNT(*) AS c FROM session_message WHERE type = 'user' AND time_created >= ?`)
    .get(since) as { c: number };
  return {
    tools: tools.filter((r) => r.name).map((r) => ({ name: r.name as string, count: r.c })),
    skills: skills.filter((r) => r.name).map((r) => ({ name: r.name as string, count: r.c })),
    fleetShellCommands: shells.map((r) => r.command).filter((c): c is string => !!c),
    sessions,
    userTurns: turns.c,
  };
}

/** The old aggregator assemble, over the oracle rows directly — what
 * the direct-read implementation would have produced for this ledger
 * (with empty local ledgers: no mcpx daemon calls, fleet inferred). */
function expectedCounts(since: number, until: number): ActivityCounts {
  const data = oracleActivity(fixtureDb, since, until);
  const byName = new Map(data.tools.map((r) => [r.name, r.count]));
  const fleet = new Map<string, number>();
  let fleetTotal = 0;
  for (const command of data.fleetShellCommands) {
    for (const m of command.matchAll(/(?:^|[\s;|&\/])fleet\s+([a-z][a-z0-9-]*)/g)) {
      fleet.set(m[1], (fleet.get(m[1]) ?? 0) + 1);
      fleetTotal++;
    }
  }
  return {
    rangeLabel: "last 7 days",
    sessions: data.sessions.total,
    rootSessions: data.sessions.roots,
    subSessions: data.sessions.subs,
    turns: data.userTurns,
    toolCallsTotal: [...byName.values()].reduce((s, c) => s + c, 0),
    topTools: [...byName.entries()]
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count)
      .slice(0, 12),
    skillTotal: byName.get("skill") ?? 0,
    topSkills: data.skills
      .map((r) => ({ name: r.name, count: r.count }))
      .sort((a, b) => b.count - a.count)
      .slice(0, 10),
    mcpx: ["mcpx_discover", "mcpx_exec", "mcpx_project"]
      .filter((n) => byName.has(n))
      .map((n) => ({ name: n, count: byName.get(n) as number })),
    mcpxDaemon: { calls: 0, errors: 0, topTools: [] },
    executeGateway: byName.get("execute") ?? 0,
    fleetInferred: [...fleet.entries()]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 12)
      .map(([subcommand, count]) => ({ subcommand, count })),
    fleetInferredTotal: fleetTotal,
    fleetSource: "inferred",
    fleetRecorded: [],
    fleetRecordedTotal: 0,
  };
}

const seen: string[] = [];
const server = Bun.serve({
  port: 0,
  fetch(req) {
    const url = new URL(req.url);
    seen.push(url.pathname + url.search);
    // The builder gates every section on the attempt-aggregates cache
    // (buildQuotaAnalytics returns early until it lands), so the
    // stand-in also serves the rollup read — empty: this fixture is
    // about the activity counts, not the burn legs.
    if (url.pathname === "/api/route/attempts/rollup") return Response.json({ data: [] });
    if (url.pathname !== "/api/experimental/session/activity") return new Response("not found", { status: 404 });
    if (req.headers.get("authorization") !== `Basic ${Buffer.from("opencode:pw").toString("base64")}`)
      return new Response("unauthorized", { status: 401 });
    const since = Number(url.searchParams.get("since") ?? 0);
    const until = url.searchParams.has("until") ? Number(url.searchParams.get("until")) : Number.MAX_SAFE_INTEGER;
    return Response.json({ data: oracleActivity(fixtureDb, since, until) });
  },
});
const target = { baseUrl: `http://127.0.0.1:${server.port}`, password: "pw" };

const failingServer = Bun.serve({
  port: 0,
  fetch: () => new Response("boom", { status: 500 }),
});
const failingTarget = { baseUrl: `http://127.0.0.1:${failingServer.port}`, password: "pw" };

afterAll(() => {
  server.stop(true);
  failingServer.stop(true);
  fixtureDb.close();
  rmSync(dir, { recursive: true, force: true });
});

describe("session activity via the server read API (#17163)", () => {
  test("primed activity counts equal the direct-read baseline for the same ledger", async () => {
    let settleAggregates!: () => void;
    const aggregatesSettled = new Promise<void>((resolve) => {
      settleAggregates = resolve;
    });
    expect(primeAttemptAggregates(target, settleAggregates)).toBe(true);
    await aggregatesSettled;
    let settle!: () => void;
    const settled = new Promise<void>((resolve) => {
      settle = resolve;
    });
    expect(primeActivityCounts(target, ledgerDir, fleetLedgerFile, settle)).toBe(true);
    await settled;

    const analytics = buildQuotaAnalytics({
      quota: emptyQuota(),
      usage: emptyUsage(),
      quotaCurrentPath,
      routeApi: target,
      mcpxCallLedgerDir: ledgerDir,
      fleetInvocationLedgerFile: fleetLedgerFile,
      now,
    });
    // The prime's window is [Date.now()-7d, Date.now()+1]; the oracle
    // expectation over the same nominal window must match exactly —
    // every fixture row sits strictly inside both.
    expect(analytics.activity7d).toEqual(expectedCounts(now - 7 * DAY_MS, now + 1));
    expect(seen.some((p) => p.startsWith("/api/experimental/session/activity?"))).toBe(true);
    // Hand-computed anchors, independent of the oracle code path.
    expect(analytics.activity7d?.toolCallsTotal).toBe(10);
    expect(analytics.activity7d?.skillTotal).toBe(4);
    expect(analytics.activity7d?.sessions).toBe(3);
    expect(analytics.activity7d?.rootSessions).toBe(2);
    expect(analytics.activity7d?.subSessions).toBe(1);
    expect(analytics.activity7d?.turns).toBe(3);
    expect(analytics.activity7d?.fleetInferredTotal).toBe(3);
    expect(analytics.activity7d?.topSkills).toEqual([
      { name: "diagnosing-bugs", count: 2 },
      { name: "legacy-skill", count: 1 },
      { name: "other-skill", count: 1 },
    ]);
  });

  test("a failing activity API leaves the section unavailable, never throws", async () => {
    let settle!: () => void;
    const settled = new Promise<void>((resolve) => {
      settle = resolve;
    });
    expect(primeActivityCounts(failingTarget, ledgerDir, fleetLedgerFile, settle)).toBe(true);
    await settled;
    const analytics = buildQuotaAnalytics({
      quota: emptyQuota(),
      usage: emptyUsage(),
      quotaCurrentPath,
      routeApi: failingTarget,
      mcpxCallLedgerDir: ledgerDir,
      fleetInvocationLedgerFile: fleetLedgerFile,
      now,
    });
    expect(analytics.activity7d).toBeNull();
  });
});
