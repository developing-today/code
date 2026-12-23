/**
 * Auto-save manager for the id web editor.
 *
 * Serializes saves: at most one saveFn() call is ever in flight. A save
 * requested while one is in flight (or while a rate-limit retry is pending)
 * is coalesced into exactly one follow-up attempt, and a save completion
 * only marks the document "saved" when no edit arrived after that save
 * started (tracked with a monotonic edit generation).
 */

/** Result from saveFile() for AutoSaveManager to process */
export type SaveResult = { ok: true } | { ok: false; retryAfterMs?: number; staleBase?: true };

/** Only the save endpoint's explicit stale-base response is a version conflict. */
export function isStaleSaveConflict(status: number, body: string): boolean {
  if (status !== 409) return false;
  try {
    const value: unknown = JSON.parse(body);
    return typeof value === "object" && value !== null &&
      "reason" in value && value.reason === "stale_save_conflict";
  } catch {
    return false;
  }
}

export const AUTOSAVE_DEBOUNCE_MS = 2000;

export type SaveState = "idle" | "unsaved" | "saving" | "saved" | "rate-limited" | "conflict" | "error";

export class AutoSaveManager {
  state: SaveState = "idle";
  private debounceTimer: ReturnType<typeof setTimeout> | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private savedResetTimer: ReturnType<typeof setTimeout> | null = null;
  private saveFn: () => Promise<SaveResult>;
  /** Bumped on every local edit; a save covers edits up to the generation it started at. */
  private editGeneration = 0;
  /** Serialization latch: true while a saveFn() call is unresolved. */
  private saveInFlight = false;
  /** The current attempt, including a coalesced follow-up when one is needed. */
  private activeSavePromise: Promise<SaveResult> | null = null;
  /** A save was requested while one was in flight or a retry was pending; run one follow-up. */
  private followUpRequested = false;
  /** Set by cancel(): the owner closed the editor and dropped this
   * manager, so a save completing afterwards must schedule nothing —
   * no retry, no follow-up, no indicator writes (#2437). */
  private disposed = false;

  constructor(saveFn: () => Promise<SaveResult>) {
    this.saveFn = saveFn;
  }

  /** Called when user makes a local edit (editor:change event) */
  onContentChange(): void {
    this.editGeneration++;

    // Clear any pending timers
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
    if (this.savedResetTimer !== null) {
      clearTimeout(this.savedResetTimer);
      this.savedResetTimer = null;
    }

    this.state = "unsaved";
    this.updateIndicator();

    // Start debounce — save after 2s of no edits
    this.debounceTimer = setTimeout(() => {
      this.debounceTimer = null;
      void this.triggerSave();
    }, AUTOSAVE_DEBOUNCE_MS);
  }

  /**
   * Mark the editor dirty when restoring a saved offline draft (#17070).
   * Transitions to `"unsaved"` and explicitly enables `#save-btn` without
   * waiting for another edit.
   */
  markDirty(): void {
    this.editGeneration++;
    if (this.savedResetTimer !== null) {
      clearTimeout(this.savedResetTimer);
      this.savedResetTimer = null;
    }
    this.state = "unsaved";
    this.updateIndicator();
  }

  /** Called when another client saves (NewVersion received) */
  onNewVersion(): void {
    // A pending rate-limit retry means a save of THIS client's newer
    // snapshot was refused — with the #2466 in-flight exclusion, by the
    // very save whose broadcast this is — so the broadcast version cannot
    // contain that snapshot. Cancelling the retry here would mark
    // never-persisted content as saved and lose it: keep the retry (and
    // the rate-limited state) and let it persist the snapshot when it
    // fires. If the edits had already propagated, the retry is one
    // redundant save — the safe direction.
    if (this.retryTimer !== null) {
      return;
    }
    // Cancel any pending save — their version is newer
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
    if (this.retryTimer !== null) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
    if (this.savedResetTimer !== null) {
      clearTimeout(this.savedResetTimer);
      this.savedResetTimer = null;
    }
    this.followUpRequested = false;

    this.state = "saved";
    this.updateIndicator();

    // Reset indicator after 2s
    this.savedResetTimer = setTimeout(() => {
      this.savedResetTimer = null;
      if (this.state === "saved") {
        this.state = "idle";
        this.updateIndicator();
      }
    }, 2000);
  }

  /** Manual save — Ctrl+S or button click. Cancels debounce and saves immediately. */
  saveNow(): void {
    // Cancel debounce timer — we're saving right now
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
    // Don't save if already saving (button is disabled anyway)
    if (this.state === "saving" || this.state === "rate-limited") {
      return;
    }
    void this.triggerSave();
  }

  /**
   * Persist the latest editor state and wait until its save attempt settles.
   * Rename uses this after making the editor read-only, so moving the file
   * cannot overtake an old-name save that is already in flight.
   */
  flush(): Promise<SaveResult> {
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
    if (this.disposed) return Promise.resolve({ ok: false });
    if (this.saveInFlight) {
      return this.activeSavePromise ?? Promise.resolve({ ok: false });
    }
    if (this.retryTimer !== null) return Promise.resolve({ ok: false });
    if (this.state === "idle" || this.state === "saved") {
      return Promise.resolve({ ok: true });
    }
    return this.triggerSave();
  }

