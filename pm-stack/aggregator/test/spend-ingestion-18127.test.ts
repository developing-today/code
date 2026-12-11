// #18127 (follow-on of #4825): production rollup ingestion. Oracles:
// the opt-in gate (disabled tick performs NO export reads and NO
// store append), the suppression rule (missing / stale / error /
// not-ok-coverage exports append NOTHING — a failed source is never
// an empty feed), and the happy path through the real pipeline
// (usage + bindings + pool exports → attribution → buildSpendRollups
// → SpendRollupStore), including the coverage rule: a calendar window
// is "complete" only when the intersection of the three exports' ok
// coverage windows covers it whole, and a re-tick over the same
// exports is a skipped-identical no-op under the store's
// immutability rules.
import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  ingestSpendRollupsOnce,
  productionSpendIngestion,
  spendIngestionConfig,
  spendIngestionEnabled,
  SPEND_INGESTION_ENABLED_ENV,
  type SpendIngestionConfig,
} from "../src/spend-ingestion.ts";
import { SpendRollupStore, type SpendRollup } from "../src/spend-rollups.ts";

const NOW = Date.parse("2026-12-08T03:00:00Z");

const cfg = (over: Partial<SpendIngestionConfig> = {}): SpendIngestionConfig => ({
  enabled: true,
  usageExportPath: "/exports/usage.json",
  bindingsExportPath: "/exports/bindings.json",
  poolExportPath: "/exports/pool.json",
  maxExportAgeMs: 2 * 60 * 60 * 1000,
  ...over,
});

function usageDoc(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    service: "opencode",
    source: "file-export/opencode-usage-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:45:00Z",
    windowHours: 200,
    sessions: [
      {
        id: "ses_root",
        parentId: null,
        directory: "/home/user/git/code",
        model: { id: "workhorse", providerID: "meta" },
        tokens: { input: 100, output: 10, reasoning: 0, cacheRead: 0, cacheWrite: 0 },
        timeCreated: "2026-12-03T11:00:00Z",
        timeUpdated: "2026-12-03T12:00:00Z",
      },
      {
        id: "ses_child",
        parentId: "ses_root",
        directory: "/home/user/git/code",
        model: { id: "workhorse", providerID: "meta" },
        tokens: { input: 10, output: 0, reasoning: 0, cacheRead: 0, cacheWrite: 0 },
        timeCreated: "2026-12-03T11:30:00Z",
        timeUpdated: "2026-12-03T12:00:00Z",
      },
    ],
    ...over,
  };
}

function bindingsDoc(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    kind: "queue-bindings-export/v1",
    version: 1,
    service: "fleet-queue",
    source: "file-export/queue-bindings-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:50:00Z",
    coverage: { windowStart: "2026-11-29T00:00:00Z", windowEnd: "2026-12-08T03:00:00Z", ok: true },
    bindings: [{ sessionId: "ses_root", taskId: "task-1", issueRef: "developing-today/code#18127" }],
    ...over,
  };
}

function poolDoc(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    kind: "queue-pool-export/v1",
    version: 1,
    service: "fleet-queue",
    source: "file-export/queue-bindings-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:50:00Z",
    coverage: { windowStart: "2026-11-29T00:00:00Z", windowEnd: "2026-12-08T03:00:00Z", ok: true },
    items: [
      {
        id: "PVTI_epic",
        ref: "developing-today/code#1184",
        repo: "developing-today/code",
        number: 1184,
        contentKind: "issue",
        kind: "Epic",
        status: null,
        area: null,
        horizon: null,
      },
      {
        id: "PVTI_issue",
        ref: "developing-today/code#18127",
        repo: "developing-today/code",
        number: 18127,
        contentKind: "issue",
        kind: "Task",
        status: null,
        area: null,
        horizon: null,
        parentRef: "developing-today/code#1184",
        epicRef: "developing-today/code#1184",
      },
    ],
    ...over,
  };
}

function reader(docs: Record<string, unknown>): (path: string) => Promise<string> {
  return async (path: string) => {
    const doc =
      path === "/exports/usage.json" ? docs.usage : path === "/exports/bindings.json" ? docs.bindings : docs.pool;
    if (doc === undefined) {
      const e = new Error(`ENOENT: ${path}`) as NodeJS.ErrnoException;
      e.code = "ENOENT";
      throw e;
    }
    return JSON.stringify(doc);
  };
}

const goodDocs = () => ({ usage: usageDoc(), bindings: bindingsDoc(), pool: poolDoc() });

function countingAppend() {
  const calls: unknown[][] = [];
  return {
    calls,
    appendRollups: async (records: readonly unknown[]) => {
      calls.push([...records]);
      return { appended: records.length, skippedIdentical: 0 };
    },
  };
}

