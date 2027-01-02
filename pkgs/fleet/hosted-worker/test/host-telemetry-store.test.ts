// Turso Hrana host telemetry store tests (P3-1).
// Oracle: real SQLite engine (`node:sqlite` DatabaseSync) executing every exact
// DDL, index creation, INSERT/UPSERT, SELECT, and retention DELETE statement
// sent over the Hrana /v2/pipeline HTTP wire format — zero D1 or R2 writes.

import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { sha256Hex, type AuthDeps } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import {
  DEFAULT_TELEMETRY_PRUNE_EVERY,
  NeonHttpTelemetryStore,
  SupabasePostgrestTelemetryStore,
  TELEMETRY_RETENTION_MAX_AGE_MS,
  TELEMETRY_RETENTION_MAX_SAMPLES_PER_HOST,
  TursoHranaTelemetryStore,
  normalizeTelemetrySnapshot,
  resolveHostTelemetryStore,
  type HostTelemetrySnapshot,
} from "../src/host-telemetry-store.ts";
import { MemoryHostsStore } from "../src/hosts.ts";
import { dispatch } from "../src/router.ts";
import { bearerReq, BINDING_B } from "./helpers.ts";

interface HranaArg {
  type: "null" | "integer" | "text" | "float";
  value?: string | number | null;
}

interface HranaPipelineRequest {
  requests: Array<{ type: "execute"; stmt: { sql: string; args?: HranaArg[] } } | { type: "close" }>;
}

interface SqliteHranaDouble {
  db: DatabaseSync;
  fetchFn: typeof fetch;
  executedSql: string[];
  seenUrls: string[];
  seenAuthHeaders: Array<string | null>;
}

