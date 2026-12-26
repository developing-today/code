import assert from "node:assert/strict";
import test from "node:test";
import {
  MAX_POLL_WITH_BYTES,
  handleLogRoute,
  summarizeLogGroups,
  type LogGroupSnapshot,
  type LogRouteStore,
} from "../src/log-routes.ts";
import { FailClosed } from "../src/routing.ts";
import type { ConsumerSql } from "../src/log-consumers.ts";

const NOOP_SQL: ConsumerSql = {
  exec() {
    return { toArray: () => [] };
  },
};

const STUB_STORE: LogRouteStore = {
  async logHead() {
    return 42;
  },
  async logOffsetsReady() {
    return true;
  },
  async readCommitOrder() {
    return [];
  },
  async eventAt() {
    return null;
  },
};

test("summarizeLogGroups aggregates 5,000 consumer group snapshots and exact lease expiry boundaries", () => {
  assert.equal(MAX_POLL_WITH_BYTES, 64);
  assert.deepEqual(summarizeLogGroups([], 10_000), {
    groupCount: 0,
    totalLag: 0,
    maxLag: 0,
    laggingGroups: 0,
    activeLeases: 0,
    expiredLeases: 0,
  });

  const nowMs = 1_766_700_000_000;
  const groups: LogGroupSnapshot[] = Array.from({ length: 5_000 }, (_, i) => {
    const mod = i % 5;
    return {
      group: `g-${i}`,
      committed: 100,
      head: 100 + (mod === 0 ? 0 : mod * 10),
      lag: mod === 0 ? -5 : mod === 4 ? Number.NaN : mod * 10,
      lease_holder: mod === 0 ? null : `m-${i}`,
      lease_until:
        mod === 0
          ? null
          : mod === 1
            ? nowMs + 1
            : mod === 2
              ? nowMs
              : mod === 3
                ? nowMs - 1
                : Number.POSITIVE_INFINITY,
    };
  });

  const summary = summarizeLogGroups(groups, nowMs);
  assert.equal(summary.groupCount, 5_000);
  // mod 1 (10) + mod 2 (20) + mod 3 (30) => 60 * 1,000 = 60,000; mod 0 (-5) and mod 4 (NaN) clamp to 0.
  assert.equal(summary.totalLag, 60_000);
  assert.equal(summary.maxLag, 30);
  assert.equal(summary.laggingGroups, 3_000);
  // Only mod 1 has finite lease_until > nowMs; mod 2 (=== nowMs) and mod 3 (< nowMs) are expired.
  assert.equal(summary.activeLeases, 1_000);
  assert.equal(summary.expiredLeases, 2_000);
});

test("handleLogRoute returns null for unrelated paths and enforces FailClosed request guardrails", async () => {
  const ignored = await handleLogRoute(
    new Request("https://id.developing.today/v1/other"),
    new URL("https://id.developing.today/v1/other"),
    STUB_STORE,
    NOOP_SQL,
  );
  assert.equal(ignored, null);

  const headRes = await handleLogRoute(
    new Request("https://id.developing.today/v1/log"),
    new URL("https://id.developing.today/v1/log"),
    STUB_STORE,
    NOOP_SQL,
  );
  assert.ok(headRes !== null);
  assert.equal(headRes.status, 200);
  assert.deepEqual(await headRes.json(), { head: 42, ready: true });

  await assert.rejects(
    () =>
      handleLogRoute(
        new Request("https://id.developing.today/v1/log/groups/a/b/c"),
        new URL("https://id.developing.today/v1/log/groups/a/b/c"),
        STUB_STORE,
        NOOP_SQL,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 404 && err.code === "not_found",
  );

  await assert.rejects(
    () =>
      handleLogRoute(
        new Request("https://id.developing.today/v1/log/groups/%E0%A4%A"),
        new URL("https://id.developing.today/v1/log/groups/%E0%A4%A"),
        STUB_STORE,
        NOOP_SQL,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_group",
  );

  await assert.rejects(
    () =>
      handleLogRoute(
        new Request("https://id.developing.today/v1/log/groups/alpha/poll", { method: "GET" }),
        new URL("https://id.developing.today/v1/log/groups/alpha/poll"),
        STUB_STORE,
        NOOP_SQL,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 405 && err.code === "method_not_allowed",
  );

  await assert.rejects(
    () =>
      handleLogRoute(
        new Request("https://id.developing.today/v1/log/groups/alpha/poll", {
          method: "POST",
          body: JSON.stringify({ member: "m1", max: MAX_POLL_WITH_BYTES + 1 }),
        }),
        new URL("https://id.developing.today/v1/log/groups/alpha/poll"),
        STUB_STORE,
        NOOP_SQL,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_max",
  );

  await assert.rejects(
    () =>
      handleLogRoute(
        new Request("https://id.developing.today/v1/log/groups/alpha/poll", {
          method: "POST",
          body: JSON.stringify({ pad: "x".repeat(4_200) }),
        }),
        new URL("https://id.developing.today/v1/log/groups/alpha/poll"),
        STUB_STORE,
        NOOP_SQL,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 413 && err.code === "body_too_large",
  );
});
