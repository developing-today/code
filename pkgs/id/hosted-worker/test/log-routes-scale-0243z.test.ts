// Scale, routing, batch-vs-fallback read, and fleet lag aggregation tests for
// src/log-routes.ts (#20785).
// Uses in-memory node:sqlite via durableConsumerSql and a lightweight
// CommitOrderReader mock to verify high-volume poll/commit/seek flows and
// summarizeLogGroups edge cases.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { CONSUMER_SCHEMA, durableConsumerSql, type LogEntryRef } from "../src/log-consumers.ts";
import { FailClosed } from "../src/routing.ts";
import {
  MAX_POLL_WITH_BYTES,
  handleLogRoute,
  summarizeLogGroups,
  type LogGroupSnapshot,
  type LogRouteStore,
} from "../src/log-routes.ts";

function makeSql() {
  const db = new DatabaseSync(":memory:");
  for (const ddl of CONSUMER_SCHEMA) db.exec(ddl);
  return durableConsumerSql({
    exec(query: string, ...params: Array<string | number | null>) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  });
}

function makeStore(
  totalEvents: number,
  withBatchRange: boolean,
): LogRouteStore & { rangeCalls: number; pointCalls: number } {
  const entries: LogEntryRef[] = Array.from({ length: totalEvents }, (_, i) => ({
    offset: i + 1,
    author: `author-${i % 4}`,
    seq: i + 1,
    kind: i % 10 === 9 ? "fork" : "event",
  }));

  const store: LogRouteStore & { rangeCalls: number; pointCalls: number } = {
    rangeCalls: 0,
    pointCalls: 0,
    logOffsetsReady: () => true,
    logHead: () => totalEvents,
    logOffsetsAfter: (after: number, limit = 500) => entries.filter((e) => e.offset > after).slice(0, limit),
    async eventAt(author: string, seq: number) {
      store.pointCalls++;
      return { id: `${author}:${seq}`, bytes: new TextEncoder().encode(`${author}:${seq}`) };
    },
  };

  if (withBatchRange) {
    store.eventsInOffsetRange = async (from: number, to: number) => {
      store.rangeCalls++;
      const out = new Map<number, { id: string; bytes: Uint8Array }>();
      for (const e of entries) {
        if (e.offset >= from && e.offset <= to && e.kind === "event") {
          out.set(e.offset, { id: `batch:${e.offset}`, bytes: new TextEncoder().encode(`batch:${e.offset}`) });
        }
      }
      return out;
    };
  }
  return store;
}

async function callRoute(
  path: string,
  store: LogRouteStore,
  sql: ReturnType<typeof makeSql>,
  init: RequestInit = {},
  nowMs = 1_700_000_000_000,
) {
  const url = new URL(`https://worker.example${path}`);
  const req = new Request(url.toString(), init);
  // The route throws FailClosed; the worker renders it as
  // { error, message } with its status (src/worker.ts).
  try {
    return await handleLogRoute(req, url, store, sql, () => nowMs);
  } catch (e) {
    if (e instanceof FailClosed) {
      return new Response(JSON.stringify({ error: e.code, message: e.message }), { status: e.status });
    }
    throw e;
  }
}

test("non-/v1/log paths return null; group lifecycle, malformed paths, method/size/JSON guards fail closed", async () => {
  const sql = makeSql();
  const store = makeStore(10, true);

  assert.equal(await callRoute("/v1/other", store, sql), null);

  const headRes = await callRoute("/v1/log", store, sql);
  assert.ok(headRes);
  assert.equal(headRes.status, 200);
  assert.deepEqual(await headRes.json(), { head: 10, ready: true });

  const badEncoding = await callRoute("/v1/log/groups/%E0%A4%A", store, sql);
  assert.equal(badEncoding?.status, 400);
  assert.equal(((await badEncoding!.json()) as { error: string }).error, "invalid_group");

  const missingGroup = await callRoute("/v1/log/groups/missing", store, sql);
  assert.equal(missingGroup?.status, 404);
  assert.equal(((await missingGroup!.json()) as { error: string }).error, "unknown_group");

  // Create group -> 201, repeat -> 200
  const created = await callRoute("/v1/log/groups/indexer", store, sql, { method: "PUT", body: "{}" });
  assert.equal(created?.status, 201);
  const existing = await callRoute("/v1/log/groups/indexer", store, sql, { method: "PUT", body: "{}" });
  assert.equal(existing?.status, 200);

  // Wrong method on poll/commit/seek -> 405
  for (const action of ["poll", "commit", "seek"]) {
    const res = await callRoute(`/v1/log/groups/indexer/${action}`, store, sql, { method: "GET" });
    assert.equal(res?.status, 405);
    assert.equal(((await res!.json()) as { error: string }).error, "method_not_allowed");
  }

  // Body > 4096 bytes -> 413
  const bigBody = JSON.stringify({ pad: "x".repeat(4200) });
  const tooBig = await callRoute("/v1/log/groups/indexer/poll", store, sql, { method: "POST", body: bigBody });
  assert.equal(tooBig?.status, 413);
  assert.equal(((await tooBig!.json()) as { error: string }).error, "body_too_large");

  // Invalid JSON / non-object -> 400 invalid_json
  const badJson = await callRoute("/v1/log/groups/indexer/poll", store, sql, { method: "POST", body: "{bad" });
  assert.equal(badJson?.status, 400);
  assert.equal(((await badJson!.json()) as { error: string }).error, "invalid_json");

  // max > MAX_POLL_WITH_BYTES (64) -> 400 invalid_max
  const tooMany = await callRoute("/v1/log/groups/indexer/poll", store, sql, {
    method: "POST",
    body: JSON.stringify({ member: "w1", max: MAX_POLL_WITH_BYTES + 1, includeBytes: true }),
  });
  assert.equal(tooMany?.status, 400);
  assert.equal(((await tooMany!.json()) as { error: string }).error, "invalid_max");
});

