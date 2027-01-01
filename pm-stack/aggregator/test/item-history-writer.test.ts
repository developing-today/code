import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  captureWeeklyItemHistory,
  weeklyItemHistoryCutoff,
  type ItemHistoryWriterStore,
} from "../src/item-history-writer.ts";
import { ItemHistoryStore, weeklyTransitions, type ItemHistoryCutoff } from "../src/item-history.ts";
import { computeCoverage, nextCoverageSnapshot, type CoverageSnapshotFile } from "../src/coverage.ts";
import { importWithFixtureSource } from "./import-with-fixture-source.ts";
import type { ProjectPoolItem } from "../src/model.ts";

const { coverageSnapshot } = await importWithFixtureSource(() => import("../src/server-wiring.ts"));

const REPO = "developing-today/code";
const ANCHOR = "2026-10-05T00:00:00.000Z";
const BOUNDARY = "2026-10-12T00:00:00.000Z"; // ANCHOR + 7 days
const FETCHED = "2026-10-13T00:00:00.000Z";

function poolItem(number: number, partial: Partial<ProjectPoolItem> = {}): ProjectPoolItem {
  return {
    id: `PVTI_${number}`,
    url: `https://github.com/orgs/developing-today/projects/4/views/1?pane=issue&itemId=${number}`,
    projectUrl: "https://github.com/orgs/developing-today/projects/4",
    ref: `${REPO}#${number}`,
    repo: REPO,
    number,
    issueUrl: `https://github.com/${REPO}/issues/${number}`,
    title: `item ${number}`,
    state: "open",
    contentKind: "issue",
    status: null,
    area: null,
    horizon: null,
    kind: null,
    ...partial,
  };
}

function snapshot(anchorAt: string, when = new Date(FETCHED)): CoverageSnapshotFile {
  const current = computeCoverage(null, [], when);
  return { baseline: null, current, weekly: current, anchorAt };
}

async function tmpStore(): Promise<{ store: ItemHistoryStore; file: string; dir: string }> {
  const dir = await mkdtemp(join(tmpdir(), "be718-ih-"));
  const file = join(dir, "item-history.jsonl");
  return { store: new ItemHistoryStore(file), file, dir };
}

async function readCutoffs(file: string): Promise<ItemHistoryCutoff[]> {
  return new ItemHistoryStore(file).readAll();
}

describe("weeklyItemHistoryCutoff", () => {
  test("first anchor is the baseline cutoff", () => {
    const next = snapshot(ANCHOR);
    expect(weeklyItemHistoryCutoff(null, next)).toBe(ANCHOR);
  });

  test("same week captures nothing", () => {
    const stored = snapshot(ANCHOR);
    const now = new Date("2026-10-08T00:00:00Z");
    const next = nextCoverageSnapshot(stored, computeCoverage(null, [], now), now);
    expect(weeklyItemHistoryCutoff(stored, next)).toBeNull();
  });

  test("rotation captures the nominal week boundary, not now", () => {
    const stored = snapshot(ANCHOR);
    const now = new Date("2026-10-13T09:30:00Z");
    const next = nextCoverageSnapshot(stored, computeCoverage(null, [], now), now);
    expect(next.anchorAt).toBe("2026-10-13T09:30:00.000Z");
    expect(weeklyItemHistoryCutoff(stored, next)).toBe(BOUNDARY);
  });

  test("rotation from a poisoned anchor falls back to the new anchor", () => {
    const stored = snapshot("2026-02-30T00:00:00Z");
    const now = new Date("2026-10-21T09:30:00Z");
    const next = nextCoverageSnapshot(stored, computeCoverage(null, [], now), now);
    expect(weeklyItemHistoryCutoff(stored, next)).toBe(next.anchorAt ?? null);
  });
});

