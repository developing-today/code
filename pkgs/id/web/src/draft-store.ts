/**
 * Offline drafts for the id web editor — the store-layer half of
 * #14774 slice 4, wired by #16808.
 *
 * Per the #13918 design record (§7, roadmap item 21): drafts are
 * written locally and synced by the store layer; the service worker
 * stays a cache and never sees a draft. Until this module landed, the
 * IndexedDB request-batch adapter (`pkgs/id/browser`, port contract
 * v2, #10213/#9082) was prototype-only — nothing under `pkgs/id/web`
 * imported it, so a failed save (offline, server error) lost the
 * edited document state outright.
 *
 * What lives here:
 *
 * - `DraftStore`: one draft per document name, stored as a JSON
 *   record in the adapter's `drafts` namespace. Every write is a
 *   single `commitBatch` under a fresh operation ID, so a retried
 *   write dedupes through the port contract instead of duplicating.
 * - Quota rescue (#26291): when a save is rejected for storage
 *   quota, older drafts are evicted oldest-first and the save is
 *   retried, so a full store loses superseded drafts before it can
 *   lose the newest one.
 * - `draftSyncDecision`: the store layer's sync rule. A draft may be
 *   pushed through the normal `/api/save` path only when the server
 *   version it was written against is still the current version;
 *   otherwise the draft conflicts, and conflicts surface here (kept,
 *   logged) rather than silently overwriting a newer server doc.
 *
 * The store is best-effort by design: IndexedDB can be unavailable
 * (private mode, blocked open), and a draft failure must never fail
 * or block a real save. Callers treat every method as fire-and-forget
 * with its own error already logged.
 */

import { IndexedDbStore, type StoreWrite } from "../../browser/src/indexeddb_store";

/** The record-store slice the draft store needs (the adapter's shape). */
export interface RecordStorePort {
  commitBatch(opId: string, writes: StoreWrite[]): Promise<"committed">;
  get(namespace: string, id: string): Promise<string | undefined>;
  scan(namespace: string): Promise<Array<[string, string]>>;
  /** Release the underlying connection, when the port has one. */
  close?(): void;
}

export const DRAFT_DB_NAME = "id-web";
export const DRAFT_NAMESPACE = "drafts";

export interface DraftRecord {
  /** Document name the draft belongs to (the store key). */
  name: string;
  /** Hash of the server version the draft was written against. */
  baseHash: string;
  /** ProseMirror doc JSON, as produced by `getEditorState().doc`. */
  doc: unknown;
  /** Epoch milliseconds of the last local draft write. */
  updatedAt: number;
}

/** Validate and decode one stored draft value; null when malformed. */
export function parseDraft(raw: string | undefined): DraftRecord | null {
  if (raw === undefined) return null;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (typeof record.name !== "string" || typeof record.baseHash !== "string") return null;
  if (
    typeof record.updatedAt !== "number" ||
    !Number.isFinite(record.updatedAt) ||
    record.updatedAt < 0 ||
    !("doc" in record)
  ) {
    return null;
  }
  return {
    name: record.name,
    baseHash: record.baseHash,
    doc: record.doc,
    updatedAt: record.updatedAt,
  };
}

export type DraftSyncDecision = "none" | "sync" | "conflict";

/**
 * Decide what the store layer may do with a draft at editor open.
 * `sync` only when the draft's base version is still current; a
 * missing current hash can never prove that, so it conflicts.
 */
export function draftSyncDecision(draft: DraftRecord | null, currentHash: string | undefined): DraftSyncDecision {
  if (draft === null) return "none";
  return draft.baseHash === currentHash ? "sync" : "conflict";
}

export interface RestoreDraftUiOptions {
  store: Pick<DraftStore, "loadDraft">;
  filename: string;
  currentHash: string | undefined;
  saveBtn: HTMLButtonElement | null;
  editorContainer?: HTMLElement | null;
  onDirty?: (draft: DraftRecord) => void;
}

export interface RestoreDraftUiResult {
  decision: DraftSyncDecision;
  restored: boolean;
  draft: DraftRecord | null;
}

