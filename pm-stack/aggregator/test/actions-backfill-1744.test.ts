import { describe, expect, test } from "bun:test";
import type { ActionsRemote, DashAction } from "../src/actions.ts";
import { backfillActionsToRemote, parseActionsBackfillFile } from "../src/actions-backfill.ts";

function action(id: string, resultNote?: string, createdAt = "2026-11-30T12:00:00Z"): DashAction {
  return {
    id,
    clientToken: `token-${id}`,
    kind: "triage",
    verb: "acknowledge",
    objectRef: "gh:developing-today/code#1744",
    payload: {},
    author: { kind: "agent", id: "agent-next-25-local", label: "Fleet lane 25" },
    createdAt,
    state: resultNote ? "applied" : "new",
    ...(resultNote ? { appliedAt: "2026-11-30T12:01:00Z", resultNote } : {}),
  };
}

function remoteWith(rows: DashAction[]): ActionsRemote {
  return {
    async loadAll() {
      return [...rows];
    },
    async saveAll(additions) {
      rows.push(...additions);
    },
  };
}

describe("agg_actions backfill", () => {
  test("dry-run plans the ID-keyed union and preserves remote-only rows", async () => {
    const remoteRows = [action("remote-only")];
    const report = await backfillActionsToRemote(
      [action("file-only"), action("remote-only")],
      remoteWith(remoteRows),
      false,
    );

    expect(report).toMatchObject({ mode: "dry-run", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: false });
    expect(report.conflictingIds).toEqual([]);
    expect(remoteRows.map(({ id }) => id)).toEqual(["remote-only"]);
  });

  test("does not write any rows when a stable ID has different content", async () => {
    const remoteRows = [action("same", "database")];
    let writes = 0;
    const remote: ActionsRemote = {
      async loadAll() {
        return [...remoteRows];
      },
      async saveAll(rows) {
        writes++;
        remoteRows.push(...rows);
      },
    };

    const report = await backfillActionsToRemote([action("new"), action("same", "file")], remote, true);

    expect(report.conflictingIds).toEqual(["same"]);
    expect(report.imported).toBe(0);
    expect(report.verified).toBe(false);
    expect(writes).toBe(0);
  });

  test("apply inserts missing rows and verifies the full source on fresh readback", async () => {
    const remoteRows = [action("already")];
    const report = await backfillActionsToRemote(
      [action("already"), action("new")],
      remoteWith(remoteRows),
      true,
    );

    expect(report).toMatchObject({ mode: "apply", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: true });
    expect(remoteRows.map(({ id }) => id).sort()).toEqual(["already", "new"]);
  });

  test("inserts actions in created-time order so self-reference parents precede children", async () => {
    const writes: string[][] = [];
    const remote: ActionsRemote = {
      async loadAll() {
        return [...existing];
      },
      async saveAll(rows) {
        writes.push(rows.map(({ id }) => id));
        existing.push(...rows);
      },
    };
    const parent = action("parent", undefined, "2026-11-29T12:00:00Z");
    const child = { ...action("child", undefined, "2026-11-30T12:00:00Z"), supersedes: "parent" };

    const existing: DashAction[] = [];
    await backfillActionsToRemote([child, parent], remote, true);

    expect(writes).toEqual([["parent", "child"]]);
  });

  test("rejects duplicate source IDs instead of silently picking one", () => {
    expect(() => parseActionsBackfillFile({ version: 1, actions: [action("same"), action("same", "duplicate")] }))
      .toThrow(/duplicate action id/);
  });

  test("rejects action origin metadata the current database schema cannot preserve", () => {
    expect(() =>
      parseActionsBackfillFile({
        version: 1,
        actions: [{ ...action("origin"), origin: { sessionId: "s", turnId: "t", proposalId: "p" } }],
      }),
    ).toThrow(/origin metadata unsupported/);
  });
});