function makeSqliteHranaDouble(): SqliteHranaDouble {
  const db = new DatabaseSync(":memory:");
  const executedSql: string[] = [];
  const seenUrls: string[] = [];
  const seenAuthHeaders: Array<string | null> = [];

  const fetchFn = (async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    seenUrls.push(url);
    const headers = new Headers(init?.headers);
    seenAuthHeaders.push(headers.get("authorization"));

    const payload = JSON.parse(String(init?.body ?? "{}")) as HranaPipelineRequest;
    const results: unknown[] = [];

    for (const item of payload.requests ?? []) {
      if (item.type === "close") {
        results.push({ type: "ok", response: { type: "close" } });
        continue;
      }
      const sql = item.stmt.sql;
      executedSql.push(sql);
      const bound = (item.stmt.args ?? []).map((arg) => {
        if (arg.type === "null") return null;
        if (arg.type === "integer") return Number(arg.value);
        if (arg.type === "float") return Number(arg.value);
        return String(arg.value ?? "");
      });

      try {
        const prepared = db.prepare(sql);
        const isQuery = /^\s*(SELECT|PRAGMA|WITH)\b/i.test(sql);
        if (isQuery) {
          const rows = prepared.all(...(bound as never[])) as Array<Record<string, unknown>>;
          const colNames = rows.length > 0 ? Object.keys(rows[0]!) : [];
          const hranaRows = rows.map((row) =>
            colNames.map((col) => {
              const v = row[col];
              if (v === null || v === undefined) return { type: "null", value: null };
              if (typeof v === "number" || typeof v === "bigint") return { type: "integer", value: String(v) };
              return { type: "text", value: String(v) };
            }),
          );
          results.push({
            type: "ok",
            response: {
              type: "execute",
              result: {
                cols: colNames.map((name) => ({ name })),
                rows: hranaRows,
              },
            },
          });
        } else {
          prepared.run(...(bound as never[]));
          results.push({
            type: "ok",
            response: {
              type: "execute",
              result: { cols: [], rows: [] },
            },
          });
        }
      } catch (err) {
        results.push({
          type: "error",
          error: { message: err instanceof Error ? err.message : String(err) },
        });
      }
    }

    return new Response(JSON.stringify({ results }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;

  return { db, fetchFn, executedSql, seenUrls, seenAuthHeaders };
}

function makeSnapshot(hostId: string, capturedAt: string, cpuPct = 25): HostTelemetrySnapshot {
  return {
    host_id: hostId,
    hostname: hostId,
    captured_at: capturedAt,
    cpu: { total_cores: 8, total_util_pct: cpuPct },
  };
}

test("oracle (P3-1 SQLite DDL + index): TursoHranaTelemetryStore creates tables and idx_host_telemetry_samples_host_time and round-trips reads/writes", async () => {
  assert.equal(TELEMETRY_RETENTION_MAX_AGE_MS, 7 * 24 * 60 * 60 * 1000);
  assert.equal(TELEMETRY_RETENTION_MAX_SAMPLES_PER_HOST, 1000);
  assert.equal(DEFAULT_TELEMETRY_PRUNE_EVERY, 10);

  const hrana = makeSqliteHranaDouble();
  try {
    const store = new TursoHranaTelemetryStore(
      "libsql://fleet-host-telemetry-dezren39.turso.io/",
      "turso-test-jwt",
      hrana.fetchFn,
      { now: () => Date.parse("2026-12-31T12:00:00.000Z") },
    );

    await store.ingest(makeSnapshot("amd-6", "2026-12-31T11:55:00.000Z", 12));
    await store.ingest(makeSnapshot("amd-6", "2026-12-31T12:00:00.000Z", 42));

    // Verify Hrana endpoint normalization and Bearer header.
    assert.equal(hrana.seenUrls[0], "https://fleet-host-telemetry-dezren39.turso.io/v2/pipeline");
    assert.equal(hrana.seenAuthHeaders[0], "Bearer turso-test-jwt");

    // Oracle check directly against SQLite sqlite_master.
    const idxRow = hrana.db
      .prepare(
        `SELECT name, tbl_name, sql FROM sqlite_master WHERE type = 'index' AND name = 'idx_host_telemetry_samples_host_time'`,
      )
      .get() as { name?: string; tbl_name?: string; sql?: string } | undefined;
    assert.equal(idxRow?.name, "idx_host_telemetry_samples_host_time");
    assert.equal(idxRow?.tbl_name, "host_telemetry_samples");
    assert.match(idxRow?.sql ?? "", /\(host_id,\s*captured_at DESC\)/i);

    const latest = await store.latest("amd-6");
    assert.equal(latest?.cpu?.total_util_pct, 42);
    assert.equal(latest?.captured_at, "2026-12-31T12:00:00.000Z");

    const history = await store.history("amd-6", 10);
    assert.equal(history.length, 2);
    assert.deepEqual(
      history.map((s) => s.captured_at),
      ["2026-12-31T12:00:00.000Z", "2026-12-31T11:55:00.000Z"],
    );

    const all = await store.latestAll(["amd-6"]);
    assert.equal(all.get("amd-6")?.cpu?.total_util_pct, 42);
  } finally {
    hrana.db.close();
  }
});

test("oracle (P3-1 7-day age retention): TursoHranaTelemetryStore prunes samples older than 7 days while preserving recent samples and other hosts", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const nowMs = Date.parse("2026-12-31T12:00:00.000Z");
    const store = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-dezren39.turso.io",
      "turso-test-jwt",
      hrana.fetchFn,
      {
        maxAgeMs: TELEMETRY_RETENTION_MAX_AGE_MS,
        maxSamplesPerHost: 1000,
        pruneEvery: 1,
        now: () => nowMs,
      },
    );

    // Seed an old sample for an unrelated host first, then ingest for target host.
    const nineDaysAgo = new Date(nowMs - 9 * 24 * 60 * 60 * 1000).toISOString();
    const sevenDaysPlusOneSecAgo = new Date(nowMs - TELEMETRY_RETENTION_MAX_AGE_MS - 1000).toISOString();
    const sixDaysAgo = new Date(nowMs - 6 * 24 * 60 * 60 * 1000).toISOString();
    const oneHourAgo = new Date(nowMs - 60 * 60 * 1000).toISOString();
    const currentIso = new Date(nowMs).toISOString();

    // First ingest initializes schema; seed rows across hosts directly in SQLite to simulate aged history.
    await store.ingest(makeSnapshot("host-other", sixDaysAgo, 5));
    hrana.db
      .prepare(`INSERT INTO host_telemetry_samples (host_id, captured_at, hostname, snapshot_json) VALUES (?, ?, ?, ?)`)
      .run("host-other", nineDaysAgo, "host-other", JSON.stringify(makeSnapshot("host-other", nineDaysAgo, 4)));
    for (const ts of [nineDaysAgo, sevenDaysPlusOneSecAgo, sixDaysAgo, oneHourAgo]) {
      hrana.db
        .prepare(
          `INSERT INTO host_telemetry_samples (host_id, captured_at, hostname, snapshot_json) VALUES (?, ?, ?, ?)`,
        )
        .run("host-a", ts, "host-a", JSON.stringify(makeSnapshot("host-a", ts, 20)));
    }

    // Ingesting a fresh sample on host-a triggers retention pruning for host-a.
    await store.ingest(makeSnapshot("host-a", currentIso, 55));

    const survivingA = await store.history("host-a", 50);
    assert.deepEqual(
      survivingA.map((s) => s.captured_at),
      [currentIso, oneHourAgo, sixDaysAgo],
    );

    // Unrelated host-other rows were not modified by host-a's prune.
    const otherCount = hrana.db
      .prepare(`SELECT COUNT(*) AS n FROM host_telemetry_samples WHERE host_id = 'host-other'`)
      .get() as { n: number };
    assert.equal(otherCount.n, 2);
  } finally {
    hrana.db.close();
  }
});

