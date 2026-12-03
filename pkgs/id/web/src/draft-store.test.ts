/**
 * Draft-store tests (#16808). Oracle: the #13918 design record's
 * slice-4 contract — drafts are written locally through the store
 * layer and synced by it; a draft may sync only over the server
 * version it was written against, otherwise it conflicts and is kept.
 * The IndexedDB adapter is replaced by an in-memory port with the
 * same request-batch shape, so these tests pin the draft layer's
 * semantics, not the adapter's (the adapter has its own conformance
 * suite in pkgs/id/browser).
 */

import { describe, expect, it, vi } from "vitest";
import type { StoreWrite } from "../../browser/src/indexeddb_store";
import { AutoSaveManager } from "./auto-save";
import {
  DRAFT_NAMESPACE,
  DraftStore,
  draftSyncDecision,
  parseDraft,
  restoreOfflineDraftState,
  type RecordStorePort,
} from "./draft-store";

class MemoryPort implements RecordStorePort {
  closes = 0;
  close(): void {
    this.closes += 1;
  }
  readonly batches: Array<{ opId: string; writes: StoreWrite[] }> = [];
  private readonly data = new Map<string, string>();
  private readonly appliedOps = new Set<string>();

  async commitBatch(opId: string, writes: StoreWrite[]): Promise<"committed"> {
    this.batches.push({ opId, writes });
    if (this.appliedOps.has(opId)) return "committed"; // dedupe: retry is a no-op
    this.appliedOps.add(opId);
    for (const write of writes) {
      if (write.value === null) this.data.delete(write.id);
      else this.data.set(write.id, write.value);
    }
    return "committed";
  }

  async get(_namespace: string, id: string): Promise<string | undefined> {
    return this.data.get(id);
  }

  async scan(_namespace: string): Promise<Array<[string, string]>> {
    return [...this.data.entries()].sort(([a], [b]) => (a < b ? -1 : 1));
  }
}

const DOC = { type: "doc", content: [{ type: "paragraph" }] };

describe("DraftStore", () => {
  it("saves and loads a draft through one batch in the drafts namespace", async () => {
    const port = new MemoryPort();
    const store = new DraftStore(port);
    const saved = await store.saveDraft("notes.md", "hash-a", DOC, 1000);
    expect(saved).toEqual({ name: "notes.md", baseHash: "hash-a", doc: DOC, updatedAt: 1000 });
    expect(port.batches).toHaveLength(1);
    expect(port.batches[0].writes).toEqual([
      { namespace: DRAFT_NAMESPACE, id: "notes.md", value: JSON.stringify(saved) },
    ]);
    expect(await store.loadDraft("notes.md")).toEqual(saved);
    expect(await store.loadDraft("absent.md")).toBeNull();
  });

  it("replaces a draft on re-save and clears it with a delete write", async () => {
    const port = new MemoryPort();
    const store = new DraftStore(port);
    await store.saveDraft("a.md", "h1", DOC, 1);
    await store.saveDraft("a.md", "h2", DOC, 2);
    expect((await store.loadDraft("a.md"))?.baseHash).toBe("h2");
    await store.clearDraft("a.md", 3);
    expect(await store.loadDraft("a.md")).toBeNull();
    const last = port.batches[port.batches.length - 1];
    expect(last.writes).toEqual([{ namespace: DRAFT_NAMESPACE, id: "a.md", value: null }]);
  });

  it("gives every write a distinct operation ID so retries dedupe by ID, not by content", async () => {
    const port = new MemoryPort();
    const store = new DraftStore(port);
    await store.saveDraft("a.md", "h1", DOC, 5);
    await store.saveDraft("a.md", "h1", DOC, 5);
    const [first, second] = port.batches.map((batch) => batch.opId);
    expect(first).not.toBe(second);
  });

  it("closes the underlying port connection", () => {
    const port = new MemoryPort();
    const store = new DraftStore(port);
    store.close();
    expect(port.closes).toBe(1);
    // A port without a close (a plain object literal) is a no-op.
    const bare = new DraftStore({
      commitBatch: async () => "committed" as const,
      get: async () => undefined,
      scan: async () => [],
    });
    expect(() => bare.close()).not.toThrow();
  });

  it("lists drafts in key order and skips malformed values", async () => {
    const port = new MemoryPort();
    const store = new DraftStore(port);
    await store.saveDraft("b.md", "h", DOC, 1);
    await store.saveDraft("a.md", "h", DOC, 2);
    await port.commitBatch("seed:bad", [{ namespace: DRAFT_NAMESPACE, id: "bad.md", value: "{nope" }]);
    const drafts = await store.listDrafts();
    expect(drafts.map((draft) => draft.name)).toEqual(["a.md", "b.md"]);
  });
});

