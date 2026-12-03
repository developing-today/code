import { describe, expect, test } from "bun:test";
import type { DashComment } from "../src/model.ts";
import type { CommentsRemote } from "../src/comments.ts";
import { backfillCommentsToRemote, parseCommentsBackfillFile } from "../src/comments-backfill.ts";

function comment(id: string, body: string, createdAt = "2026-11-30T12:00:00Z"): DashComment {
  return {
    id,
    objectRef: "gh:developing-today/code#1744",
    kind: "note",
    author: { kind: "agent", id: "agent-next-21-local", label: "Fleet lane 21" },
    body,
    createdAt,
  };
}

describe("shared_comments backfill", () => {
  test("plans file-only rows while preserving remote-only rows; oracle is the id-keyed union", async () => {
    const remoteRows = [comment("remote-only", "keep")];
    const sourceRows = [comment("file-only", "import"), comment("remote-only", "keep")];
    let writes = 0;
    const remote: CommentsRemote = {
      async loadAll() {
        return remoteRows;
      },
      async saveAll(rows) {
        writes++;
        remoteRows.push(...rows);
      },
    };

    const report = await backfillCommentsToRemote(sourceRows, remote, false);

    expect(report).toMatchObject({ mode: "dry-run", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: false });
    expect(report.conflictingIds).toEqual([]);
    expect(writes).toBe(0);
    expect(remoteRows.map(({ id }) => id).sort()).toEqual(["remote-only"]);
  });

  test("refuses conflicting stable IDs before any write; oracle is immutable comment identity by ID", async () => {
    let writes = 0;
    const remote: CommentsRemote = {
      async loadAll() {
        return [comment("same", "database")];
      },
      async saveAll() {
        writes++;
      },
    };

    const report = await backfillCommentsToRemote(
      [comment("new", "must not partially write"), comment("same", "file")],
      remote,
      true,
    );

    expect(report.conflictingIds).toEqual(["same"]);
    expect(report.imported).toBe(0);
    expect(report.verified).toBe(false);
    expect(writes).toBe(0);
  });

  test("apply imports only missing rows and verifies remote readback; oracle is the same id-keyed union", async () => {
    const remoteRows = [comment("already", "same")];
    let writes = 0;
    const remote: CommentsRemote = {
      async loadAll() {
        return [...remoteRows];
      },
      async saveAll(rows) {
        writes++;
        remoteRows.push(...rows);
      },
    };

    const report = await backfillCommentsToRemote(
      [comment("already", "same"), comment("new", "source")],
      remote,
      true,
    );

    expect(report).toMatchObject({ mode: "apply", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: true });
    expect(writes).toBe(1);
    expect(remoteRows.map(({ id }) => id).sort()).toEqual(["already", "new"]);
  });

  test("rejects duplicate IDs in the file instead of silently choosing one", () => {
    expect(() =>
      parseCommentsBackfillFile({ version: 1, comments: [comment("same", "first"), comment("same", "second")] }),
    ).toThrow(/duplicate comment id/);
  });

  test("treats equivalent timestamp spellings as the same row; oracle is epoch identity", async () => {
    const remote: CommentsRemote = {
      async loadAll() {
        return [comment("same", "body", "2026-11-30T12:00:00.000Z")];
      },
      async saveAll() {
        throw new Error("equivalent rows must not write");
      },
    };

    const report = await backfillCommentsToRemote(
      [comment("same", "body", "2026-11-30T14:00:00+02:00")],
      remote,
      false,
    );

    expect(report).toMatchObject({ alreadyPresent: 1, imported: 0, conflictingIds: [] });
  });
});