/**
 * Restore a saved offline draft on editor reopen (#17070).
 *
 * When a persisted draft matches the server document (`baseHash === currentHash`),
 * explicitly enables `#save-btn` (clearing both `.disabled` and the HTML `disabled`
 * attribute) and marks dirty state so the user can immediately save the restored
 * draft without making another edit first.
 */
export async function restoreOfflineDraftState(options: RestoreDraftUiOptions): Promise<RestoreDraftUiResult> {
  const draft = await options.store.loadDraft(options.filename);
  const decision = draftSyncDecision(draft, options.currentHash);
  if (decision !== "sync" || draft === null) {
    return { decision, restored: false, draft };
  }
  if (options.saveBtn) {
    options.saveBtn.disabled = false;
    options.saveBtn.removeAttribute("disabled");
    options.saveBtn.textContent = "save •";
  }
  if (options.editorContainer) {
    options.editorContainer.dataset.dirty = "true";
    options.editorContainer.dataset.draftRestored = "true";
  }
  options.onDirty?.(draft);
  return { decision, restored: true, draft };
}

/**
 * True when a store failure is a storage-quota rejection (#26291).
 * IndexedDB surfaces quota as a `QuotaExceededError` DOMException
 * (legacy code 22); other adapters may only carry it in the message.
 */
export function isQuotaExceededError(error: unknown): boolean {
  if (typeof error !== "object" || error === null) return false;
  const candidate = error as { name?: unknown; code?: unknown; message?: unknown };
  if (candidate.name === "QuotaExceededError" || candidate.code === 22) return true;
  return typeof candidate.message === "string" && /quota/i.test(candidate.message);
}

export interface DraftStoreOptions {
  /**
   * Non-blocking notice that quota eviction dropped older drafts to
   * make room for a save (#26291). Called once if drafts were removed,
   * in eviction order, even if the newest draft still could not be saved.
   */
  onQuotaEviction?: (evictedNames: string[], latestSaved: boolean) => void;
}

/** Tell the editor what happened without exposing document names or contents. */
export function showDraftQuotaNotice(doc: Document, evictedCount: number, latestSaved: boolean): void {
  if (evictedCount < 1 || !doc.body) return;
  let notice = doc.querySelector<HTMLElement>("[data-id-draft-quota-notice]");
  if (!notice) {
    notice = doc.createElement("p");
    notice.dataset.idDraftQuotaNotice = "";
    notice.setAttribute("role", "status");
    notice.setAttribute("aria-live", "polite");
    notice.className = "alert alert-warning";
    doc.body.prepend(notice);
  }
  const removed =
    evictedCount === 1
      ? "This browser removed 1 older local draft."
      : "This browser removed " + evictedCount + " older local drafts.";
  notice.textContent =
    removed +
    (latestSaved
      ? " Your latest draft was saved on this device."
      : " Your latest draft could not be saved on this device.");
}

/**
 * A local draft is not a server save. Keep the latest completed attempt's
 * notice separate from the autosave status and invalidate stale async
 * completions when an editor closes, switches, or the server confirms a save.
 * After whole-origin erasure we cannot infer whether a draft ever existed.
 */
export class DraftPersistenceNotice {
  private generation = 0;
  constructor(private readonly doc: Document) {}

  begin(): number {
    return ++this.generation;
  }

  clear(attempt?: number): void {
    if (attempt !== undefined && attempt !== this.generation) return;
    ++this.generation;
    this.doc.querySelector("[data-id-draft-persistence-notice]")?.remove();
  }

  settle(attempt: number, saved: boolean): void {
    if (attempt !== this.generation || !this.doc.body) return;
    let notice = this.doc.querySelector<HTMLElement>("[data-id-draft-persistence-notice]");
    if (!notice) {
      notice = this.doc.createElement("p");
      notice.dataset.idDraftPersistenceNotice = "";
      notice.setAttribute("role", "status");
      notice.setAttribute("aria-live", "polite");
      this.doc.body.prepend(notice);
    }
    notice.className = saved ? "alert alert-info" : "alert alert-warning";
    const message = saved
      ? "A local draft was saved in this browser, not synced to the server. Clearing site data can remove it."
      : "The latest draft could not be saved locally or synced. Keep this editor open and retry saving or export your changes.";
    if (notice.textContent !== message) notice.textContent = message;
  }
}

