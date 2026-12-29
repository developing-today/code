import { getTheme, type Theme } from "./theme";

/** Display text for the client id shown on the settings page (#1792). */

/**
 * The client id the settings page should show. The in-memory identity
 * wins; the localStorage-persisted identity is the fallback (it is what
 * makes the id stable across in-site navigation). A missing id — or the
 * all-zeros placeholder the original bug report showed ("client id
 * shows 0s") — renders as "Not registered yet", never as a fake id.
 */
export function clientIdForDisplay(
  currentClientId: string | null | undefined,
  storedClientId: string | null | undefined,
): string {
  const candidate = (currentClientId ?? storedClientId ?? "").trim();
  if (!candidate || /^0+$/.test(candidate)) return "Not registered yet";
  return candidate;
}

// ---------------------------------------------------------------------------
// Editor preferences (#26267)
// ---------------------------------------------------------------------------

/**
 * Editor preferences edited from the settings page's Editor Preferences
 * panel. Until #26267 these were only reachable by editing storage by
 * hand (TODO.md deferred web settings to #1792): the theme lived in
 * theme.ts under `id-theme`, and word wrap was a per-editor Alt+Z toggle
 * with no persisted default at all.
 *
 * Storage contract: one JSON record under `id-editor-preferences`.
 * `theme` mirrors the choice also written by theme.ts's setTheme (the
 * panel's theme control calls setTheme, which owns the `id-theme` key
 * and the live DOM update); when no preferences record exists yet, the
 * theme default is whatever getTheme() currently resolves, so the panel
 * never disagrees with the theme already in effect.
 */

/** How the editor caret is presented. */
export type CursorPreference =
  /** The app-drawn cursor (the .ProseMirror caret stays transparent). */
  | "custom"
  /** The browser's native caret (caret-color: auto). */
  | "native";

export interface EditorPreferences {
  theme: Theme;
  /** Default word-wrap state for newly opened editors (Alt+Z toggles live). */
  wrap: boolean;
  cursor: CursorPreference;
}

export const EDITOR_PREFERENCES_STORAGE_KEY = "id-editor-preferences";

/** Window event fired when the settings panel changes a preference. */
export const EDITOR_PREFERENCES_EVENT = "editor-preferences:change";

const THEMES: readonly string[] = ["sneak", "arch", "mech"];
const CURSORS: readonly string[] = ["custom", "native"];

export function defaultEditorPreferences(): EditorPreferences {
  return { theme: getTheme(), wrap: true, cursor: "custom" };
}

type PrefsStorage = Pick<Storage, "getItem" | "setItem">;

function defaultPrefsStorage(): PrefsStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/**
 * Load the persisted editor preferences. Each field validates
 * independently: a junk or missing field falls back to its default
 * instead of discarding the whole record, and a throwing/absent
 * storage yields the defaults.
 */
export function loadEditorPreferences(
  storage: PrefsStorage | null | undefined = defaultPrefsStorage(),
): EditorPreferences {
  const prefs = defaultEditorPreferences();
  if (!storage) return prefs;
  let raw: string | null;
  try {
    raw = storage.getItem(EDITOR_PREFERENCES_STORAGE_KEY);
  } catch {
    return prefs;
  }
  if (!raw) return prefs;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return prefs;
  }
  if (typeof parsed !== "object" || parsed === null) return prefs;
  const record = parsed as Record<string, unknown>;
  if (typeof record.theme === "string" && THEMES.includes(record.theme)) {
    prefs.theme = record.theme as Theme;
  }
  if (typeof record.wrap === "boolean") prefs.wrap = record.wrap;
  if (typeof record.cursor === "string" && CURSORS.includes(record.cursor)) {
    prefs.cursor = record.cursor as CursorPreference;
  }
  return prefs;
}

/** Persist the full preferences record. Best-effort, like theme storage. */
export function saveEditorPreferences(
  prefs: EditorPreferences,
  storage: PrefsStorage | null | undefined = defaultPrefsStorage(),
): void {
  if (!storage) return;
  try {
    storage.setItem(EDITOR_PREFERENCES_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Browser storage is optional; the live change still applies.
  }
}
