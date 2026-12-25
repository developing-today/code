import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  RoadmapAnnotationsStore,
  type RoadmapAnnotation,
  type RoadmapAnnotationsRemote,
} from "../src/roadmap-annotations.ts";
import { createTursoRoadmapAnnotationsRemote } from "../src/remote-stores.ts";
import type { SqlClient } from "../src/sql-client.ts";

const author = { kind: "drew" as const, id: "drew", label: "Drew" };

const existing: RoadmapAnnotation = {
  id: "ra-existing",
  stableRef: "grist:doc/Roadmap/stable-row",
  kind: "decision",
  date: "2026-11-28",
  author,
  body: "Keep this history",
  createdAt: "2026-11-28T12:00:00.000Z",
};

class FakeRoadmapRemote implements RoadmapAnnotationsRemote {
  readonly annotations: RoadmapAnnotation[] = [existing];
  readonly aliases: Record<string, string> = { "grist:doc/Roadmap/current-row": existing.stableRef };
  failNextInsert = false;

  async loadAll(): Promise<RoadmapAnnotation[]> {
    return [...this.annotations];
  }

  async loadAliases(): Promise<Record<string, string>> {
    return { ...this.aliases };
  }

  async insertAnnotations(rows: readonly RoadmapAnnotation[]): Promise<void> {
    if (this.failNextInsert) {
      this.failNextInsert = false;
      throw new Error("remote annotation insert failed");
    }
    for (const row of rows) {
      if (!this.annotations.some((existingRow) => existingRow.id === row.id)) this.annotations.push(row);
    }
  }

  async insertAliases(rows: readonly { aliasRef: string; stableRef: string }[]): Promise<void> {
    for (const { aliasRef, stableRef } of rows) {
      if (!(aliasRef in this.aliases)) this.aliases[aliasRef] = stableRef;
    }
  }
}

describe("roadmap annotation Turso backend (#1744)", () => {
  test("reads and appends through the remote without touching the rollback file", async () => {
    const dir = mkdtempSync(join(tmpdir(), "roadmap-annotations-turso-"));
    const file = join(dir, "annotations.json");
    const remote = new FakeRoadmapRemote();
    const store = new RoadmapAnnotationsStore(file, remote);

    expect(await store.forObject("grist:doc/Roadmap/current-row")).toEqual([existing]);
    await store.addAlias("grist:doc/Roadmap/renamed-row", existing.stableRef);
    const added = await store.add({
      objectRef: "grist:doc/Roadmap/renamed-row",
      kind: "outcome",
      date: "2026-12-01",
      author,
      body: "The migration stayed reversible",
    });

    expect(added.stableRef).toBe(existing.stableRef);
    expect(remote.annotations.map((row) => row.id)).toContain(added.id);
    expect(await store.forObject("grist:doc/Roadmap/renamed-row")).toContainEqual(added);
    expect(await store.aliasEntries()).toMatchObject({ "grist:doc/Roadmap/renamed-row": existing.stableRef });
    expect(existsSync(file)).toBe(false);
  });

  test("remote failure refuses the append and does not fall back to the file", async () => {
    const dir = mkdtempSync(join(tmpdir(), "roadmap-annotations-turso-failure-"));
    const file = join(dir, "annotations.json");
    const remote = new FakeRoadmapRemote();
    const store = new RoadmapAnnotationsStore(file, remote);
    remote.failNextInsert = true;

    await expect(
      store.add({
        objectRef: existing.stableRef,
        kind: "context",
        date: "2026-12-01",
        author,
        body: "Must not fall back",
      }),
    ).rejects.toThrow("remote annotation insert failed");

    expect(remote.annotations).toEqual([existing]);
    expect(existsSync(file)).toBe(false);
  });

  test("the SQL adapter keeps annotation and alias inserts idempotent", async () => {
    const statements: string[] = [];
    const client: SqlClient = {
      ref: "synthetic",
      async query<T>(sql: string): Promise<T[]> {
        statements.push(sql);
        return [];
      },
    };
    const remote = createTursoRoadmapAnnotationsRemote(async () => client);

    await remote.insertAnnotations([existing]);
    await remote.insertAnnotations([existing]);
    await remote.insertAliases([{ aliasRef: "grist:doc/Roadmap/current-row", stableRef: existing.stableRef }]);

    expect(statements).toHaveLength(3);
    expect(statements[0]).toContain("on conflict (id) do nothing");
    expect(statements[1]).toContain("on conflict (id) do nothing");
    expect(statements[2]).toContain("on conflict (alias_ref) do nothing");
  });
});