describe("captureWeeklyItemHistory", () => {
  test("scheduled capture persists the pool at the cutoff", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const result = await captureWeeklyItemHistory(store, {
        pool: [poolItem(7), poolItem(8, { state: "closed" })],
        poolAvailable: true,
        cutoffAt: BOUNDARY,
        fetchedAt: FETCHED,
      });
      expect(result).toEqual({ cutoffAt: BOUNDARY, appended: true, attempts: 1, error: null });
      const cutoffs = await readCutoffs(file);
      expect(cutoffs).toHaveLength(1);
      expect(cutoffs[0]!.cutoffAt).toBe(BOUNDARY);
      expect(cutoffs[0]!.coverage).toEqual({
        source: "projects-pool",
        fetchedAt: FETCHED,
        complete: true,
        unavailable: false,
      });
      expect(cutoffs[0]!.items.map((i) => i.ref)).toEqual([`${REPO}#7`, `${REPO}#8`]);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("duplicate retry for the same cutoff appends nothing", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const input = {
        pool: [poolItem(7)],
        poolAvailable: true,
        cutoffAt: BOUNDARY,
        fetchedAt: FETCHED,
      };
      expect((await captureWeeklyItemHistory(store, input)).appended).toBe(true);
      const retry = await captureWeeklyItemHistory(store, input);
      expect(retry.appended).toBe(false);
      expect(retry.error).toBeNull();
      expect(await readCutoffs(file)).toHaveLength(1);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("transient store failure retries with the same cutoff and succeeds", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      let calls = 0;
      const flaky: ItemHistoryWriterStore = {
        async append(cutoff) {
          calls++;
          if (calls === 1) throw new Error("disk hiccup");
          return store.append(cutoff);
        },
      };
      const result = await captureWeeklyItemHistory(flaky, {
        pool: [poolItem(7)],
        poolAvailable: true,
        cutoffAt: BOUNDARY,
        fetchedAt: FETCHED,
      });
      expect(result.appended).toBe(true);
      expect(result.attempts).toBe(2);
      expect(result.error).toBeNull();
      expect(await readCutoffs(file)).toHaveLength(1);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("persistent store failure reports the error instead of claiming success", async () => {
    const failing: ItemHistoryWriterStore = {
      async append() {
        throw new Error("disk gone");
      },
    };
    const result = await captureWeeklyItemHistory(
      failing,
      { pool: [poolItem(7)], poolAvailable: true, cutoffAt: BOUNDARY, fetchedAt: FETCHED },
      2,
    );
    expect(result).toEqual({ cutoffAt: BOUNDARY, appended: false, attempts: 2, error: "disk gone" });
  });

  test("unavailable pool is recorded incomplete, never as a zero week", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const baseline = await captureWeeklyItemHistory(store, {
        pool: [poolItem(7)],
        poolAvailable: true,
        cutoffAt: ANCHOR,
        fetchedAt: ANCHOR,
      });
      expect(baseline.appended).toBe(true);
      const result = await captureWeeklyItemHistory(store, {
        pool: [],
        poolAvailable: false,
        cutoffAt: BOUNDARY,
        fetchedAt: FETCHED,
      });
      expect(result.appended).toBe(true);
      const cutoffs = await readCutoffs(file);
      expect(cutoffs).toHaveLength(2);
      expect(cutoffs[1]!.coverage).toEqual({
        source: "projects-pool",
        fetchedAt: FETCHED,
        complete: false,
        unavailable: true,
      });
      expect(cutoffs[1]!.items).toEqual([]);
      // The incomplete cutoff contributes no week: no fabricated
      // zero-completion week appears in the throughput series.
      expect(weeklyTransitions(cutoffs)).toEqual([]);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});

describe("coverageSnapshot weekly writer wiring", () => {
  function memoryCoverageStore(initial: CoverageSnapshotFile | null) {
    let current = initial;
    return {
      store: {
        async read() {
          return current;
        },
        async write(next: CoverageSnapshotFile) {
          current = next;
        },
      },
      get() {
        return current;
      },
    };
  }

  test("rotation persists the new anchor and captures the boundary cutoff", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const coverage = memoryCoverageStore(snapshot(ANCHOR));
      const out = await coverageSnapshot(null, [poolItem(7)], true, {
        coverageStore: coverage.store,
        itemHistoryStore: store,
      });
      expect(out.anchorAt).not.toBe(ANCHOR);
      expect(coverage.get()?.anchorAt).toBe(out.anchorAt);
      const cutoffs = await readCutoffs(file);
      expect(cutoffs).toHaveLength(1);
      expect(cutoffs[0]!.cutoffAt).toBe(BOUNDARY);
      expect(cutoffs[0]!.items.map((i) => i.ref)).toEqual([`${REPO}#7`]);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("same-week call captures nothing and persists normally", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const coverage = memoryCoverageStore(snapshot(new Date().toISOString()));
      const out = await coverageSnapshot(null, [poolItem(7)], true, {
        coverageStore: coverage.store,
        itemHistoryStore: store,
      });
      expect(out.anchorAt).toBe(coverage.get()?.anchorAt);
      expect(await readCutoffs(file)).toHaveLength(0);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("writer failure defers the rotation so the next request retries the same cutoff", async () => {
    const { store, file, dir } = await tmpStore();
    try {
      const coverage = memoryCoverageStore(snapshot(ANCHOR));
      const failing: ItemHistoryWriterStore = {
        async append() {
          throw new Error("disk gone");
        },
      };
      const out = await coverageSnapshot(null, [poolItem(7)], true, {
        coverageStore: coverage.store,
        itemHistoryStore: failing,
      });
      // Rotation deferred: the returned snapshot and the persisted
      // file both keep the old anchor, so the retry re-derives the
      // same nominal boundary cutoff.
      expect(out.anchorAt).toBe(ANCHOR);
      expect(coverage.get()?.anchorAt).toBe(ANCHOR);
      expect(await readCutoffs(file)).toHaveLength(0);
      // Retry with a working store captures the SAME cutoff.
      const retry = await coverageSnapshot(null, [poolItem(7)], true, {
        coverageStore: coverage.store,
        itemHistoryStore: store,
      });
      expect(retry.anchorAt).not.toBe(ANCHOR);
      const cutoffs = await readCutoffs(file);
      expect(cutoffs).toHaveLength(1);
      expect(cutoffs[0]!.cutoffAt).toBe(BOUNDARY);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});
