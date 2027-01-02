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
  DraftPersistenceNotice,
  draftSyncDecision,
  isQuotaExceededError,
  parseDraft,
  restoreOfflineDraftState,
  showDraftQuotaNotice,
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

/**
 * A port with a hard byte budget over stored values (#26291 oracle):
 * a batch that would push the total stored size over the budget is
 * rejected with a QuotaExceededError DOMException, exactly as
 * IndexedDB rejects an over-quota transaction; delete writes free
 * their bytes again.
 */
class QuotaPort implements RecordStorePort {
  private readonly data = new Map<string, string>();
  private readonly appliedOps = new Set<string>();

  constructor(private readonly budgetBytes: number) {}

  private totalBytes(): number {
    let total = 0;
    for (const value of this.data.values()) total += value.length;
    return total;
  }

  async commitBatch(opId: string, writes: StoreWrite[]): Promise<"committed"> {
    if (this.appliedOps.has(opId)) return "committed";
    let projected = this.totalBytes();
    for (const write of writes) {
      const existing = this.data.get(write.id);
      if (existing !== undefined) projected -= existing.length;
      if (write.value !== null) projected += write.value.length;
    }
    if (projected > this.budgetBytes) {
      throw new DOMException("storage quota exceeded", "QuotaExceededError");
    }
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

describe("DraftStore quota eviction (#26291)", () => {
  const BIG_DOC = { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "x".repeat(200) }] }] };

  it("evicts the oldest superseded draft so the newest save lands under quota pressure", async () => {
    // Budget fits roughly two drafts: seeding two leaves no room for
    // the third until the oldest is evicted.
    const oneDraftBytes = JSON.stringify({ name: "old.md", baseHash: "h", doc: BIG_DOC, updatedAt: 100 }).length;

    const port = new QuotaPort(oneDraftBytes * 2 + 10);
    const notices: string[][] = [];
    const store = new DraftStore(port, { onQuotaEviction: (names) => notices.push(names) });
    await store.saveDraft("old.md", "h", BIG_DOC, 100);
    await store.saveDraft("newer.md", "h", BIG_DOC, 200);

    const saved = await store.saveDraft("current.md", "h", BIG_DOC, 300);
    expect(saved.name).toBe("current.md");
    expect(await store.loadDraft("current.md")).toEqual(saved);
    // Oldest-first: old.md is gone, the newer superseded draft survives.
    expect(await store.loadDraft("old.md")).toBeNull();
    expect(await store.loadDraft("newer.md")).not.toBeNull();
    expect(notices).toEqual([["old.md"]]);
  });

  it("never evicts the draft being saved, and rethrows quota when nothing can be evicted", async () => {
    const port = new QuotaPort(10); // smaller than any single draft record
    const store = new DraftStore(port);
    await expect(store.saveDraft("only.md", "h", DOC, 1)).rejects.toMatchObject({ name: "QuotaExceededError" });
  });

  it("does not evict anything for non-quota failures", async () => {
    const port = new MemoryPort();
    const failing: RecordStorePort = {
      commitBatch: async (opId, writes) => {
        // Let deletes through; fail saves with a non-quota error.
        if (writes.every((write) => write.value === null)) return port.commitBatch(opId, writes);
        throw new Error("adapter exploded");
      },
      get: (namespace, id) => port.get(namespace, id),
      scan: (namespace) => port.scan(namespace),
    };
    const store = new DraftStore(failing);
    await port.commitBatch("seed:1", [
      {
        namespace: DRAFT_NAMESPACE,
        id: "keep.md",
        value: JSON.stringify({ name: "keep.md", baseHash: "h", doc: DOC, updatedAt: 1 }),
      },
    ]);
    await expect(store.saveDraft("x.md", "h", DOC, 2)).rejects.toThrow("adapter exploded");
    expect(await store.loadDraft("keep.md")).not.toBeNull();
  });

  it("breaks updatedAt ties deterministically by draft name during quota eviction", async () => {
    const oneDraftBytes = JSON.stringify({ name: "alpha.md", baseHash: "h", doc: BIG_DOC, updatedAt: 100 }).length;
    const port = new QuotaPort(oneDraftBytes * 2 + 12);
    const notices: string[][] = [];
    const store = new DraftStore(port, { onQuotaEviction: (names) => notices.push(names) });
    await store.saveDraft("zeta.md", "h", BIG_DOC, 100);
    await store.saveDraft("alpha.md", "h", BIG_DOC, 100);

    await store.saveDraft("current.md", "h", BIG_DOC, 200);
    expect(await store.loadDraft("alpha.md")).toBeNull();
    expect(await store.loadDraft("zeta.md")).not.toBeNull();
    expect(notices).toEqual([["alpha.md"]]);
  });

  it("evicts multiple oldest drafts when freeing one draft is not enough", async () => {
    const smallBytes = JSON.stringify({ name: "a.md", baseHash: "h", doc: DOC, updatedAt: 10 }).length;
    const bigBytes = JSON.stringify({ name: "big.md", baseHash: "h", doc: BIG_DOC, updatedAt: 30 }).length;
    const port = new QuotaPort(bigBytes + smallBytes - 1);
    const notices: string[][] = [];
    const store = new DraftStore(port, { onQuotaEviction: (names) => notices.push(names) });
    await store.saveDraft("first.md", "h", DOC, 10);
    await store.saveDraft("second.md", "h", DOC, 20);

    const saved = await store.saveDraft("big.md", "h", BIG_DOC, 30);
    expect(saved.name).toBe("big.md");
    expect(await store.loadDraft("first.md")).toBeNull();
    expect(await store.loadDraft("second.md")).toBeNull();
    expect(notices).toEqual([["first.md", "second.md"]]);
  });

  it("announces removals even if the latest draft cannot be saved", async () => {
    const port = new QuotaPort(JSON.stringify({ name: "old.md", baseHash: "h", doc: DOC, updatedAt: 1 }).length + 10);
    const callback = vi.fn((names: string[], saved: boolean) => showDraftQuotaNotice(document, names.length, saved));
    const store = new DraftStore(port, { onQuotaEviction: callback });
    await store.saveDraft("old.md", "h", DOC, 1);
    await expect(store.saveDraft("new.md", "h", BIG_DOC, 2)).rejects.toMatchObject({ name: "QuotaExceededError" });
    expect(callback).toHaveBeenCalledExactlyOnceWith(["old.md"], false);
    const notice = document.querySelector("[data-id-draft-quota-notice]");
    expect(notice?.getAttribute("role")).toBe("status");
    expect(notice?.textContent).toBe(
      "This browser removed 1 older local draft. Your latest draft could not be saved on this device.",
    );
    showDraftQuotaNotice(document, 2, true);
    expect(document.querySelectorAll("[data-id-draft-quota-notice]")).toHaveLength(1);
    expect(notice?.textContent).toBe(
      "This browser removed 2 older local drafts. Your latest draft was saved on this device.",
    );
    notice?.remove();
  });

  it("recognises quota errors by name, legacy code, and message", () => {
    expect(isQuotaExceededError(new DOMException("x", "QuotaExceededError"))).toBe(true);
    expect(isQuotaExceededError(Object.assign(new Error("x"), { code: 22 }))).toBe(true);
    expect(isQuotaExceededError(new Error("NS_ERROR_DOM_QUOTA_REACHED"))).toBe(true);
    expect(isQuotaExceededError(new Error("adapter exploded"))).toBe(false);
    expect(isQuotaExceededError("QuotaExceededError")).toBe(false);
    expect(isQuotaExceededError(null)).toBe(false);
  });
});