export class DraftStore {
  private readonly port: RecordStorePort;
  private readonly options: DraftStoreOptions;
  private opCounter = 0;

  constructor(port: RecordStorePort, options: DraftStoreOptions = {}) {
    this.port = port;
    this.options = options;
  }

  /** Open the production store: the IndexedDB adapter, `drafts` namespace. */
  static async open(options: DraftStoreOptions = {}): Promise<DraftStore> {
    const store = await IndexedDbStore.open(DRAFT_DB_NAME, [DRAFT_NAMESPACE]);
    return new DraftStore(store, options);
  }

  private opId(kind: string, name: string, at: number): string {
    this.opCounter += 1;
    return `draft:${kind}:${name}:${at}:${this.opCounter}`;
  }

  /** Persist (or replace) the draft for `name` in one atomic batch. */
  async saveDraft(name: string, baseHash: string, doc: unknown, now = Date.now()): Promise<DraftRecord> {
    const record: DraftRecord = { name, baseHash, doc, updatedAt: now };
    const write: StoreWrite = { namespace: DRAFT_NAMESPACE, id: name, value: JSON.stringify(record) };
    try {
      await this.port.commitBatch(this.opId("save", name, now), [write]);
      return record;
    } catch (error) {
      if (!isQuotaExceededError(error)) throw error;
      return this.saveWithQuotaEviction(name, write, record, now, error);
    }
  }

  /**
   * Quota rescue (#26291): a full store must never lose the newest
   * draft to older, superseded ones. Evict other drafts oldest-first
   * (by `updatedAt`), retrying the save after each eviction, and stop
   * as soon as the save lands. The draft being saved is never a
   * victim. When nothing is left to evict and the save still fails,
   * the original quota error propagates — the store stays best-effort
   * and callers already treat a rejected save as logged-and-skipped.
   */
  private async saveWithQuotaEviction(
    name: string,
    write: StoreWrite,
    record: DraftRecord,
    now: number,
    originalError: unknown,
  ): Promise<DraftRecord> {
    const victims = (await this.listDrafts())
      .filter((draft) => draft.name !== name)
      .sort((a, b) => a.updatedAt - b.updatedAt || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    const evicted: string[] = [];
    let latestSaved = false;
    try {
      for (const victim of victims) {
        await this.clearDraft(victim.name, now);
        evicted.push(victim.name);
        try {
          await this.port.commitBatch(this.opId("save", name, now), [write]);
          latestSaved = true;
          return record;
        } catch (error) {
          if (!isQuotaExceededError(error)) throw error;
        }
      }
      throw originalError;
    } finally {
      if (evicted.length > 0) {
        try {
          this.options.onQuotaEviction?.(evicted, latestSaved);
        } catch {
          // A presentation failure cannot change the storage outcome.
        }
      }
    }
  }

  /** Read the draft for `name`; null when absent or malformed. */
  async loadDraft(name: string): Promise<DraftRecord | null> {
    return parseDraft(await this.port.get(DRAFT_NAMESPACE, name));
  }

  /** All stored drafts, in key order; malformed values are skipped. */
  async listDrafts(): Promise<DraftRecord[]> {
    const entries = await this.port.scan(DRAFT_NAMESPACE);
    const drafts: DraftRecord[] = [];
    for (const [, raw] of entries) {
      const draft = parseDraft(raw);
      if (draft !== null) drafts.push(draft);
    }
    return drafts;
  }

  /** Close the underlying store connection, when the port has one. */
  close(): void {
    this.port.close?.();
  }

  /** Drop the draft for `name` (a successful save or sync consumed it). */
  async clearDraft(name: string, now = Date.now()): Promise<void> {
    await this.port.commitBatch(this.opId("clear", name, now), [{ namespace: DRAFT_NAMESPACE, id: name, value: null }]);
  }
}
