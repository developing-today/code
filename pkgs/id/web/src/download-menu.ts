/**
 * Disclosure behaviour for the editor's download menu.
 *
 * The menu is a list of actions behind the "dl" toggle. Left to the old
 * `classList.toggle("show")` handler, the toggle never told assistive
 * technology whether the menu was open, Escape did nothing (so a keyboard
 * user had to click elsewhere to dismiss it), and picking a format left the
 * menu hanging open. This module is the single owner of that open/closed
 * state so all three paths agree.
 */

export interface DownloadMenuRefs {
  toggle: HTMLElement | null;
  menu: HTMLElement | null;
}

export function downloadMenuRefs(doc: Document = document): DownloadMenuRefs {
  return {
    toggle: doc.getElementById("download-btn"),
    menu: doc.getElementById("download-menu"),
  };
}

export type DownloadActionId = "saved" | "current" | "json";

/**
 * One distinct download the menu can offer.
 *
 * The three actions download three different things, and the shape keeps
 * them from being conflated: `saved` is the last saved copy, reached by
 * its blob href and carrying its hash in the label; `current` is the
 * live buffer, served by the download API with format `raw`; `json` is
 * the current buffer as ProseMirror JSON, served with format `json`.
 * Buffer actions have no href and the saved action has no format, so a
 * caller cannot accidentally serve one action's bytes under another's
 * name.
 */
export interface DownloadMenuAction {
  id: DownloadActionId;
  label: string;
  /** `data-dl-format` value for buffer actions; null for the saved copy. */
  format: string | null;
  /** Blob href for the saved copy; null for buffer actions. */
  href: string | null;
  /** The saved copy's hash, present only on the saved action. */
  savedHash?: string;
}

/**
 * The menu's actions for one document, in menu order.
 *
 * The saved action appears only when a saved hash is known (a document
 * that has never been saved has no saved copy to download), with the
 * hash shown in its label. The JSON action appears only for
 * ProseMirror documents: plain-text documents have no ProseMirror JSON
 * form, so the action is absent rather than offered and failing.
 */
export function downloadMenuActions(
  input: { savedHash?: string | null; isProseMirror?: boolean } = {},
): DownloadMenuAction[] {
  const actions: DownloadMenuAction[] = [];
  const savedHash = input.savedHash?.trim() ? input.savedHash.trim() : null;
  if (savedHash !== null) {
    actions.push({ id: "saved", label: `saved (${savedHash})`, format: null, href: `/blob/${savedHash}`, savedHash });
  }
  actions.push({ id: "current", label: "current", format: "raw", href: null });
  if (input.isProseMirror) {
    actions.push({ id: "json", label: "pm json", format: "json", href: null });
  }
  return actions;
}

/** True when the menu is currently rendered open. */
export function isDownloadMenuOpen(doc: Document = document): boolean {
  const { menu } = downloadMenuRefs(doc);
  return menu?.classList.contains("show") ?? false;
}

/** Mirror the rendered state onto the toggle (disclosure pattern). */
function syncExpanded(toggle: HTMLElement | null, open: boolean): void {
  toggle?.setAttribute("aria-expanded", open ? "true" : "false");
}

/** Open the menu if closed, close it if open. */
export function toggleDownloadMenu(doc: Document = document): void {
  const { toggle, menu } = downloadMenuRefs(doc);
  if (!menu) return;
  const open = menu.classList.toggle("show");
  syncExpanded(toggle, open);
}

/**
 * Close the menu. Returns whether it had been open, so callers can avoid
 * stealing focus when there was nothing to dismiss. `restoreFocus` returns
 * keyboard focus to the toggle instead of letting it fall to the body when
 * the focused menu item disappears.
 */
export function closeDownloadMenu(doc: Document = document, options: { restoreFocus?: boolean } = {}): boolean {
  const { toggle, menu } = downloadMenuRefs(doc);
  if (!menu?.classList.contains("show")) return false;

  menu.classList.remove("show");
  syncExpanded(toggle, false);
  if (options.restoreFocus) toggle?.focus();
  return true;
}