test("oracle (P3-1 per-host row cap + periodic pruneEvery): keeps newest maxSamplesPerHost rows for target host while leaving other hosts untouched", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const baseMs = Date.parse("2026-12-31T12:00:00.000Z");
    const store = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-dezren39.turso.io",
      "turso-test-jwt",
      hrana.fetchFn,
      {
        maxAgeMs: TELEMETRY_RETENTION_MAX_AGE_MS,
        maxSamplesPerHost: 5,
        pruneEvery: 3,
        now: () => baseMs,
      },
    );

    // Seed 3 recent rows for host-b directly in SQLite after schema init via first host-a ingest.
    const ts = (minuteOffset: number) => new Date(baseMs - (20 - minuteOffset) * 60_000).toISOString();

    await store.ingest(makeSnapshot("host-a", ts(1), 1));
    for (const i of [1, 2, 3]) {
      const snap = makeSnapshot("host-b", ts(i), 10 + i);
      hrana.db
        .prepare(
          `INSERT INTO host_telemetry_samples (host_id, captured_at, hostname, snapshot_json) VALUES (?, ?, ?, ?)`,
        )
        .run("host-b", snap.captured_at, snap.hostname, JSON.stringify(snap));
    }

    // Ingest 9 more samples for host-a (total 10 ingests: prune runs on ingests 1, 4, 7, 10).
    for (let i = 2; i <= 10; i += 1) {
      await store.ingest(makeSnapshot("host-a", ts(i), i));
    }

    const deleteStatements = hrana.executedSql.filter((sql) => /^\s*DELETE FROM host_telemetry_samples/i.test(sql));
    assert.equal(deleteStatements.length, 4);

    // Directly check SQLite table state: exactly newest 5 samples remain for host-a.
    const rowsA = hrana.db
      .prepare(
        `SELECT captured_at FROM host_telemetry_samples WHERE host_id = 'host-a' ORDER BY captured_at DESC, id DESC`,
      )
      .all() as Array<{ captured_at: string }>;
    assert.equal(rowsA.length, 5);
    assert.deepEqual(
      rowsA.map((r) => r.captured_at),
      [ts(10), ts(9), ts(8), ts(7), ts(6)],
    );

    // host-b's 3 samples are untouched.
    const rowsB = hrana.db
      .prepare(`SELECT captured_at FROM host_telemetry_samples WHERE host_id = 'host-b' ORDER BY captured_at DESC`)
      .all() as Array<{ captured_at: string }>;
    assert.equal(rowsB.length, 3);
    assert.deepEqual(
      rowsB.map((r) => r.captured_at),
      [ts(3), ts(2), ts(1)],
    );
  } finally {
    hrana.db.close();
  }
});

