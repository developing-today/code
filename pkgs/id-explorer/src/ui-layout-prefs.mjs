// Shared persistent UI layout preference store (`id.ui-layout.v1`).
// Used across /try/store/, /try/system/, /try/player/, and /try/super/ so
// sidebar collapse state, control dock position, scale, left-handed mode,
// compact mode, and pinned shortcuts persist consistently while preserving
// per-app custom buttons.

export const LAYOUT_PREFS_KEY = "id.ui-layout.v1";

const VALID_DOCKS = new Set(["top", "bottom", "left", "right"]);
const MAX_PINNED_SHORTCUTS = 12;
const MAX_SHORTCUT_LEN = 64;
const MAX_APP_CUSTOM_ENTRIES = 64;

export function defaultLayoutPrefs() {
  return {
    version: 1,
    sidebarCollapsed: false,
    controlDock: "bottom",
    controlScale: 1,
    leftHanded: false,
    compactMode: false,
    pinnedShortcuts: [],
    appCustomButtons: {},
  };
}

function clampScale(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return 1;
  return Math.max(0.75, Math.min(1.5, Math.round(n * 100) / 100));
}

function normalizeShortcuts(raw) {
  if (!Array.isArray(raw)) return [];
  const out = [];
  const seen = new Set();
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const trimmed = item.trim();
    if (!trimmed || trimmed.length > MAX_SHORTCUT_LEN || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
    if (out.length >= MAX_PINNED_SHORTCUTS) break;
  }
  return out;
}

function normalizeAppCustomButtons(raw) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  const out = {};
  let count = 0;
  for (const [appId, value] of Object.entries(raw)) {
    if (count >= MAX_APP_CUSTOM_ENTRIES) break;
    if (typeof appId !== "string" || !/^[a-zA-Z0-9._-]{1,64}$/.test(appId)) continue;
    if (!value || typeof value !== "object" || Array.isArray(value)) continue;
    out[appId] = { ...value };
    count += 1;
  }
  return out;
}

export function normalizeLayoutPrefs(raw) {
  const base = defaultLayoutPrefs();
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return base;
  const controlDock = typeof raw.controlDock === "string" && VALID_DOCKS.has(raw.controlDock)
    ? raw.controlDock
    : base.controlDock;
  return {
    version: 1,
    sidebarCollapsed: Boolean(raw.sidebarCollapsed),
    controlDock,
    controlScale: clampScale(raw.controlScale),
    leftHanded: Boolean(raw.leftHanded),
    compactMode: Boolean(raw.compactMode),
    pinnedShortcuts: normalizeShortcuts(raw.pinnedShortcuts),
    appCustomButtons: normalizeAppCustomButtons(raw.appCustomButtons),
  };
}

function defaultStorage() {
  try {
    return typeof localStorage !== "undefined" ? localStorage : null;
  } catch {
    return null;
  }
}

export function loadLayoutPrefs(storage = defaultStorage()) {
  if (!storage || typeof storage.getItem !== "function") return defaultLayoutPrefs();
  try {
    const raw = storage.getItem(LAYOUT_PREFS_KEY);
    if (!raw) return defaultLayoutPrefs();
    return normalizeLayoutPrefs(JSON.parse(raw));
  } catch {
    return defaultLayoutPrefs();
  }
}

export function saveLayoutPrefs(patch, storage = defaultStorage()) {
  const current = loadLayoutPrefs(storage);
  const safePatch = patch && typeof patch === "object" && !Array.isArray(patch) ? patch : {};
  const mergedAppCustom =
    safePatch.appCustomButtons && typeof safePatch.appCustomButtons === "object" && !Array.isArray(safePatch.appCustomButtons)
      ? { ...current.appCustomButtons, ...normalizeAppCustomButtons(safePatch.appCustomButtons) }
      : current.appCustomButtons;
  const next = normalizeLayoutPrefs({
    ...current,
    ...safePatch,
    appCustomButtons: mergedAppCustom,
  });
  if (storage && typeof storage.setItem === "function") {
    try {
      storage.setItem(LAYOUT_PREFS_KEY, JSON.stringify(next));
    } catch {
      // Storage quota or privacy mode; still return normalized prefs.
    }
  }
  return next;
}

export function setAppCustomButtons(appId, buttons, storage = defaultStorage()) {
  if (typeof appId !== "string" || !/^[a-zA-Z0-9._-]{1,64}$/.test(appId)) {
    return loadLayoutPrefs(storage);
  }
  const current = loadLayoutPrefs(storage);
  const nextMap = { ...current.appCustomButtons };
  if (buttons == null) {
    delete nextMap[appId];
  } else if (typeof buttons === "object" && !Array.isArray(buttons)) {
    nextMap[appId] = { ...buttons };
  }
  return saveLayoutPrefs({ appCustomButtons: nextMap }, storage);
}

/**
 * Bind a consistent sidebar × close + reopen toggle pair backed by `id.ui-layout.v1`.
 * When `key` is omitted, uses the shared `sidebarCollapsed` flag directly.
 */
export function bindSidebarToggle({
  sidebar,
  closeButton,
  reopenButton,
  storage = defaultStorage(),
  key = "sidebarCollapsed",
  onChange,
} = {}) {
  if (!sidebar) return { isCollapsed: () => false, setCollapsed: () => {}, destroy: () => {} };

  const read = () => {
    const prefs = loadLayoutPrefs(storage);
    return key === "sidebarCollapsed"
      ? Boolean(prefs.sidebarCollapsed)
      : Boolean(prefs.appCustomButtons?.__sidebars?.[key]);
  };

  const write = (collapsed) => {
    const nextCollapsed = Boolean(collapsed);
    if (key === "sidebarCollapsed") {
      saveLayoutPrefs({ sidebarCollapsed: nextCollapsed }, storage);
    } else {
      const current = loadLayoutPrefs(storage);
      const sidebars = { ...(current.appCustomButtons?.__sidebars || {}), [key]: nextCollapsed };
      saveLayoutPrefs({ appCustomButtons: { __sidebars: sidebars } }, storage);
    }
    apply(nextCollapsed);
    onChange?.(nextCollapsed);
  };

  const apply = (collapsed) => {
    const isCol = Boolean(collapsed);
    sidebar.hidden = isCol;
    sidebar.dataset.sidebarCollapsed = String(isCol);
    if (closeButton) {
      closeButton.setAttribute("aria-expanded", String(!isCol));
    }
    if (reopenButton) {
      reopenButton.hidden = !isCol;
      reopenButton.setAttribute("aria-expanded", String(!isCol));
    }
  };

  const onClose = () => write(true);
  const onReopen = () => {
    write(false);
    closeButton?.focus?.({ preventScroll: true });
  };

  closeButton?.addEventListener?.("click", onClose);
  reopenButton?.addEventListener?.("click", onReopen);
  apply(read());

  return {
    isCollapsed: read,
    setCollapsed: write,
    destroy() {
      closeButton?.removeEventListener?.("click", onClose);
      reopenButton?.removeEventListener?.("click", onReopen);
    },
  };
}