describe("parseDraft", () => {
  it("rejects non-JSON, non-objects, and records missing required fields", () => {
    expect(parseDraft(undefined)).toBeNull();
    expect(parseDraft("{")).toBeNull();
    expect(parseDraft("42")).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x" }))).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x", baseHash: "h", updatedAt: 1 }))).toBeNull();
  });
});

describe("draftSyncDecision", () => {
  const draft = { name: "a.md", baseHash: "h1", doc: DOC, updatedAt: 1 };
  it("is none without a draft, sync on a matching hash, conflict otherwise", () => {
    expect(draftSyncDecision(null, "h1")).toBe("none");
    expect(draftSyncDecision(draft, "h1")).toBe("sync");
    expect(draftSyncDecision(draft, "h2")).toBe("conflict");
    expect(draftSyncDecision(draft, undefined)).toBe("conflict");
  });
});

function makeEditorMocks(initialHash: string): {
  saveBtn: HTMLButtonElement;
  editorContainer: HTMLElement;
} {
  if (typeof document !== "undefined") {
    document.body.innerHTML = `<div id="editor-container" data-hash="${initialHash}"></div><button id="save-btn" disabled>save</button>`;
    return {
      saveBtn: document.getElementById("save-btn") as HTMLButtonElement,
      editorContainer: document.getElementById("editor-container") as HTMLElement,
    };
  }
  const attrs = new Set<string>(["disabled"]);
  // Typed so `this` inside the methods is the stub, not `{}` (TS2339).
  const stub: {
    disabled: boolean;
    textContent: string;
    hasAttribute(name: string): boolean;
    removeAttribute(name: string): void;
    setAttribute(name: string, val: string): void;
  } = {
    disabled: true,
    textContent: "save",
    hasAttribute(name: string): boolean {
      return attrs.has(name);
    },
    removeAttribute(name: string): void {
      attrs.delete(name);
      if (name === "disabled") this.disabled = false;
    },
    setAttribute(name: string, _val: string): void {
      attrs.add(name);
      if (name === "disabled") this.disabled = true;
    },
  };
  const saveBtn = stub as unknown as HTMLButtonElement;
  const editorContainer = {
    dataset: { hash: initialHash } as DOMStringMap,
  } as unknown as HTMLElement;
  return { saveBtn, editorContainer };
}

describe("restoreOfflineDraftState (#17070)", () => {
  it("explicitly enables #save-btn and marks dirty state when baseHash matches currentHash", async () => {
    const { saveBtn, editorContainer } = makeEditorMocks("h1");
    expect(saveBtn.disabled).toBe(true);
    expect(saveBtn.hasAttribute("disabled")).toBe(true);

    const port = new MemoryPort();
    const store = new DraftStore(port);
    await store.saveDraft("note.md", "h1", DOC, 100);

    const saveFn = vi.fn().mockResolvedValue({ ok: true });
    const autoSave = new AutoSaveManager(saveFn);
    const onDirty = vi.fn(() => autoSave.markDirty());

    const result = await restoreOfflineDraftState({
      store,
      filename: "note.md",
      currentHash: "h1",
      saveBtn,
      editorContainer,
      onDirty,
    });

    expect(result.restored).toBe(true);
    expect(result.decision).toBe("sync");
    expect(saveBtn.disabled).toBe(false);
    expect(saveBtn.hasAttribute("disabled")).toBe(false);
    expect(saveBtn.textContent).toBe("save •");
    expect(editorContainer.dataset.dirty).toBe("true");
    expect(editorContainer.dataset.draftRestored).toBe("true");
    expect(onDirty).toHaveBeenCalledTimes(1);
    expect(autoSave.state).toBe("unsaved");

    // User can immediately save the restored draft
    autoSave.saveNow();
    expect(saveFn).toHaveBeenCalledTimes(1);
    autoSave.cancel();
  });

  it("does not enable #save-btn or mark dirty when draft conflicts or is absent", async () => {
    const { saveBtn, editorContainer } = makeEditorMocks("h-server-new");

    const port = new MemoryPort();
    const store = new DraftStore(port);
    await store.saveDraft("note.md", "h-old", DOC, 100);

    const onDirty = vi.fn();
    const conflict = await restoreOfflineDraftState({
      store,
      filename: "note.md",
      currentHash: "h-server-new",
      saveBtn,
      editorContainer,
      onDirty,
    });
    expect(conflict.restored).toBe(false);
    expect(conflict.decision).toBe("conflict");
    expect(saveBtn.disabled).toBe(true);
    expect(onDirty).not.toHaveBeenCalled();

    const none = await restoreOfflineDraftState({
      store,
      filename: "missing.md",
      currentHash: "h-server-new",
      saveBtn,
      editorContainer,
      onDirty,
    });
    expect(none.restored).toBe(false);
    expect(none.decision).toBe("none");
    expect(saveBtn.disabled).toBe(true);
  });
});
