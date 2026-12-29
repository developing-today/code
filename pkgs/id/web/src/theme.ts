/**
 * Theme management for the id web interface.
 * All themes use #000 black background with different accent colors:
 * - sneak: blue (default)
 * - arch: green
 * - mech: orange
 */

export type Theme = "sneak" | "arch" | "mech";

const THEME_STORAGE_KEY = "id-theme";

/**
 * Get the currently active theme from localStorage.
 */
export function getTheme(): Theme {
  try {
    const stored = localStorage.getItem(THEME_STORAGE_KEY);
    if (stored && isValidTheme(stored)) return stored;
  } catch {
    // Browser storage is optional. Keep the shell usable in private WebViews.
  }
  return "sneak";
}

/**
 * Get the current theme from the DOM (what this tab is actually showing).
 */
export function getCurrentTabTheme(): Theme {
  const domTheme = document.documentElement.getAttribute("data-theme");
  if (domTheme && isValidTheme(domTheme)) {
    return domTheme;
  }
  return getTheme();
}

/** Reflect the active theme in every header and settings group, including SPA swaps. */
export function syncThemeButtons(): void {
  const theme = getCurrentTabTheme();
  for (const button of document.querySelectorAll("button.theme-btn[data-theme]")) {
    button.setAttribute("aria-pressed", String(button.getAttribute("data-theme") === theme));
  }
}

/**
 * Set the active theme.
 */
export function setTheme(theme: Theme): void {
  if (!isValidTheme(theme)) {
    console.error("Invalid theme:", theme);
    return;
  }

  try {
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // The DOM remains authoritative for the current tab.
  }

  // Update document attribute
  document.documentElement.setAttribute("data-theme", theme);
  syncThemeButtons();

  // Dispatch event for any listeners
  // Cast needed: Datastar overrides Document.dispatchEvent to only accept DatastarSignalEvent
  const event = new CustomEvent("theme:change", { detail: { theme } });
  (document as unknown as EventTarget).dispatchEvent(event);

  console.log("[theme] Switched to", theme);
}

/**
 * Initialize theme system - apply stored theme on load.
 */
export function initTheme(): void {
  const theme = getTheme();
  document.documentElement.setAttribute("data-theme", theme);
  syncThemeButtons();

  // Add keyboard shortcut for theme cycling (Alt+T)
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.repeat && event.code === "KeyT") {
      event.preventDefault();
      cycleTheme();
    }
  });

  console.log("[theme] Initialized with", theme);
}

/**
 * Cycle through available themes based on what this tab is currently showing.
 */
export function cycleTheme(): void {
  const themes: Theme[] = ["sneak", "arch", "mech"];
  const current = getCurrentTabTheme();
  const currentIndex = themes.indexOf(current);
  const nextIndex = (currentIndex + 1) % themes.length;
  setTheme(themes[nextIndex]);
}

/**
 * Check if a string is a valid theme name.
 */
function isValidTheme(theme: string): theme is Theme {
  return ["sneak", "arch", "mech"].includes(theme);
}