test("oracle (P3-1 zero D1/R2 writes): resolveHostTelemetryStore selects turso_hrana and telemetry routes never touch D1 or R2 bindings", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const resolved = resolveHostTelemetryStore(
      {
        TELEMETRY_TURSO_URL: "libsql://fleet-host-telemetry-dezren39.turso.io",
        TELEMETRY_TURSO_TOKEN: "turso-jwt-token",
      },
      hrana.fetchFn,
    );
    assert.equal(resolved.backend, "turso_hrana");
    assert.ok(resolved instanceof TursoHranaTelemetryStore);

    // Calling resolveHostTelemetryStore again with same fetch + URL + token reuses the isolate store.
    const resolvedAgain = resolveHostTelemetryStore(
      {
        TELEMETRY_TURSO_URL: "libsql://fleet-host-telemetry-dezren39.turso.io",
        TELEMETRY_TURSO_TOKEN: "turso-jwt-token",
      },
      hrana.fetchFn,
    );
    assert.equal(resolvedAgain, resolved);

    // Wire a throwing R2 bucket and a throwing D1 binding onto env/deps to prove ZERO D1/R2 writes occur for telemetry.
    const forbidBinding = (name: string) =>
      new Proxy(
        {},
        {
          get(_target, prop) {
            throw new Error(`unexpected ${name} access during telemetry operation: ${String(prop)}`);
          },
        },
      );

    const hostsToken = "hosts-telemetry-test-token-0123456789abcdef";
    const config = configFromEnv({
      TENANCY_EXTRA_8_JSON: JSON.stringify({
        service_tokens: [
          {
            sha256: await sha256Hex(hostsToken),
            binding_id: BINDING_B,
            routes: ["hosts", "fleet"],
            active: true,
            label: "pm-service-hosts",
          },
        ],
      }),
    });

    const deps: AuthDeps = {
      config,
      hostsStore: new MemoryHostsStore(false),
      hostTelemetryStore: resolved,
      kvBlobs: forbidBinding("R2") as never,
      queueStore: forbidBinding("QUEUE_D1") as never,
    };

    const postRes = await dispatch(
      bearerReq("/v1/hosts/box-1/telemetry", hostsToken, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          hostname: "box-1",
          captured_at: "2026-12-31T12:00:00.000Z",
          cpu: { total_cores: 4, total_util_pct: 33 },
        }),
      }),
      deps,
    );
    assert.equal(postRes.status, 200);
    const postBody = (await postRes.json()) as { ok: boolean; telemetry_backend: string };
    assert.equal(postBody.ok, true);
    assert.equal(postBody.telemetry_backend, "turso_hrana");

    const getRes = await dispatch(bearerReq("/v1/hosts/box-1/telemetry", hostsToken), deps);
    assert.equal(getRes.status, 200);
    const getBody = (await getRes.json()) as {
      ok: boolean;
      telemetry_backend: string;
      telemetry: HostTelemetrySnapshot | null;
    };
    assert.equal(getBody.ok, true);
    assert.equal(getBody.telemetry_backend, "turso_hrana");
    assert.equal(getBody.telemetry?.cpu?.total_util_pct, 33);
  } finally {
    hrana.db.close();
  }
});

test("oracle (per-host prune counter fairness): alternating 2-host ingests with pruneEvery=10 prune BOTH hosts to <= maxSamplesPerHost", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const baseMs = Date.parse("2026-12-31T12:00:00.000Z");
    const store = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-dezren39.turso.io",
      "turso-test-jwt",
      hrana.fetchFn,
      {
        maxAgeMs: TELEMETRY_RETENTION_MAX_AGE_MS,
        maxSamplesPerHost: 5,
        pruneEvery: 10,
        now: () => baseMs,
      },
    );

    const ts = (step: number) => new Date(baseMs - (50 - step) * 60_000).toISOString();

    // Alternate 21 ingests per host (42 total). With an isolate-global counter % 10,
    // host-b would only land on odd indices and never prune; with per-host counters,
    // both hosts prune on their 1st, 11th, and 21st ingests (3 DELETEs each).
    for (let i = 1; i <= 21; i += 1) {
      await store.ingest(makeSnapshot("host-a", ts(i), i));
      await store.ingest(makeSnapshot("host-b", ts(i), 50 + i));
    }

    const deleteStatements = hrana.executedSql.filter((sql) => /^\s*DELETE FROM host_telemetry_samples/i.test(sql));
    assert.equal(deleteStatements.length, 6);

    for (const hostId of ["host-a", "host-b"]) {
      const rows = hrana.db
        .prepare(`SELECT captured_at FROM host_telemetry_samples WHERE host_id = ? ORDER BY captured_at DESC, id DESC`)
        .all(hostId) as Array<{ captured_at: string }>;
      assert.ok(rows.length <= 5, `${hostId} should be pruned to <= 5 samples, got ${rows.length}`);
      assert.equal(rows.length, 5);
      assert.deepEqual(
        rows.map((r) => r.captured_at),
        [ts(21), ts(20), ts(19), ts(18), ts(17)],
      );
    }
  } finally {
    hrana.db.close();
  }
});

