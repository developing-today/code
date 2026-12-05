// #1744 Move 1 step 2: the saved-view backend switch routes every
// runtime read and mutation to the selected store. The fake remote is
// the oracle: its rows are canonical in Turso mode, and failures must
// not be reported as successful in-memory mutations.
import { describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ViewsStore, type SavedView } from "../src/views.ts";

class FakeViewsRemote {
  rows: SavedView[];
  calls: string[] = [];
  failNext: string | null = null;

  constructor(rows: SavedView[] = []) {
    this.rows = structuredClone(rows);
  }

  private trip(operation: string): void {
    this.calls.push(operation);
    if (this.failNext === operation) {
      this.failNext = null;
      throw new Error(`fake ${operation} failure`);
    }
  }

  async loadAll(): Promise<SavedView[]> {
    this.trip("loadAll");
    return structuredClone(this.rows);
  }

  async insertView(view: SavedView): Promise<void> {
    this.trip("insertView");
    if (this.rows.some((row) => row.owner === view.owner && row.name.trim().toLowerCase() === view.name.trim().toLowerCase())) {
      throw new Error("duplicate owner/name");
    }
    this.rows.push(structuredClone(view));
  }

  async renameView(id: string, owner: string, name: string, updatedAt: string): Promise<SavedView | null> {
    this.trip("renameView");
    const row = this.rows.find((candidate) => candidate.id === id && candidate.owner === owner);
    if (!row) return null;
    if (this.rows.some((candidate) => candidate.owner === owner && candidate.id !== id && candidate.name.toLowerCase() === name.toLowerCase())) {
      throw new Error("duplicate owner/name");
    }
    row.name = name;
    row.updatedAt = updatedAt;
    return structuredClone(row);
  }

  async removeView(id: string, owner: string): Promise<boolean> {
    this.trip("removeView");
    const before = this.rows.length;
    this.rows = this.rows.filter((row) => !(row.id === id && row.owner === owner));
    return this.rows.length !== before;
  }

  async setDefaultView(
    id: string | null,
    owner: string,
    updatedAt: string,
  ): Promise<{ changed: boolean; view: SavedView | null }> {
    this.trip("setDefaultView");
    const target = id === null ? null : this.rows.find((row) => row.id === id && row.owner === owner) ?? null;
    if (id !== null && !target) return { changed: false, view: null };
    for (const row of this.rows) {
      if (row.owner !== owner) continue;
      const next = row === target;
      if (row.isDefault !== next) row.updatedAt = updatedAt;
      row.isDefault = next;
    }
    return { changed: true, view: target ? structuredClone(target) : null };
  }
}

const filters = { repo: "developing-today/code" };
const saved = (overrides: Partial<SavedView> = {}): SavedView => ({
  id: "view-a",
  name: "Alpha",
  owner: "agent:one",
  filters,
  isDefault: false,
  createdAt: "2026-12-05T00:00:00.000Z",
  updatedAt: "2026-12-05T00:00:00.000Z",
  ...overrides,
});

function fixture() {
  const dir = mkdtempSync(join(tmpdir(), "agg-views-backend-1744-"));
  const file = join(dir, "views.json");
  return { dir, file, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

describe("saved views backend switch (#1744 slice 2)", () => {
  test("file mode keeps its existing JSON round-trip and never calls a remote", async () => {
    const f = fixture();
    try {
      const remote = new FakeViewsRemote();
      const store = new ViewsStore(f.file, remote as never);
      const view = await store.save({ owner: "agent:one", name: "Alpha", filters });
      expect(await store.get(view.id)).toEqual(view);
      expect(existsSync(f.file)).toBe(true);
      expect(remote.calls).toEqual([]);
    } finally {
      f.cleanup();
    }
  });

  test("Turso mode loads remote rows and routes CRUD/default mutations only through the remote", async () => {
    const f = fixture();
    const initial = saved();
    const remote = new FakeViewsRemote([initial, saved({ id: "view-b", name: "Beta" })]);
    try {
      const store = new ViewsStore(f.file, remote as never);
      expect(await store.all()).toEqual(remote.rows);
      expect(await store.defaultFor(initial.owner)).toBeNull();

      const second = await store.save({ owner: initial.owner, name: "Gamma", filters: { state: "open" } });
      expect(await store.rename(second.id, initial.owner, "Renamed")).toMatchObject({ name: "Renamed" });
      expect(await store.setDefault(second.id, initial.owner)).toMatchObject({ id: second.id, isDefault: true });
      expect(await store.setDefault(null, initial.owner)).toBeNull();
      expect(await store.remove(second.id, initial.owner)).toBe(true);

      expect(remote.calls).toEqual([
        "loadAll",
        "insertView",
        "renameView",
        "setDefaultView",
        "setDefaultView",
        "removeView",
      ]);
      expect(await store.all()).toEqual(remote.rows);
      expect(existsSync(f.file)).toBe(false);
    } finally {
      f.cleanup();
    }
  });

  test("remote failures never become successful in-memory mutations or file fallbacks", async () => {
    const f = fixture();
    const existing = saved();
    const remote = new FakeViewsRemote([existing]);
    try {
      const store = new ViewsStore(f.file, remote as never);
      expect(await store.all()).toEqual([existing]);

      remote.failNext = "insertView";
      await expect(store.save({ owner: existing.owner, name: "Gamma", filters: { state: "open" } })).rejects.toThrow(
        "fake insertView failure",
      );
      expect(await store.all()).toEqual([existing]);

      remote.failNext = "renameView";
      await expect(store.rename(existing.id, existing.owner, "Changed")).rejects.toThrow("fake renameView failure");
      expect(await store.get(existing.id)).toEqual(existing);

      remote.failNext = "setDefaultView";
      await expect(store.setDefault(existing.id, existing.owner)).rejects.toThrow("fake setDefaultView failure");
      expect(await store.get(existing.id)).toEqual(existing);

      remote.failNext = "removeView";
      await expect(store.remove(existing.id, existing.owner)).rejects.toThrow("fake removeView failure");
      expect(await store.get(existing.id)).toEqual(existing);
      expect(existsSync(f.file)).toBe(false);
    } finally {
      f.cleanup();
    }
  });
});