  /** Clean up all timers (called when editor closes). Disposes the
   * manager: a save already in flight may still resolve, but its
   * completion is dropped by onSaveResult (#2437). */
  cancel(): void {
    this.disposed = true;
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
    if (this.retryTimer !== null) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
    if (this.savedResetTimer !== null) {
      clearTimeout(this.savedResetTimer);
      this.savedResetTimer = null;
    }
    this.followUpRequested = false;
    this.state = "idle";
    this.updateIndicator();
  }

  /** Execute the save and handle the result, serialized against other saves */
  private async triggerSave(): Promise<SaveResult> {
    if (this.disposed) {
      // Cancelled while a timer callback or completion was still
      // queued: this manager is dropped, so never start a save (#2437).
      return { ok: false };
    }
    if (this.saveInFlight) {
      // Coalesce into exactly one follow-up once the in-flight save settles.
      this.followUpRequested = true;
      return this.activeSavePromise ?? { ok: false };
    }
    if (this.retryTimer !== null) {
      // A rate-limit retry is already scheduled and will capture the current
      // document when it fires — coalesce into it instead of saving early
      // (which would defeat the backoff) or cancelling it outright.
      this.followUpRequested = true;
      return { ok: false };
    }
    // This save captures the current document, so a pending debounce is moot.
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }

    this.saveInFlight = true;
    this.followUpRequested = false;
    const startGeneration = this.editGeneration;
    this.state = "saving";
    this.updateIndicator();

    const attempt = (async (): Promise<SaveResult> => {
      let result: SaveResult;
      try {
        result = await this.saveFn();
      } catch {
        // A throwing saveFn is a generic save error; never wedge the latch.
        result = { ok: false };
      }
      this.saveInFlight = false;
      if (this.onSaveResult(result, startGeneration)) {
        return this.triggerSave();
      }
      return result;
    })();
    this.activeSavePromise = attempt;
    try {
      return await attempt;
    } finally {
      if (this.activeSavePromise === attempt) this.activeSavePromise = null;
    }
  }

  /** Transition state; return true when a coalesced save must run next. */
  private onSaveResult(result: SaveResult, startGeneration: number): boolean {
    if (this.disposed) {
      // The editor closed while this save was in flight: its completion
      // must not schedule a retry or follow-up, flip state, or write
      // the (now another document's) save indicator (#2437).
      return false;
    }
    if (result.ok) {
      if (this.followUpRequested || this.editGeneration !== startGeneration) {
        // Edits arrived after this save started (or a save was requested
        // during it): this completion does NOT cover them, so the document
        // must not read "saved". Run exactly one follow-up save.
        return true;
      }
      this.state = "saved";
      this.updateIndicator();

      // Reset to idle after 2s
      this.savedResetTimer = setTimeout(() => {
        this.savedResetTimer = null;
        if (this.state === "saved") {
          this.state = "idle";
          this.updateIndicator();
        }
      }, 2000);
      return false;
    } else if (result.retryAfterMs) {
      // Rate limited — schedule retry. The retry captures the document when
      // it fires, so it also serves as the follow-up for any edits that
      // arrived during the failed save: consume the follow-up request here.
      this.followUpRequested = false;
      this.state = "rate-limited";
      this.updateIndicator();

      this.retryTimer = setTimeout(() => {
        this.retryTimer = null;
        void this.triggerSave();
      }, result.retryAfterMs);
      return false;
    } else {
      // Generic error — don't auto-retry a save that covered everything
      // (prevents infinite loops on network outage). But an edit coalesced
      // during this save is not covered by it: consume the request and run
      // exactly one follow-up (#1616). The follow-up starts with the request
      // cleared, so if it also fails generically with no new edits, it stops
      // in the error state below — no retry loop.
      const followUp = this.followUpRequested || this.editGeneration !== startGeneration;
      this.followUpRequested = false;
      this.state = result.staleBase ? "conflict" : "error";
      this.updateIndicator();

      // Keep a version conflict visible until the next editor action rather
      // than replacing it with the generic unsaved label after two seconds.
      if (!result.staleBase) {
        this.savedResetTimer = setTimeout(() => {
          this.savedResetTimer = null;
          if (this.state === "error") {
            this.state = "unsaved";
            this.updateIndicator();
          }
        }, 2000);
      }

      return followUp;
    }
  }

  /** Update the save button text/state to reflect current state */
  updateIndicator(): void {
    if (typeof document === "undefined") return;
    const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;
    if (!saveBtn) return;

    const enable = (): void => {
      saveBtn.disabled = false;
      saveBtn.removeAttribute("disabled");
    };

    switch (this.state) {
      case "idle":
        saveBtn.textContent = "save";
        enable();
        break;
      case "unsaved":
        saveBtn.textContent = "save •";
        enable();
        break;
      case "saving":
        saveBtn.textContent = "saving…";
        saveBtn.disabled = true;
        break;
      case "saved":
        saveBtn.textContent = "saved ✓";
        enable();
        break;
      case "rate-limited":
        saveBtn.textContent = "retry…";
        saveBtn.disabled = true;
        break;
      case "conflict":
        saveBtn.textContent = "save conflict";
        enable();
        break;
      case "error":
        saveBtn.textContent = "error!";
        enable();
        break;
    }
  }
}