describe("spend ingestion gate (#18127)", () => {
  test("enabled only on an explicit opt-in", () => {
    expect(spendIngestionEnabled({})).toBe(false);
    expect(spendIngestionEnabled({ [SPEND_INGESTION_ENABLED_ENV]: "0" })).toBe(false);
    expect(spendIngestionEnabled({ [SPEND_INGESTION_ENABLED_ENV]: "yes" })).toBe(false);
    expect(spendIngestionEnabled({ [SPEND_INGESTION_ENABLED_ENV]: "1" })).toBe(true);
    expect(spendIngestionEnabled({ [SPEND_INGESTION_ENABLED_ENV]: " TRUE " })).toBe(true);
  });

  test("no production tick is built while the gate is off", () => {
    const store = { append: async () => ({ appended: 0, skippedIdentical: 0 }) };
    expect(productionSpendIngestion({}, store, "/home/test")).toBeUndefined();
    expect(productionSpendIngestion({ [SPEND_INGESTION_ENABLED_ENV]: "1" }, store, "/home/test")).toBeDefined();
  });

  test("config defaults point at the atlas export documents", () => {
    const c = spendIngestionConfig({}, "/home/test");
    expect(c.usageExportPath).toBe("/home/test/atlas/opencode-usage-export/latest.json");
    expect(c.bindingsExportPath).toBe("/home/test/atlas/queue-bindings-export/latest.json");
    expect(c.poolExportPath).toBe("/home/test/atlas/queue-bindings-export/pool-latest.json");
  });

  test("a disabled tick performs no reads and no append", async () => {
    let reads = 0;
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg({ enabled: false }), {
      readTextFile: async () => {
        reads += 1;
        throw new Error("must not be called");
      },
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("disabled");
    expect(reads).toBe(0);
    expect(calls).toHaveLength(0);
  });
});

describe("spend ingestion suppression (#18127)", () => {
  test("a missing usage export appends nothing", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({ bindings: bindingsDoc(), pool: poolDoc() }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("missing");
    expect(result.appended).toBe(0);
    expect(calls).toHaveLength(0);
  });

  test("a missing bindings export appends nothing", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({ usage: usageDoc(), pool: poolDoc() }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("missing");
    expect(calls).toHaveLength(0);
  });

  test("a usage failure document is an error, never an empty feed", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({
        ...goodDocs(),
        usage: {
          service: "opencode",
          status: "store-stale",
          attemptedAt: "2026-12-08T02:45:00Z",
          detail: "no live store",
        },
      }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("error");
    expect(calls).toHaveLength(0);
  });

  test("a stale export appends nothing", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({ ...goodDocs(), bindings: bindingsDoc({ measuredAt: "2026-12-07T00:00:00Z" }) }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("error");
    expect(result.detail).toContain("stale");
    expect(calls).toHaveLength(0);
  });

  test("a coverage block that does not assert ok appends nothing", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({
        ...goodDocs(),
        pool: poolDoc({
          coverage: { windowStart: "2026-11-29T00:00:00Z", windowEnd: "2026-12-08T03:00:00Z", ok: false },
        }),
      }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("error");
    expect(result.detail).toContain("pool export");
    expect(calls).toHaveLength(0);
  });
});

describe("spend ingestion happy path (#18127)", () => {
  test("exports → attribution → rollups appended to the real store; re-tick is a no-op", async () => {
    const dir = await mkdtemp(join(tmpdir(), "spend-ingestion-18127-"));
    try {
      const store = new SpendRollupStore(dir);
      const deps = {
        readTextFile: reader(goodDocs()),
        appendRollups: (records: readonly SpendRollup[]) => store.append(records),
        now: () => NOW,
      };
      const first = await ingestSpendRollupsOnce(cfg(), deps);
      expect(first.status).toBe("ok");
      expect(first.sessions).toBe(2);
      expect(first.appended).toBe(2);

      const stored = await store.readAll();
      expect(stored).toHaveLength(2);
      const week = stored.find((r) => r.windowKind === "week")!;
      // The root group folds the child session in: 110 + 10 tokens on
      // the meta pool, attributed via the queue binding to the epic.
      expect(week.scopeKind).toBe("epic");
      expect(week.scopeId).toBe("developing-today/code#1184");
      expect(week.unit).toBe("tokens");
      expect(week.pool).toBe("meta");
      expect(week.value).toBe(120);
      // The intersection of the three ok coverage windows covers the
      // whole calendar week — and only the week, not the month.
      expect(week.coverage).toBe("complete");
      const month = stored.find((r) => r.windowKind === "month")!;
      expect(month.coverage).toBe("partial");
      expect(month.value).toBe(120);

      const second = await ingestSpendRollupsOnce(cfg(), deps);
      expect(second.status).toBe("ok");
      expect(second.appended).toBe(0);
      expect(second.skippedIdentical).toBe(2);
      expect(await store.readAll()).toHaveLength(2);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  test("an unbound session lands in the unattributed scope, never dropped", async () => {
    const { calls, appendRollups } = countingAppend();
    const result = await ingestSpendRollupsOnce(cfg(), {
      readTextFile: reader({ ...goodDocs(), bindings: bindingsDoc({ bindings: [] }) }),
      appendRollups,
      now: () => NOW,
    });
    expect(result.status).toBe("ok");
    const records = calls[0] as Array<{ scopeKind: string; value: number }>;
    expect(records.length).toBeGreaterThan(0);
    expect(records.every((r) => r.scopeKind === "unattributed")).toBe(true);
    expect(records[0]!.value).toBe(120);
  });
});
