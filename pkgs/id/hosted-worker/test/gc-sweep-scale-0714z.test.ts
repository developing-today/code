// Cloud scale, guard, and observability invariants for GcSweeper (#5199, #12806).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_GRACE_MS,
  GC_SCHEMA_STATEMENTS,
  GcSweeper,
  isTerminalCandidateState,
  summarizeSweepResult,
  type CandidateState,
  type GcObjectPlane,
  type SweepResult,
} from "../src/gc-sweep.ts";
import { FailClosed } from "../src/routing.ts";
import type { Partition, ReferenceStore } from "../src/references.ts";
import type { ReferenceIndex } from "../src/reference-index.ts";

const US_PUBLIC: Partition = { jurisdiction: "us", tier: "public" };
const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };
const EU_RESTRICTED: Partition = { jurisdiction: "eu", tier: "tenant-restricted" };
const US_STAGING: Partition = { jurisdiction: "us", tier: "staging" };

function recordingSql() {
  const statements: string[] = [];
  return {
    statements,
    exec(sql: string) {
      statements.push(sql);
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function fakeIndex(partition: Partition): ReferenceIndex {
  return { partition } as unknown as ReferenceIndex;
}

function fakeAdapter(partition: Partition): GcObjectPlane {
  return {
    partition,
    async deleteReplica() {
      return { deleted: true };
    },
  };
}

function fakeStore(partition: Partition): ReferenceStore {
  return { partition } as unknown as ReferenceStore;
}

test("GcSweeper constructor fails closed on staging tier, partition mismatches, bad grace, and empty locator", () => {
  const sql = recordingSql();

  assert.throws(
    () =>
      new GcSweeper(sql, {
        partition: US_STAGING,
        index: fakeIndex(US_STAGING),
        adapter: fakeAdapter(US_STAGING),
        locator: "r2/us-staging",
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "gc_staging_partition",
  );

  assert.throws(
    () =>
      new GcSweeper(sql, {
        partition: US_PRIVATE,
        index: fakeIndex(EU_RESTRICTED),
        adapter: fakeAdapter(US_PRIVATE),
        locator: "r2/us-private",
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "gc_index_partition_mismatch",
  );

  assert.throws(
    () =>
      new GcSweeper(sql, {
        partition: US_PRIVATE,
        index: fakeIndex(US_PRIVATE),
        adapter: fakeAdapter(EU_RESTRICTED),
        locator: "r2/us-private",
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "gc_adapter_partition_mismatch",
  );

  for (const badGrace of [-1, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    assert.throws(
      () =>
        new GcSweeper(sql, {
          partition: US_PRIVATE,
          index: fakeIndex(US_PRIVATE),
          adapter: fakeAdapter(US_PRIVATE),
          locator: "r2/us-private",
          policy: { graceMs: badGrace },
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_invalid_grace",
    );
  }

  for (const badLocator of ["", "   ", "\t\n"]) {
    assert.throws(
      () =>
        new GcSweeper(sql, {
          partition: US_PRIVATE,
          index: fakeIndex(US_PRIVATE),
          adapter: fakeAdapter(US_PRIVATE),
          locator: badLocator,
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_invalid_locator",
    );
  }
});

test("GcSweeper default policy grace periods and zero-grace override match partition tiers", () => {
  const sql = recordingSql();
  const pub = new GcSweeper(sql, {
    partition: US_PUBLIC,
    index: fakeIndex(US_PUBLIC),
    adapter: fakeAdapter(US_PUBLIC),
    locator: "r2/us-public",
  });
  const priv = new GcSweeper(sql, {
    partition: US_PRIVATE,
    index: fakeIndex(US_PRIVATE),
    adapter: fakeAdapter(US_PRIVATE),
    locator: "r2/us-private",
  });
  const restricted = new GcSweeper(sql, {
    partition: EU_RESTRICTED,
    index: fakeIndex(EU_RESTRICTED),
    adapter: fakeAdapter(EU_RESTRICTED),
    locator: "r2/eu-restricted",
    policy: { graceMs: 0, soleReferencerErasure: true },
  });

  assert.equal(pub.policy.graceMs, DEFAULT_GRACE_MS["public"]);
  assert.equal(priv.policy.graceMs, DEFAULT_GRACE_MS["tenant-private"]);
  assert.equal(priv.policy.soleReferencerErasure, false);
  assert.equal(restricted.policy.graceMs, 0);
  assert.equal(restricted.policy.soleReferencerErasure, true);

  pub.ensureSchema();
  assert.equal(sql.statements.length, GC_SCHEMA_STATEMENTS.length + 1);
  assert.ok(sql.statements[sql.statements.length - 1]?.includes("INSERT OR IGNORE INTO gc_sequence"));
});

test("isTerminalCandidateState and summarizeSweepResult scale cleanly across 10,000 candidates", () => {
  const states: Record<CandidateState, boolean> = {
    candidate: false,
    live: false,
    fenced: true,
    deleted: true,
  };
  for (const [state, expected] of Object.entries(states)) {
    assert.equal(isTerminalCandidateState(state as CandidateState), expected);
  }

  const waitingOnly: SweepResult = {
    rescued: [],
    deleted: [],
    waiting: Array.from({ length: 1_000 }, (_, i) => `wait-${i}`),
  };
  assert.deepEqual(summarizeSweepResult(waitingOnly), {
    total: 1_000,
    rescued: 0,
    deleted: 0,
    waiting: 1_000,
    deletionRate: 0,
  });

  const large: SweepResult = {
    rescued: Array.from({ length: 2_500 }, (_, i) => `res-${i}`),
    deleted: Array.from({ length: 5_000 }, (_, i) => `del-${i}`),
    waiting: Array.from({ length: 2_500 }, (_, i) => `wait-${i}`),
  };
  const summary = summarizeSweepResult(large);
  assert.equal(summary.total, 10_000);
  assert.equal(summary.rescued, 2_500);
  assert.equal(summary.deleted, 5_000);
  assert.equal(summary.waiting, 2_500);
  assert.ok(Math.abs(summary.deletionRate - 5_000 / 7_500) < 1e-12);
});

test("sweep and sweepDue reject empty or cross-partition authoritative store lists", async () => {
  const sql = recordingSql();
  const sweeper = new GcSweeper(sql, {
    partition: US_PRIVATE,
    index: fakeIndex(US_PRIVATE),
    adapter: fakeAdapter(US_PRIVATE),
    locator: "r2/us-private",
  });

  await assert.rejects(
    () => sweeper.sweep([]),
    (err: unknown) => err instanceof FailClosed && err.code === "gc_no_authoritative_dbs",
  );
  await assert.rejects(
    () => sweeper.sweepDue([]),
    (err: unknown) => err instanceof FailClosed && err.code === "gc_no_authoritative_dbs",
  );
  await assert.rejects(
    () => sweeper.sweep([fakeStore(EU_RESTRICTED)]),
    (err: unknown) => err instanceof FailClosed,
  );
});