describe("parseDraft", () => {
  it("rejects non-JSON, non-objects, and records missing required fields", () => {
    expect(parseDraft(undefined)).toBeNull();
    expect(parseDraft("{")).toBeNull();
    expect(parseDraft("42")).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x" }))).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x", baseHash: "h", updatedAt: 1 }))).toBeNull();
    expect(parseDraft(JSON.stringify([]))).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x", baseHash: "h", doc: DOC, updatedAt: -1 }))).toBeNull();
    expect(parseDraft(JSON.stringify({ name: "x", baseHash: "h", doc: DOC, updatedAt: null }))).toBeNull();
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
  const saveBtn = {
    disabled: true,
    textContent: "save",
    hasAttribute(name: string): boolean {
      return attrs.has(name);
    },
    removeAttribute(this: { disabled: boolean }, name: string): void {
      attrs.delete(name);
      if (name === "disabled") this.disabled = false;
    },
    setAttribute(this: { disabled: boolean }, name: string, _val: string): void {
      attrs.add(name);
      if (name === "disabled") this.disabled = true;
    },
  } as unknown as HTMLButtonElement;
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

describe("DraftPersistenceNotice", () => {
  it("distinguishes local-only save, unavailable/refused draft, and stale completions", () => {
    const status = new DraftPersistenceNotice(document);
    const first = status.begin();
    expect(document.querySelector("[data-id-draft-persistence-notice]")).toBeNull();
    status.settle(first, true);
    const notice = document.querySelector("[data-id-draft-persistence-notice]");
    expect(notice?.getAttribute("role")).toBe("status");
    expect(notice?.getAttribute("aria-live")).toBe("polite");
    expect(notice?.textContent).toContain("not synced to the server");
    expect(notice?.textContent).toContain("Clearing site data can remove it");
    const second = status.begin();
    status.settle(second, false);
    expect(notice?.textContent).toContain("could not be saved locally or synced");
    status.settle(first, true);
    status.clear(first);
    expect(notice?.textContent).toContain("could not be saved locally or synced");
    expect(document.querySelectorAll("[data-id-draft-persistence-notice]")).toHaveLength(1);
    status.clear();
    status.settle(second, false);
    expect(document.querySelector("[data-id-draft-persistence-notice]")).toBeNull();
  });
});