test("oracle (canonical UTC captured_at normalization): malformed captured_at is normalized to valid UTC ISO-8601 and cannot poison history ordering or evade pruning", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const baseMs = Date.parse("2026-12-31T12:00:00.000Z");
    const isoRegex = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;

    // Direct normalization oracle across malformed, blank, and offset timestamps.
    const fromGarbage = normalizeTelemetrySnapshot(makeSnapshot("h-norm", "not-a-date", 1), baseMs);
    assert.equal(fromGarbage.captured_at, new Date(baseMs).toISOString());
    assert.match(fromGarbage.captured_at, isoRegex);

    const fromBlank = normalizeTelemetrySnapshot(makeSnapshot("h-norm", "   ", 1), baseMs);
    assert.equal(fromBlank.captured_at, new Date(baseMs).toISOString());

    const fromOffset = normalizeTelemetrySnapshot(makeSnapshot("h-norm", "2026-12-31T14:05:00+02:00", 1), baseMs);
    assert.equal(fromOffset.captured_at, "2026-12-31T12:05:00.000Z");

    const store = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-dezren39.turso.io",
      "turso-test-jwt",
      hrana.fetchFn,
      {
        maxAgeMs: TELEMETRY_RETENTION_MAX_AGE_MS,
        maxSamplesPerHost: 3,
        pruneEvery: 1,
        now: () => baseMs,
      },
    );

    // Ingest malformed timestamp first (normalized to baseMs = 12:00:00.000Z),
    // then 4 strictly newer valid samples; the normalized sample must be pruned.
    await store.ingest(makeSnapshot("h-mal", "not-a-date", 10));
    const newer = [1, 2, 3, 4].map((min) => new Date(baseMs + min * 60_000).toISOString());
    for (let i = 0; i < newer.length; i += 1) {
      await store.ingest(makeSnapshot("h-mal", newer[i]!, 20 + i));
    }

    const hist = await store.history("h-mal", 10);
    assert.equal(hist.length, 3);
    for (const snap of hist) {
      assert.match(snap.captured_at, isoRegex);
      assert.notEqual(snap.captured_at, "not-a-date");
    }
    assert.deepEqual(
      hist.map((s) => s.captured_at),
      [newer[3], newer[2], newer[1]],
    );
  } finally {
    hrana.db.close();
  }
});

test("oracle (Turso token rotation cache invalidation): rotating TELEMETRY_TURSO_TOKEN for same URL invalidates cached store, sends new Bearer token, and does not evict unrelated cached URLs", async () => {
  const hrana = makeSqliteHranaDouble();
  try {
    const baseUrl = "libsql://fleet-host-telemetry-rotate-test.turso.io";
    const storeV1 = resolveHostTelemetryStore(
      { TELEMETRY_TURSO_URL: baseUrl, TELEMETRY_TURSO_TOKEN: "tok-v1" },
      hrana.fetchFn,
    );
    await storeV1.ingest(makeSnapshot("box-rot", "2026-12-31T12:00:00.000Z", 15));
    assert.ok(hrana.seenAuthHeaders.length > 0);
    assert.ok(hrana.seenAuthHeaders.every((h) => h === "Bearer tok-v1"));

    // Fill cache to TURSO_STORE_CACHE_MAX (16 total URLs including baseUrl).
    const oldestUrl = baseUrl;
    const fillerStores: Array<{ url: string; store: unknown }> = [];
    for (let i = 1; i < 16; i += 1) {
      const url = `libsql://fleet-host-telemetry-filler-${i}.turso.io`;
      const s = resolveHostTelemetryStore(
        { TELEMETRY_TURSO_URL: url, TELEMETRY_TURSO_TOKEN: `tok-filler-${i}` },
        hrana.fetchFn,
      );
      fillerStores.push({ url, store: s });
    }

    // Rotate token on filler-5 while cache is full; must invalidate filler-5 without evicting oldestUrl.
    const targetUrl = fillerStores[4]!.url;
    const rotatedFiller = resolveHostTelemetryStore(
      { TELEMETRY_TURSO_URL: targetUrl, TELEMETRY_TURSO_TOKEN: "tok-filler-5-rotated" },
      hrana.fetchFn,
    );
    assert.notEqual(rotatedFiller, fillerStores[4]!.store);

    // oldestUrl must still be cached (not evicted by token rotation on an existing entry).
    const oldestStillCached = resolveHostTelemetryStore(
      { TELEMETRY_TURSO_URL: oldestUrl, TELEMETRY_TURSO_TOKEN: "tok-v1" },
      hrana.fetchFn,
    );
    assert.equal(oldestStillCached, storeV1);

    // Now rotate oldestUrl itself and verify new Bearer token is sent over Hrana.
    const headerCountBeforeRotation = hrana.seenAuthHeaders.length;
    const storeV2 = resolveHostTelemetryStore(
      { TELEMETRY_TURSO_URL: oldestUrl, TELEMETRY_TURSO_TOKEN: "tok-v2" },
      hrana.fetchFn,
    );
    assert.notEqual(storeV2, storeV1);
    assert.equal(
      resolveHostTelemetryStore({ TELEMETRY_TURSO_URL: oldestUrl, TELEMETRY_TURSO_TOKEN: "tok-v2" }, hrana.fetchFn),
      storeV2,
    );

    await storeV2.ingest(makeSnapshot("box-rot", "2026-12-31T12:01:00.000Z", 25));
    const rotatedHeaders = hrana.seenAuthHeaders.slice(headerCountBeforeRotation);
    assert.ok(rotatedHeaders.length > 0);
    assert.ok(rotatedHeaders.every((h) => h === "Bearer tok-v2"));
  } finally {
    hrana.db.close();
  }
});

