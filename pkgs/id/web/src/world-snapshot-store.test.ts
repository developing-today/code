/**
 * First unit tests for the world snapshot store (#26201, #10927).
 *
 * Oracle: the store's documented contract in world-snapshot-store.ts —
 * a snapshot written through saveWorldSnapshot must load back unchanged
 * through loadWorldSnapshot; a corrupt or foreign entry is ignored
 * (loads as null) and never breaks loading other worlds' snapshots;
 * storage failures are swallowed (best-effort, never throw).
 *
 * Note on the filing's eviction premise: the store keeps exactly one
 * entry per (host, world) key — there is no multi-snapshot retention
 * list and no retention cap in the code on main, so there is no
 * oldest-snapshot eviction behaviour to test. The tests below pin the
 * overwrite-in-place behaviour that replaces it: saving a newer
 * snapshot for the same key supersedes the older one, and other
 * worlds' entries are untouched.
 */

import { describe, expect, it } from "vitest";
import {
  clearWorldSnapshot,
  loadWorldSnapshot,
  parseStoredWorldSnapshot,
  saveWorldSnapshot,
  type StoredWorldSnapshot,
  worldSnapshotStoreKey,
} from "./world-snapshot-store";

function memoryStorage(initial: Record<string, string> = {}): Storage {
  const map = new Map(Object.entries(initial));
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => [...map.keys()][index] ?? null,
    removeItem: (key: string) => {
      map.delete(key);
    },
    setItem: (key: string, value: string) => {
      map.set(key, value);
    },
  } as Storage;
}

function throwingStorage(): Storage {
  const fail = () => {
    throw new Error("storage unavailable");
  };
  return {
    length: 0,
    clear: fail,
    getItem: fail,
    key: () => null,
    removeItem: fail,
    setItem: fail,
  } as unknown as Storage;
}

const snapshot: StoredWorldSnapshot = {
  world_id: "arena",
  sequence: 42,
  participants: [
    { id: 1, display_name: "Ada" },
    { id: 2, display_name: "Bo" },
  ],
  view: { kind: "text", text: "hello world" },
  view_revision: 7,
  records: { score: 3 },
};

describe("worldSnapshotStoreKey", () => {
  it("keys entries per host and world, with '' for the default world", () => {
    expect(worldSnapshotStoreKey("example.test", "arena")).toBe("id-world-snapshot:example.test:arena");
    expect(worldSnapshotStoreKey("example.test", null)).toBe("id-world-snapshot:example.test:");
  });
});

describe("save/load round-trip", () => {
  it("loads back exactly what was saved", () => {
    const storage = memoryStorage();
    saveWorldSnapshot(storage, "example.test", "arena", snapshot);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(snapshot);
  });

  it("round-trips a null view and null view_revision", () => {
    const storage = memoryStorage();
    const bare: StoredWorldSnapshot = { ...snapshot, view: null, view_revision: null };
    saveWorldSnapshot(storage, "example.test", "arena", bare);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(bare);
  });

  it("round-trips a screen-surface view", () => {
    const storage = memoryStorage();
    const surfaced: StoredWorldSnapshot = {
      ...snapshot,
      view: {
        kind: "surface",
        surface: {
          kind: "screen",
          version: 1,
          width: 2,
          height: 1,
          cells: [
            { symbol: "a", fg: 0, bg: 0, bold: false, columns: 1 },
            { symbol: "b", fg: 0, bg: 0, bold: false, columns: 1 },
          ],
        },
      },
    };
    saveWorldSnapshot(storage, "example.test", "arena", surfaced);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(surfaced);
  });

  it("returns null when nothing was saved for the key", () => {
    expect(loadWorldSnapshot(memoryStorage(), "example.test", "arena")).toBeNull();
  });

  it("saving a newer snapshot supersedes the older one for the same key", () => {
    const storage = memoryStorage();
    saveWorldSnapshot(storage, "example.test", "arena", snapshot);
    const newer: StoredWorldSnapshot = { ...snapshot, sequence: 43 };
    saveWorldSnapshot(storage, "example.test", "arena", newer);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(newer);
  });
});

