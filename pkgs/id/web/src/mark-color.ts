/**
 * Mark color management for the id web interface.
 *
 * The ID mark ships in eight colorways (see scripts/generate-mark-assets.py
 * and the logo record's BASE.md): green is the default; cyan is the
 * original art; orange, purple, red, yellow, pink and white complete the
 * set. The choice is a per-browser preference persisted in localStorage,
 * following the same pattern as the theme preference in theme.ts.
 */

export type MarkColor =
  | "green"
  | "cyan"
  | "orange"
  | "purple"
  | "red"
  | "yellow"
  | "pink"
  | "white";

export const MARK_COLORS: readonly MarkColor[] = [
  "green",
  "cyan",
  "orange",
  "purple",
  "red",
  "yellow",
  "pink",
  "white",
];

export const DEFAULT_MARK_COLOR: MarkColor = "green";

const MARK_COLOR_STORAGE_KEY = "id-mark-color";

/** The served asset path for a colorway's composite mark image. */
export function markAssetUrl(color: MarkColor): string {
  return `/assets/mark-${color}.png`;
}

/**
 * Get the stored mark color. Falls back to the green default when nothing
 * is stored or the stored value is not a known colorway.
 */
export function getMarkColor(): MarkColor {
  try {
    const stored = localStorage.getItem(MARK_COLOR_STORAGE_KEY);
    if (stored && isValidMarkColor(stored)) return stored;
  } catch {
    // Browser storage is optional. Keep the shell usable in private WebViews.
  }
  return DEFAULT_MARK_COLOR;
}

/**
 * Get the mark color this tab is actually showing (the DOM attribute wins,
 * so SPA swaps keep the color the user already sees).
 */
export function getCurrentTabMarkColor(): MarkColor {
  const domColor = document.documentElement.getAttribute("data-mark-color");
  if (domColor && isValidMarkColor(domColor)) {
    return domColor;
  }
  return getMarkColor();
}

/** Point every rendered mark image at the active colorway's asset. */
export function syncMarkImages(): void {
  const url = markAssetUrl(getCurrentTabMarkColor());
  for (const img of document.querySelectorAll<HTMLImageElement>("img[data-mark-img]")) {
    if (img.getAttribute("src") !== url) img.setAttribute("src", url);
  }
}

/** Reflect the active colorway in the settings page choice buttons. */
export function syncMarkColorButtons(): void {
  const color = getCurrentTabMarkColor();
  for (const button of document.querySelectorAll("button.mark-btn[data-mark-color]")) {
    button.setAttribute("aria-pressed", String(button.getAttribute("data-mark-color") === color));
  }
}

/**
 * Set the active mark color: persist it, reflect it in the DOM attribute,
 * swap every rendered mark image, and notify listeners.
 */
export function setMarkColor(color: MarkColor): void {
  if (!isValidMarkColor(color)) {
    console.error("Invalid mark color:", color);
    return;
  }

  try {
    localStorage.setItem(MARK_COLOR_STORAGE_KEY, color);
  } catch {
    // The DOM remains authoritative for the current tab.
  }

  document.documentElement.setAttribute("data-mark-color", color);
  syncMarkImages();
  syncMarkColorButtons();

  // Cast needed: Datastar overrides Document.dispatchEvent to only accept DatastarSignalEvent
  const event = new CustomEvent("mark-color:change", { detail: { color } });
  (document as unknown as EventTarget).dispatchEvent(event);

  console.log("[mark-color] Switched to", color);
}

/**
 * Initialize the mark color system - apply the stored color on load.
 */
export function initMarkColor(): void {
  const color = getMarkColor();
  document.documentElement.setAttribute("data-mark-color", color);
  syncMarkImages();
  syncMarkColorButtons();

  console.log("[mark-color] Initialized with", color);
}

/**
 * Check if a string is a valid mark color name.
 */
export function isValidMarkColor(color: string): color is MarkColor {
  return (MARK_COLORS as readonly string[]).includes(color);
}
