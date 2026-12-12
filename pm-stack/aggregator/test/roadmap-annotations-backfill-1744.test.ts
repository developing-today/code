import { describe, expect, test } from "bun:test";
import type { RoadmapAnnotation } from "../src/roadmap-annotations.ts";
import {
  backfillRoadmapAnnotationsToRemote,
  parseRoadmapAnnotationsBackfillFile,
  type RoadmapAnnotationsRemote,
} from "../src/roadmap-annotations-backfill.ts";
import { createTursoRoadmapAnnotationsRemote } from "../src/remote-stores.ts";
import type { SqlClient } from "../src/sql-client.ts";

function annotation(id: string, body = "Decision recorded"): RoadmapAnnotation {
  return {
    id,
    stableRef: "gh:developing-today/code#1744",
    kind: "decision",
    date: "2026-11-30",
    author: { kind: "agent", id: "agent-next-20-local", label: "Fleet lane 20" },
    body,
    createdAt: "2026-11-30T12:00:00.000Z",
  };
}

function memoryRemote(rows: RoadmapAnnotation[], aliases: Record<string, string> = {}) {
  const writes: string[] = [];
  const remote: RoadmapAnnotationsRemote = {
    async loadAll() {
      return [...rows];
    },
    async loadAliases() {
      return { ...aliases };
    },
    async insertAnnotations(additions) {
      writes.push("annotations");
      rows.push(...additions);
    },
    async insertAliases(additions) {
      writes.push("aliases");
      for (const row of additions) aliases[row.aliasRef] = row.stableRef;
    },
  };
  return { remote, rows, aliases, writes };
}

describe("agg_roadmap_annotations backfill", () => {
  test("dry-run plans the ID and alias union while preserving remote-only rows", async () => {
    const remoteState = memoryRemote([annotation("remote-only")], { "grist:doc/Roadmap/9": "canonical:9" });
    const report = await backfillRoadmapAnnotationsToRemote(
      [annotation("file-only"), annotation("remote-only")],
      { "grist:doc/Roadmap/1": "canonical:1", "grist:doc/Roadmap/9": "canonical:9" },
      remoteState.remote,
      false,
    );

    expect(report).toMatchObject({
      mode: "dry-run",
      sourceCount: 2,
      sourceAliasCount: 2,
      alreadyPresent: 1,
      aliasesAlreadyPresent: 1,
      imported: 1,
      aliasesImported: 1,
      verified: false,
    });
    expect(remoteState.writes).toEqual([]);
    expect(remoteState.rows.map(({ id }) => id)).toEqual(["remote-only"]);
  });

  test("writes nothing if any annotation ID or alias has different content", async () => {
    const remoteState = memoryRemote([annotation("same", "remote body")], {
      "grist:doc/Roadmap/1": "canonical:remote",
    });
    const report = await backfillRoadmapAnnotationsToRemote(
      [annotation("new"), annotation("same", "file body")],
      { "grist:doc/Roadmap/1": "canonical:file", "grist:doc/Roadmap/2": "canonical:2" },
      remoteState.remote,
      true,
    );

    expect(report.conflictingIds).toEqual(["same"]);
    expect(report.conflictingAliases).toEqual(["grist:doc/Roadmap/1"]);
    expect(report.imported).toBe(0);
    expect(report.aliasesImported).toBe(0);
    expect(remoteState.writes).toEqual([]);
  });

  test("apply inserts the missing immutable rows and verifies a fresh readback", async () => {
    const remoteState = memoryRemote([annotation("already")], { "grist:doc/Roadmap/9": "canonical:9" });
    const report = await backfillRoadmapAnnotationsToRemote(
      [annotation("already"), annotation("new")],
      { "grist:doc/Roadmap/1": "canonical:1", "grist:doc/Roadmap/9": "canonical:9" },
      remoteState.remote,
      true,
    );

    expect(report).toMatchObject({
      mode: "apply",
      alreadyPresent: 1,
      aliasesAlreadyPresent: 1,
      imported: 1,
      aliasesImported: 1,
      verified: true,
    });
    expect(remoteState.rows.map(({ id }) => id).sort()).toEqual(["already", "new"]);
    expect(remoteState.aliases).toEqual({
      "grist:doc/Roadmap/1": "canonical:1",
      "grist:doc/Roadmap/9": "canonical:9",
    });
  });

  test("rejects duplicate annotation IDs and invalid alias refs before planning", () => {
    expect(() =>
      parseRoadmapAnnotationsBackfillFile({
        version: 1,
        annotations: [annotation("same"), annotation("same")],
        aliases: {},
      }),
    ).toThrow(/duplicate annotation id/);
    expect(() =>
      parseRoadmapAnnotationsBackfillFile({ version: 1, annotations: [], aliases: { "": "canonical:1" } }),
    ).toThrow(/invalid alias/);
    expect(
      parseRoadmapAnnotationsBackfillFile({
        version: 1,
        annotations: [
          {
            ...annotation("session-author"),
            author: { kind: "agent", id: "fixture", label: "Fixture", sessionId: "session-1" },
          },
        ],
        aliases: {},
      }).annotations[0]?.author.sessionId,
    ).toBe("session-1");
  });

  test("Turso adapter reads the row contract and uses immutable conflict handling", async () => {
    const statements: string[] = [];
    const client: SqlClient = {
      ref: "fixture",
      async query<T>(sql: string): Promise<T[]> {
        statements.push(sql);
        if (sql.startsWith("select id, stable_ref")) {
          return [
            {
              id: "row-1",
              stable_ref: "canonical:1",
              kind: "decision",
              annotation_date: "2026-11-30",
              author: { kind: "agent", id: "fixture", label: "Fixture" },
              body: "Decision recorded",
              created_at: "2026-11-30T12:00:00.000Z",
            },
          ] as T[];
        }
        if (sql.startsWith("select alias_ref")) return [{ alias_ref: "old:1", stable_ref: "canonical:1" }] as T[];
        return [];
      },
    };
    const remote = createTursoRoadmapAnnotationsRemote(async () => client);
    expect(await remote.loadAll()).toEqual([
      {
        ...annotation("row-1"),
        stableRef: "canonical:1",
        author: { kind: "agent", id: "fixture", label: "Fixture" },
      },
    ]);
    expect(await remote.loadAliases()).toEqual({ "old:1": "canonical:1" });
    await remote.insertAnnotations([{ ...annotation("row-2"), body: "Bob's decision" }]);
    await remote.insertAliases([{ aliasRef: "old:2", stableRef: "canonical:2" }]);

    expect(statements[2]).toContain("Bob''s decision");
    expect(statements[2]).toContain("on conflict (id) do nothing");
    expect(statements[3]).toContain("on conflict (alias_ref) do nothing");
  });
});