describe("corrupt-entry recovery", () => {
  it("loads a corrupt entry as null, not an exception", () => {
    const storage = memoryStorage({ [worldSnapshotStoreKey("example.test", "arena")]: "{not json" });
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toBeNull();
  });

  it("a corrupt entry does not break loading the remaining snapshots", () => {
    const storage = memoryStorage();
    saveWorldSnapshot(storage, "example.test", "arena", snapshot);
    storage.setItem(worldSnapshotStoreKey("example.test", "broken"), "garbage{{{");
    expect(loadWorldSnapshot(storage, "example.test", "broken")).toBeNull();
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(snapshot);
  });

  it("rejects structurally invalid snapshots", () => {
    const invalid: unknown[] = [
      null,
      "snapshot",
      [],
      { ...snapshot, world_id: 3 },
      { ...snapshot, sequence: -1 },
      { ...snapshot, sequence: 1.5 },
      { ...snapshot, participants: [{ id: -1, display_name: "x" }] },
      { ...snapshot, participants: [{ id: 1, display_name: 2 }] },
      { ...snapshot, view: { kind: "text", text: 4 } },
      {
        ...snapshot,
        view: { kind: "surface", surface: { kind: "screen", version: 1, width: 2, height: 2, cells: ["a"] } },
      },
      {
        ...snapshot,
        view: { kind: "surface", surface: { kind: "screen", version: 1, width: 1, height: 1, cells: [null] } },
      },
      {
        ...snapshot,
        view: {
          kind: "surface",
          surface: {
            kind: "screen",
            version: 1,
            width: 1,
            height: 1,
            cells: [{ symbol: "a", fg: 0, bg: 0, bold: "yes", columns: 1 }],
          },
        },
      },
      {
        ...snapshot,
        view: {
          kind: "surface",
          surface: {
            kind: "screen",
            version: 1,
            width: 1,
            height: 1,
            cells: [{ symbol: "a", fg: 0, bg: 0, bold: false, columns: -1 }],
          },
        },
      },
      {
        ...snapshot,
        view: {
          kind: "surface",
          surface: {
            kind: "screen",
            version: 1,
            width: 1,
            height: 1,
            cells: [{ symbol: "a", fg: 0, bg: 0, bold: false, columns: 1, token: 123 }],
          },
        },
      },
      { ...snapshot, view_revision: "7" },
      { ...snapshot, records: [] },
    ];
    for (const value of invalid) {
      expect(parseStoredWorldSnapshot(JSON.stringify(value))).toBeNull();
    }
    expect(parseStoredWorldSnapshot(null)).toBeNull();
    expect(parseStoredWorldSnapshot("")).toBeNull();
  });

  it("a corrupt entry can be overwritten by a fresh save", () => {
    const storage = memoryStorage({ [worldSnapshotStoreKey("example.test", "arena")]: "garbage" });
    saveWorldSnapshot(storage, "example.test", "arena", snapshot);
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toEqual(snapshot);
  });
});

describe("storage failure discipline", () => {
  it("save never throws when storage fails", () => {
    expect(() => saveWorldSnapshot(throwingStorage(), "example.test", "arena", snapshot)).not.toThrow();
  });

  it("load returns null when storage fails", () => {
    expect(loadWorldSnapshot(throwingStorage(), "example.test", "arena")).toBeNull();
  });

  it("clear removes only the targeted world snapshot and swallows storage errors", () => {
    const storage = memoryStorage();
    saveWorldSnapshot(storage, "example.test", "arena", snapshot);
    saveWorldSnapshot(storage, "example.test", "lobby", { ...snapshot, world_id: "lobby" });
    clearWorldSnapshot(storage, "example.test", "arena");
    expect(loadWorldSnapshot(storage, "example.test", "arena")).toBeNull();
    expect(loadWorldSnapshot(storage, "example.test", "lobby")?.world_id).toBe("lobby");
    expect(() => clearWorldSnapshot(throwingStorage(), "example.test", "arena")).not.toThrow();
  });
});
