/**
 * Save-shortcut predicate for the id web editor (#2951, #26208).
 *
 * Matches Ctrl/Cmd+S by the produced key value first (`event.key`),
 * with the physical key code (`event.code === "KeyS"`) as a fallback:
 *
 * - Key-first covers layouts and remappings where the key labelled /
 *   bound to "s" does not sit at the QWERTY S position, so its `code`
 *   is not "KeyS" (AZERTY-style and remapped inputs, #26208).
 * - The code fallback keeps the #2951 behaviour: CapsLock yields key
 *   "S", and non-Latin layouts yield e.g. "ы" on the same physical
 *   key — both still save.
 *
 * Ctrl+Shift+S is excluded so the editor's strikethrough binding
 * keeps working, and no non-save key triggers a save: a key value
 * other than "s"/"S" only matches when the physical code is "KeyS".
 */

export interface SaveShortcutEvent {
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  code: string;
  key?: string;
}

export function isSaveShortcut(event: SaveShortcutEvent): boolean {
  if (!(event.ctrlKey || event.metaKey) || event.shiftKey) return false;
  if (typeof event.key === "string" && event.key.toLowerCase() === "s") return true;
  return event.code === "KeyS";
}
