import { describe, expect, test } from "bun:test";
import {
  backfillViewsToRemote,
  parseViewsBackfillFile,
  readViewsForRestore,
  type SavedViewRow,
  type ViewsRemote,
} from "../src/views-backfill.ts";

function view(overrides: Record<string, unknown> = {}) {
  return {
    id: "vw-abc",
    name: "My board",
    owner: "human:drew",
    filters: { repo: "developing-today/code", state: "open" },
    isDefault: false,
    createdAt: "2026-11-30T11:00:00Z",
    updatedAt: "2026-11-30T12:00:00Z",
    ...overrides,
  };
}

function file(views: unknown[]) {
  return { version: 1, views };
}

function remoteWith(initial: SavedViewRow[], calls: string[] = []): ViewsRemote {
  const state: SavedViewRow[] = initial.map((row) => ({ ...row, filters: { ...row.filters } }));
  return {
    async loadAll() {
      return state.map((row) => ({ ...row, filters: { ...row.filters } }));
    },
    async insertViews(rows: readonly SavedViewRow[]) {
      calls.push("views");
      state.push(...rows.map((row) => ({ ...row, filters: { ...row.filters } })));
    },
  };
}

describe("agg_views backfill", () => {
  test("restore reads and validates the current remote envelope without changing it", async () => {
    const source = parseViewsBackfillFile(file([view(), view({ id: "vw-def", name: "Roadmap", isDefault: true })]));
    const remote = remoteWith(source);
    expect(await readViewsForRestore(remote)).toEqual({ version: 1, views: source });
    expect(await remote.loadAll()).toEqual(source);
  });

  test("dry-run plans the id-keyed union and preserves remote-only rows", async () => {
    const remote = remoteWith(parseViewsBackfillFile(file([view()])));
    const bigger = parseViewsBackfillFile(file([view(), view({ id: "vw-def", name: "Roadmap" })]));
    const result = await backfillViewsToRemote(bigger, remote, false);

    expect(result).toMatchObject({ mode: "dry-run", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: false });
    expect(result.conflictingKeys).toEqual([]);
    expect(await remote.loadAll()).toHaveLength(1);
  });

  test("apply inserts the missing views and verifies the full source on readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith([], calls);
    const source = parseViewsBackfillFile(file([view(), view({ id: "vw-def", name: "Roadmap" })]));
    const result = await backfillViewsToRemote(source, remote, true);

    expect(result).toMatchObject({ mode: "apply", sourceCount: 2, imported: 2, verified: true });
    expect(calls).toEqual(["views"]);
    expect(await remote.loadAll()).toHaveLength(2);
  });

  test("different content under the same id is a conflict and writes nothing", async () => {
    const calls: string[] = [];
    const remote = remoteWith(parseViewsBackfillFile(file([view()])), calls);
    const changed = parseViewsBackfillFile(file([view({ name: "Renamed" })]));
    const result = await backfillViewsToRemote(changed, remote, true);

    expect(result.conflictingKeys).toEqual(["vw-abc"]);
    expect(result.imported).toBe(0);
    expect(result.verified).toBe(false);
    expect(calls).toEqual([]);
  });

  test("filter key order does not affect row identity on readback", async () => {
    const remote = remoteWith(parseViewsBackfillFile(file([view()])));
    const reordered = parseViewsBackfillFile(
      file([view({ filters: { state: "open", repo: "developing-today/code" } })]),
    );
    const result = await backfillViewsToRemote(reordered, remote, true);

    expect(result).toMatchObject({ alreadyPresent: 1, imported: 0, verified: true });
  });

  test("rejects a non-envelope file, a wrong version, and a non-array views field", () => {
    expect(() => parseViewsBackfillFile([view()])).toThrow(/object envelope/);
    expect(() => parseViewsBackfillFile({ version: 2, views: [] })).toThrow(/literal version 1/);
    expect(() => parseViewsBackfillFile({ version: 1, views: {} })).toThrow(/views must be an array/);
  });

  test("rejects duplicate ids, duplicate per-owner names, and a second default", () => {
    expect(() => parseViewsBackfillFile(file([view(), view()]))).toThrow(/duplicate view id/);
    expect(() => parseViewsBackfillFile(file([view(), view({ id: "vw-def", name: " my BOARD " })]))).toThrow(
      /duplicate view name/,
    );
    expect(() =>
      parseViewsBackfillFile(file([view({ isDefault: true }), view({ id: "vw-def", name: "Other", isDefault: true })])),
    ).toThrow(/second default view/);
  });

  test("the same name under different owners and defaults for different owners are fine", () => {
    const rows = parseViewsBackfillFile(
      file([view({ isDefault: true }), view({ id: "vw-def", owner: "agent:archer", isDefault: true })]),
    );
    expect(rows).toHaveLength(2);
  });

  test("rejects an unknown filter key, an empty filter set, and a bad filter value", () => {
    expect(() => parseViewsBackfillFile(file([view({ filters: { nope: "x" } })]))).toThrow(/unknown filter key/);
    expect(() => parseViewsBackfillFile(file([view({ filters: {} })]))).toThrow(/at least one filter/);
    expect(() => parseViewsBackfillFile(file([view({ filters: { repo: "bad;value" } })]))).toThrow(
      /must be a non-empty string/,
    );
  });

  test("rejects a blank name, a non-boolean isDefault, and an unparseable timestamp", () => {
    expect(() => parseViewsBackfillFile(file([view({ name: "  " })]))).toThrow(/name must be/);
    expect(() => parseViewsBackfillFile(file([view({ isDefault: "yes" })]))).toThrow(/isDefault must be a boolean/);
    expect(() => parseViewsBackfillFile(file([view({ updatedAt: "not a date" })]))).toThrow(/not parseable/);
  });
});