test("poll with includeBytes uses eventsInOffsetRange batch path when present and falls back to eventAt when absent", async () => {
  const sqlBatch = makeSql();
  const batchStore = makeStore(120, true);
  await callRoute("/v1/log/groups/batch-reader", batchStore, sqlBatch, {
    method: "PUT",
    body: JSON.stringify({ from: 0 }),
  });

  const batchPoll = await callRoute("/v1/log/groups/batch-reader/poll", batchStore, sqlBatch, {
    method: "POST",
    body: JSON.stringify({ member: "worker-a", max: MAX_POLL_WITH_BYTES, includeBytes: true }),
  });
  assert.equal(batchPoll?.status, 200);
  const batchJson = (await batchPoll!.json()) as {
    status: string;
    lease_id: string;
    to: number;
    entries: Array<{ offset: number; kind: string; bytes?: string }>;
  };
  assert.equal(batchJson.status, "leased");
  assert.equal(batchJson.entries.length, MAX_POLL_WITH_BYTES);
  assert.equal(batchStore.rangeCalls, 1);
  assert.equal(batchStore.pointCalls, 0);

  for (const entry of batchJson.entries) {
    if (entry.kind === "fork") {
      assert.equal("bytes" in entry, false, "fork entries must omit base64 bytes");
    } else {
      assert.equal(typeof entry.bytes, "string");
      assert.equal(Buffer.from(entry.bytes!, "base64").toString("utf8"), `batch:${entry.offset}`);
    }
  }

  // Commit the leased range and verify cursor advances cleanly.
  const committed = await callRoute("/v1/log/groups/batch-reader/commit", batchStore, sqlBatch, {
    method: "POST",
    body: JSON.stringify({ member: "worker-a", lease_id: batchJson.lease_id, to: batchJson.to }),
  });
  assert.equal(committed?.status, 200);
  assert.deepEqual(await committed!.json(), { status: "committed", committed: MAX_POLL_WITH_BYTES });

  // Fallback store without eventsInOffsetRange reads each event via eventAt.
  const sqlFallback = makeSql();
  const fallbackStore = makeStore(20, false);
  await callRoute("/v1/log/groups/point-reader", fallbackStore, sqlFallback, {
    method: "PUT",
    body: JSON.stringify({ from: 0 }),
  });
  const pointPoll = await callRoute("/v1/log/groups/point-reader/poll", fallbackStore, sqlFallback, {
    method: "POST",
    body: JSON.stringify({ member: "worker-b", max: 15, includeBytes: true }),
  });
  assert.equal(pointPoll?.status, 200);
  const pointJson = (await pointPoll!.json()) as {
    entries: Array<{ kind: string; bytes?: string }>;
  };
  assert.equal(pointJson.entries.length, 15);
  assert.equal(fallbackStore.pointCalls, 14, "15 entries include 1 fork (offset 10) and 14 events");
});

test("summarizeLogGroups aggregates 500 consumer groups safely over active, expired, null, negative, and NaN fields", () => {
  const nowMs = 1_700_000_000_000;
  const groups: LogGroupSnapshot[] = [];
  for (let i = 0; i < 500; i++) {
    const lag = i % 5 === 0 ? 0 : i % 5 === 1 ? -10 : i % 5 === 2 ? Number.NaN : i;
    const leaseUntil = i % 3 === 0 ? nowMs + 10_000 : i % 3 === 1 ? nowMs - 5_000 : null;
    groups.push({
      group: `g-${i}`,
      committed: 100,
      head: 100 + (Number.isFinite(lag) ? lag : 0),
      lag,
      lease_holder: leaseUntil === null ? null : `holder-${i}`,
      lease_until: leaseUntil,
    });
  }

  const summary = summarizeLogGroups(groups, nowMs);
  assert.equal(summary.groupCount, 500);
  assert.equal(summary.activeLeases, 167); // i % 3 === 0 for i in 0..499
  assert.equal(summary.expiredLeases, 167); // i % 3 === 1 for i in 0..499
  assert.equal(summary.laggingGroups, 200); // i % 5 in {3, 4} -> 200 groups
  assert.equal(summary.maxLag, 499);
  assert.ok(summary.totalLag > 0);
});
