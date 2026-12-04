import { describe, expect, test } from "bun:test";
import {
  backfillQuotaCurrentToRemote,
  parseQuotaCurrentBackfillFile,
  type QuotaCurrentEntryRow,
  type QuotaCurrentRemote,
  type QuotaCurrentSnapshot,
  type QuotaCurrentWindowRow,
} from "../src/quota-current-backfill.ts";

const GENERATED_AT = "2026-11-30T12:00:00Z";

interface TestWindow {
  name: string;
  value: number | null;
  pctOfLimit: number | null;
  valueLabel: string | null;
  windowSeconds: number | null;
  resetsAt: string | null;
  measuredAt: string;
  source: string;
  state: string;
}

interface TestProvider {
  providerId: string;
  providerName: string;
  serviceId: string;
  state: string;
  measuredAt: string;
  source: string;
  windows: TestWindow[];
  usage?: unknown;
}

function provider(providerId: string, value: number | null = 40, serviceId = "claude"): TestProvider {
  return {
    providerId,
    providerName: `Provider ${providerId}`,
    serviceId,
    state: "ok",
    measuredAt: "2026-11-30T11:59:00Z",
    source: "gatherer",
    windows: [
      {
        name: "5h",
        value,
        pctOfLimit: value === null ? null : 0.4,
        valueLabel: null,
        windowSeconds: 18_000,
        resetsAt: "2026-11-30T17:00:00Z",
        measuredAt: "2026-11-30T11:59:00Z",
        source: "gatherer",
        state: "ok",
      },
    ],
  };
}

function doc(providers: unknown[]) {
  return { version: 1, generatedAt: GENERATED_AT, providers };
}

function snapshot(providers: unknown[]): QuotaCurrentSnapshot {
  return parseQuotaCurrentBackfillFile(doc(providers));
}

function remoteWith(initial: QuotaCurrentSnapshot, calls: string[] = []): QuotaCurrentRemote {
  const state: QuotaCurrentSnapshot = {
    generatedAt: initial.generatedAt,
    entries: [...initial.entries],
    windows: [...initial.windows],
  };
  return {
    async loadAll() {
      return {
        generatedAt: state.generatedAt,
        entries: state.entries.map((row) => ({ ...row })),
        windows: state.windows.map((row) => ({ ...row })),
      };
    },
    async insertEntries(rows: readonly QuotaCurrentEntryRow[]) {
      calls.push("entries");
      state.entries.push(...rows.map((row) => ({ ...row })));
    },
    async insertWindows(rows: readonly QuotaCurrentWindowRow[]) {
      calls.push("windows");
      state.windows.push(...rows.map((row) => ({ ...row })));
    },
  };
}

describe("agg_quota_current backfill", () => {
  test("dry-run plans the key-keyed union and preserves remote-only rows", async () => {
    const remote = remoteWith(snapshot([provider("remote-only")]));
    const report = await backfillQuotaCurrentToRemote(
      snapshot([provider("file-only"), provider("remote-only")]),
      remote,
      false,
    );

    expect(report).toMatchObject({
      mode: "dry-run",
      sourceCount: 2,
      sourceWindowCount: 2,
      alreadyPresent: 1,
      windowsAlreadyPresent: 1,
      imported: 1,
      windowsImported: 1,
      verified: false,
    });
    expect(report.conflictingKeys).toEqual([]);
    expect(report.conflictingWindowKeys).toEqual([]);
    const after = await remote.loadAll();
    expect(after.entries.map(({ providerId }) => providerId)).toEqual(["remote-only"]);
  });

  test("does not write any rows when a key has different content", async () => {
    const remote = remoteWith(snapshot([provider("same", 41)]));
    const report = await backfillQuotaCurrentToRemote(snapshot([provider("new"), provider("same", 40)]), remote, true);

    expect(report.conflictingKeys).toEqual([]);
    expect(report.conflictingWindowKeys).toEqual(["claude/same/5h"]);
    expect(report.imported).toBe(0);
    expect(report.windowsImported).toBe(0);
    expect(report.verified).toBe(false);
    const after = await remote.loadAll();
    expect(after.entries.map(({ providerId }) => providerId)).toEqual(["same"]);
  });

  test("a conflicting entry also blocks window-only imports (all-or-nothing)", async () => {
    const calls: string[] = [];
    const remote = remoteWith(snapshot([provider("same", 41), provider("other")]), calls);
    const changed = provider("other");
    changed.windows.push({
      name: "7d",
      value: 10,
      pctOfLimit: 0.1,
      valueLabel: null,
      windowSeconds: 604_800,
      resetsAt: null,
      measuredAt: "2026-11-30T11:59:00Z",
      source: "gatherer",
      state: "ok",
    });
    const renamed = { ...provider("same", 41), providerName: "Renamed provider" };
    const report = await backfillQuotaCurrentToRemote(snapshot([renamed, changed]), remote, true);

    expect(report.conflictingKeys).toEqual(["claude/same"]);
    expect(report.windowsImported).toBe(0);
    expect(calls).toEqual([]);
  });

  test("apply inserts entries before windows and verifies the full source on fresh readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith(snapshot([provider("already")]), calls);
    const report = await backfillQuotaCurrentToRemote(
      snapshot([provider("already"), provider("new")]),
      remote,
      true,
    );

    expect(report).toMatchObject({ mode: "apply", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: true });
    expect(calls).toEqual(["entries", "windows"]);
    const after = await remote.loadAll();
    expect(after.entries.map(({ providerId }) => providerId).sort()).toEqual(["already", "new"]);
    expect(after.windows).toHaveLength(2);
  });

  test("rejects duplicate entry keys instead of silently picking one", () => {
    expect(() => snapshot([provider("same"), provider("same")])).toThrow(/duplicate quota entry key/);
  });

  test("rejects duplicate window names under one entry", () => {
    const dup = provider("dup");
    dup.windows.push({ ...dup.windows[0]! });
    expect(() => snapshot([dup])).toThrow(/duplicate quota window key/);
  });

  test("rejects entry metadata the current database schema cannot preserve", () => {
    const withUsage = { ...provider("usage"), usage: { total: 1 } };
    expect(() => snapshot([withUsage])).toThrow(/usage metadata unsupported/);
  });

  test("rejects a negative window value the schema check would refuse", () => {
    expect(() => snapshot([provider("neg", -1)])).toThrow(/invalid quota window/);
  });
});
