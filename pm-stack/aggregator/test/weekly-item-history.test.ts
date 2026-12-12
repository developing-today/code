import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ItemHistoryStore } from "../src/item-history.ts";
import { persistWeeklyItemHistory } from "../src/weekly-item-history.ts";
import { startWeeklyItemHistoryCapture } from "../src/server-schedulers.ts";
import type { ProjectPoolItem } from "../src/model.ts";

const W1 = "2026-10-05T00:00:00.000Z";
const dirs: string[] = [];

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function store(): Promise<ItemHistoryStore> {
  const dir = await mkdtemp(join(tmpdir(), "weekly-item-history-"));
  dirs.push(dir);
  return new ItemHistoryStore(join(dir, "history.jsonl"));
}

const item: ProjectPoolItem = {
  id: "PVTI_7",
  url: "https://github.com/orgs/developing-today/projects/4/views/1?pane=issue&itemId=7",
  projectUrl: "https://github.com/orgs/developing-today/projects/4",
  ref: "developing-today/code#7",
  repo: "developing-today/code",
  number: 7,
  issueUrl: "https://github.com/developing-today/code/issues/7",
  title: "weekly capture fixture",
  state: "open",
  contentKind: "issue",
  status: "In Progress",
  area: null,
  horizon: null,
  kind: null,
};

const input = {
  pool: [item],
  poolAvailable: true,
  anchorAt: W1,
  fetchedAt: "2026-10-12T01:00:00.000Z",
};

describe("persistWeeklyItemHistory", () => {
  test("stores the observed pool once under its stable weekly anchor", async () => {
    const history = await store();

    expect(await persistWeeklyItemHistory(history, input)).toBe(true);
    expect(await persistWeeklyItemHistory(history, { ...input, fetchedAt: "2026-10-12T01:05:00.000Z" })).toBe(false);
    expect(await history.readAll()).toEqual([
      {
        schemaVersion: 1,
        cutoffAt: W1,
        coverage: {
          source: "projects-pool",
          fetchedAt: input.fetchedAt,
          complete: true,
          unavailable: false,
        },
        items: [
          {
            ref: "developing-today/code#7",
            repo: "developing-today/code",
            number: 7,
            kind: "issue",
            state: "open",
            status: "In Progress",
            effort: null,
            blockedBy: [],
          },
        ],
      },
    ]);
  });

  test("stores unavailable pool as an incomplete gap, never an empty complete week", async () => {
    const history = await store();

    expect(await persistWeeklyItemHistory(history, { ...input, poolAvailable: false })).toBe(true);
    const [cutoff] = await history.readAll();
    expect(cutoff?.coverage).toEqual({
      source: "projects-pool",
      fetchedAt: input.fetchedAt,
      complete: false,
      unavailable: true,
    });
    expect(cutoff?.items).toEqual([]);
  });

  test("a later available pass supersedes an incomplete cutoff for the same anchor", async () => {
    const history = await store();

    expect(await persistWeeklyItemHistory(history, { ...input, poolAvailable: false })).toBe(true);
    expect(await persistWeeklyItemHistory(history, input)).toBe(true);
    expect(await persistWeeklyItemHistory(history, input)).toBe(false);
    const [cutoff] = await history.readAll();
    expect(cutoff?.coverage.complete).toBe(true);
    expect(cutoff?.items.map((captured) => captured.ref)).toEqual(["developing-today/code#7"]);
  });

  test("a failed append can retry with the same anchor and dedupes after success", async () => {
    const history = await store();
    let failOnce = true;
    const retryingStore = {
      append: async (cutoff: Parameters<ItemHistoryStore["append"]>[0]) => {
        if (failOnce) {
          failOnce = false;
          throw new Error("temporary disk failure");
        }
        return history.append(cutoff);
      },
    };

    await expect(persistWeeklyItemHistory(retryingStore, input)).rejects.toThrow("temporary disk failure");
    expect(await persistWeeklyItemHistory(retryingStore, input)).toBe(true);
    expect(await persistWeeklyItemHistory(retryingStore, input)).toBe(false);
    expect((await history.readAll()).map((cutoff) => cutoff.cutoffAt)).toEqual([W1]);
  });

  test("the scheduled startup pass persists the weekly cutoff and retries failed passes", async () => {
    const history = await store();
    let scheduledTick: (() => void) | undefined;
    let intervalMs = 0;
    let failOnce = true;
    let calls = 0;
    const timer = {} as ReturnType<typeof setInterval>;
    const runtime = startWeeklyItemHistoryCapture(
      async () => {
        calls += 1;
        if (failOnce) {
          failOnce = false;
          throw new Error("temporary source failure");
        }
        await persistWeeklyItemHistory(history, input);
      },
      {
        setInterval: (callback, delayMs) => {
          scheduledTick = callback;
          intervalMs = delayMs;
          return timer;
        },
        clearInterval: (stopped) => expect(stopped).toBe(timer),
      },
    );

    await runtime.runNow();
    expect(calls).toBe(1);
    expect(intervalMs).toBe(5 * 60_000);
    scheduledTick?.();
    await runtime.runNow();
    expect(calls).toBe(2);
    expect((await history.readAll()).map((cutoff) => cutoff.cutoffAt)).toEqual([W1]);
    runtime.stop();
  });
});