// ---------------------------------------------------------------------------
// Regression tests for Cloudflare Workers (`workerd`) runtime hazards:
//   1. `TypeError: Illegal invocation` when `fetch` is invoked with `this` bound
//      to a telemetry store instance instead of `undefined` or `globalThis`.
//   2. Cross-request `Promise` caching on module-level cached `TursoHranaTelemetryStore`.
// ---------------------------------------------------------------------------

function makeStrictWorkerdFetch(
  handler: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>,
  opts: { requireGlobalThis?: boolean } = {},
): typeof fetch {
  return (async function strictFetch(this: unknown, input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
    const validReceiver = opts.requireGlobalThis
      ? this === globalThis
      : this === undefined || this === globalThis;
    if (!validReceiver) {
      throw new TypeError("Illegal invocation");
    }
    return handler(input, init);
  }) as typeof fetch;
}

test("oracle (workerd strict fetch receiver): TursoHranaTelemetryStore, SupabasePostgrestTelemetryStore, and NeonHttpTelemetryStore never bind `this` to the store instance via direct constructor or resolveHostTelemetryStore", async () => {
  // 1. TursoHranaTelemetryStore (direct constructor + resolveHostTelemetryStore)
  const hrana = makeSqliteHranaDouble();
  try {
    let tursoCalls = 0;
    const strictTursoFetch = makeStrictWorkerdFetch(async (input, init) => {
      tursoCalls += 1;
      return hrana.fetchFn(input, init);
    });

    const directTurso = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-strict.turso.io",
      "tok-strict",
      strictTursoFetch,
    );
    await directTurso.ingest(makeSnapshot("strict-turso-1", "2027-01-02T05:00:00.000Z", 18));
    assert.equal((await directTurso.latest("strict-turso-1"))?.cpu?.total_util_pct, 18);
    assert.equal((await directTurso.history("strict-turso-1", 5)).length, 1);
    assert.equal((await directTurso.latestAll(["strict-turso-1"])).get("strict-turso-1")?.cpu?.total_util_pct, 18);

    const resolvedTurso = resolveHostTelemetryStore(
      {
        TELEMETRY_TURSO_URL: "https://fleet-host-telemetry-strict-resolved.turso.io",
        TELEMETRY_TURSO_TOKEN: "tok-strict-resolved",
      },
      strictTursoFetch,
    );
    assert.equal(resolvedTurso.backend, "turso_hrana");
    await resolvedTurso.ingest(makeSnapshot("strict-turso-2", "2027-01-02T05:01:00.000Z", 27));
    assert.equal((await resolvedTurso.latest("strict-turso-2"))?.cpu?.total_util_pct, 27);
    assert.ok(tursoCalls >= 7);
  } finally {
    hrana.db.close();
  }

  // 2. SupabasePostgrestTelemetryStore (direct constructor + resolveHostTelemetryStore)
  const supaSnap = makeSnapshot("strict-supa-1", "2027-01-02T05:02:00.000Z", 31);
  let supaCalls = 0;
  const strictSupaFetch = makeStrictWorkerdFetch(async (input, init) => {
    supaCalls += 1;
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    if ((init?.method ?? "GET").toUpperCase() === "POST") {
      return new Response("", { status: 201 });
    }
    if (url.includes("select=host_id,snapshot")) {
      return new Response(JSON.stringify([{ host_id: supaSnap.host_id, snapshot: supaSnap }]), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    return new Response(JSON.stringify([{ snapshot: supaSnap }]), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  });

  for (const store of [
    new SupabasePostgrestTelemetryStore("https://strict.supabase.co", "service-key", strictSupaFetch),
    resolveHostTelemetryStore(
      { TELEMETRY_SUPABASE_URL: "https://strict.supabase.co", TELEMETRY_SUPABASE_SERVICE_KEY: "service-key" },
      strictSupaFetch,
    ),
  ]) {
    assert.equal(store.backend, "supabase_postgrest");
    await store.ingest(supaSnap);
    assert.equal((await store.latest(supaSnap.host_id))?.cpu?.total_util_pct, 31);
    assert.equal((await store.history(supaSnap.host_id, 5)).length, 1);
    assert.equal((await store.latestAll([supaSnap.host_id])).get(supaSnap.host_id)?.cpu?.total_util_pct, 31);
  }
  assert.equal(supaCalls, 10);

  // 3. NeonHttpTelemetryStore (direct constructor + resolveHostTelemetryStore)
  const neonSnap = makeSnapshot("strict-neon-1", "2027-01-02T05:03:00.000Z", 44);
  let neonCalls = 0;
  const strictNeonFetch = makeStrictWorkerdFetch(async (_input, init) => {
    neonCalls += 1;
    const payload = JSON.parse(String(init?.body ?? "{}")) as { query?: string };
    if (payload.query?.includes("SELECT host_id, snapshot")) {
      return new Response(JSON.stringify({ rows: [{ host_id: neonSnap.host_id, snapshot: neonSnap }] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    if (payload.query?.includes("SELECT snapshot")) {
      return new Response(JSON.stringify({ rows: [{ snapshot: neonSnap }] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    return new Response(JSON.stringify({ rows: [] }), {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  });

  for (const store of [
    new NeonHttpTelemetryStore("https://ep-strict.neon.tech/sql", "postgres://user:pass@ep/db", strictNeonFetch),
    resolveHostTelemetryStore(
      { TELEMETRY_NEON_HTTP_URL: "https://ep-strict.neon.tech/sql", TELEMETRY_NEON_AUTH: "postgres://user:pass@ep/db" },
      strictNeonFetch,
    ),
  ]) {
    assert.equal(store.backend, "neon_http");
    await store.ingest(neonSnap);
    assert.equal((await store.latest(neonSnap.host_id))?.cpu?.total_util_pct, 44);
    assert.equal((await store.history(neonSnap.host_id, 5)).length, 1);
    assert.equal((await store.latestAll([neonSnap.host_id])).get(neonSnap.host_id)?.cpu?.total_util_pct, 44);
  }
  assert.equal(neonCalls, 10);
});

test("oracle (workerd globalThis.fetch default + WeakMap cache stability): resolveHostTelemetryStore(env) and direct bare globalThis.fetch invoke fetch with this === globalThis and preserve cache identity", async () => {
  const hrana = makeSqliteHranaDouble();
  const originalFetch = globalThis.fetch;
  let globalThisFetchCalls = 0;

  try {
    // Install a strict globalThis.fetch that REQUIRES `this === globalThis` (strictest workerd behavior).
    globalThis.fetch = makeStrictWorkerdFetch(
      async (input, init) => {
        globalThisFetchCalls += 1;
        return hrana.fetchFn(input, init);
      },
      { requireGlobalThis: true },
    );

    const env = {
      TELEMETRY_TURSO_URL: "https://fleet-host-telemetry-default-global.turso.io",
      TELEMETRY_TURSO_TOKEN: "tok-default-global",
    };

    // Omitting fetchFn uses defaultFetch, which must preserve WeakMap cache reuse AND call globalThis.fetch with this === globalThis.
    const store1 = resolveHostTelemetryStore(env);
    const store2 = resolveHostTelemetryStore(env);
    assert.equal(store1, store2, "resolveHostTelemetryStore(env) must reuse cached Turso store across requests");

    await store1.ingest(makeSnapshot("global-default-host", "2027-01-02T05:10:00.000Z", 19));
    assert.equal((await store2.latest("global-default-host"))?.cpu?.total_util_pct, 19);

    // Passing bare globalThis.fetch explicitly to constructor or resolveHostTelemetryStore must ALSO invoke with this === globalThis.
    const explicitBareTurso = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-bare-global.turso.io",
      "tok-bare-global",
      globalThis.fetch,
    );
    await explicitBareTurso.ingest(makeSnapshot("bare-global-host", "2027-01-02T05:11:00.000Z", 23));
    assert.equal((await explicitBareTurso.latest("bare-global-host"))?.cpu?.total_util_pct, 23);

    assert.ok(globalThisFetchCalls >= 6);
  } finally {
    globalThis.fetch = originalFetch;
    hrana.db.close();
  }
});

test("oracle (workerd zero cross-request Promise caching): TursoHranaTelemetryStore skips DDL after init, recovers cleanly after schema failure, and stores zero Promise references", async () => {
  const hrana = makeSqliteHranaDouble();
  let failNextCall = true;
  try {
    const flakyStrictFetch = makeStrictWorkerdFetch(async (input, init) => {
      if (failNextCall) {
        failNextCall = false;
        return new Response("service unavailable", { status: 503 });
      }
      return hrana.fetchFn(input, init);
    });

    const store = new TursoHranaTelemetryStore(
      "https://fleet-host-telemetry-schema-recovery.turso.io",
      "tok-schema-recovery",
      flakyStrictFetch,
    );

    const assertNoPromiseFields = (phase: string) => {
      for (const [key, value] of Object.entries(store as unknown as Record<string, unknown>)) {
        assert.equal(
          value instanceof Promise || (typeof value === "object" && value !== null && "then" in value),
          false,
          `TursoHranaTelemetryStore must not retain Promise/thenable field '${key}' during ${phase}`,
        );
      }
    };

    assertNoPromiseFields("initial construction");

    // 1. First call fails during ensureSchema (HTTP 503); must reject cleanly and not poison future calls.
    await assert.rejects(
      () => store.latest("recovery-host"),
      /turso_telemetry_failed: HTTP 503/,
    );
    assertNoPromiseFields("post-failure");

    // 2. Second call retries ensureSchema and succeeds; DDL runs once.
    await store.ingest(makeSnapshot("recovery-host", "2027-01-02T05:20:00.000Z", 37));
    assertNoPromiseFields("post-first-ingest");

    const ddlCountAfterFirstSuccess = hrana.executedSql.filter((sql) =>
      /^\s*CREATE\s+(TABLE|INDEX)\s+IF\s+NOT\s+EXISTS/i.test(sql),
    ).length;
    assert.equal(ddlCountAfterFirstSuccess, 3, "DDL should execute all 3 statements exactly once on first success");

    // 3. Subsequent ingest, latest, history, and latestAll must NOT re-run DDL.
    await store.ingest(makeSnapshot("recovery-host", "2027-01-02T05:21:00.000Z", 41));
    assert.equal((await store.latest("recovery-host"))?.cpu?.total_util_pct, 41);
    assert.equal((await store.history("recovery-host", 10)).length, 2);
    assert.equal((await store.latestAll(["recovery-host"])).get("recovery-host")?.cpu?.total_util_pct, 41);
    assertNoPromiseFields("post-subsequent-calls");

    const ddlCountAfterSubsequent = hrana.executedSql.filter((sql) =>
      /^\s*CREATE\s+(TABLE|INDEX)\s+IF\s+NOT\s+EXISTS/i.test(sql),
    ).length;
    assert.equal(
      ddlCountAfterSubsequent,
      ddlCountAfterFirstSuccess,
      "schemaInitialized boolean must prevent re-running DDL after first successful initialization",
    );
  } finally {
    hrana.db.close();
  }
});
