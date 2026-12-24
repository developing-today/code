// Shared lightweight app shell for ID Launchpad & sibling browser apps.
// Keeps Super (#hud / data-shell-mode="super") and framed cabinets (data-cabinet)
// free of a duplicate top bar while still listening for live `id-sync-state` events.

export const SHELL_APPS = Object.freeze([
  Object.freeze({ id: "super", label: "Super", href: "/try/super/" }),
  Object.freeze({ id: "store", label: "Launchpad", href: "/try/store/" }),
  Object.freeze({ id: "graph", label: "Graph", href: "/try/graph/" }),
  Object.freeze({ id: "pages", label: "Pages", href: "/try/pages/" }),
  Object.freeze({ id: "replays", label: "Replays", href: "/try/player/replays/" }),
  Object.freeze({ id: "community", label: "Community", href: "/try/community/" }),
]);

const KNOWN_STATES = new Set(["synced", "uploading", "queued", "offline", "local-cache"]);
const LISTENER_KEY = "__idShellSyncListenerInstalled";

function safeLabel(value) {
  if (typeof value !== "string") return "";
  // Strip control characters and clamp length before assigning to textContent.
  const cleaned = value.replace(/[\u0000-\u001f\u007f]/g, "").trim();
  return cleaned.length > 80 ? cleaned.slice(0, 79) + "…" : cleaned;
}

export function syncStateLabel(detail) {
  const input = detail && typeof detail === "object" ? detail : {};
  const rawState = typeof input.state === "string" ? input.state : "";
  const state = KNOWN_STATES.has(rawState) ? rawState : "local-cache";
  const pending = Number.isFinite(input.pending) && input.pending > 0 ? Math.floor(input.pending) : 0;
  const custom = safeLabel(input.label);

  if (custom && KNOWN_STATES.has(rawState)) {
    return { state, text: custom };
  }
  switch (state) {
    case "synced":
      return { state, text: "Synced to Cloudflare" };
    case "uploading":
      return { state, text: pending > 0 ? `Uploading (${pending})…` : "Uploading…" };
    case "queued":
      return { state, text: pending > 0 ? `Queued offline (${pending}) · syncing` : "Queued offline · syncing" };
    case "offline":
      return { state, text: pending > 0 ? `Offline (${pending}) · queued locally` : "Offline · queued locally" };
    default:
      return { state: "local-cache", text: "Cached locally" };
  }
}

export function shouldMountShell(doc) {
  if (!doc || !doc.body) return false;
  if (doc.body.hasAttribute?.("data-cabinet")) return false;
  if (doc.body.getAttribute?.("data-shell-mode") === "super") return false;
  if (doc.querySelector?.("#hud")) return false;
  return true;
}

export function updateSyncBadge(detail, doc = typeof document !== "undefined" ? document : null) {
  const info = syncStateLabel(detail);
  if (!doc || typeof doc.querySelectorAll !== "function") return info;
  const badges = doc.querySelectorAll("[data-id-sync-badge]");
  for (const badge of badges) {
    if (badge.dataset) badge.dataset.state = info.state;
    else badge.setAttribute?.("data-state", info.state);
    badge.textContent = info.text;
  }
  return info;
}

export function installSyncListener(
  win = typeof window !== "undefined" ? window : null,
  doc = typeof document !== "undefined" ? document : null,
) {
  if (!win || typeof win.addEventListener !== "function") return false;
  if (win[LISTENER_KEY]) return false;
  win[LISTENER_KEY] = true;
  win.addEventListener("id-sync-state", (event) => {
    updateSyncBadge(event?.detail, doc);
  });
  return true;
}

function isCurrentPath(appHref, pathname) {
  if (!pathname || typeof pathname !== "string") return false;
  if (pathname === appHref) return true;
  if (appHref === "/try/player/replays/") return pathname.startsWith("/try/player/replays");
  return pathname === appHref.slice(0, -1);
}

export function mountShell(options = {}) {
  const doc = options.document ?? (typeof document !== "undefined" ? document : null);
  const win = options.window ?? (typeof window !== "undefined" ? window : null);
  const pathname = options.pathname ?? win?.location?.pathname ?? "";
  const force = Boolean(options.force);

  // Always wire the live sync event listener even on opt-out hosts (Super / cabinets).
  installSyncListener(win, doc);

  if (!doc || !doc.body) return null;
  if (!force && !shouldMountShell(doc)) {
    // Still seed any pre-existing badge cleanly without adding a second top bar.
    if (options.initialSync) updateSyncBadge(options.initialSync, doc);
    return null;
  }
  const existing = doc.querySelector?.(".id-shell");
  if (existing) {
    if (options.initialSync) updateSyncBadge(options.initialSync, doc);
    return existing;
  }

  const bar = doc.createElement("header");
  bar.className = "id-shell";
  bar.setAttribute("role", "banner");
  bar.setAttribute("data-id-shell", "1");

  const start = doc.createElement("div");
  start.className = "id-shell-start";

  const home = doc.createElement("a");
  home.className = "id-shell-home";
  home.href = "/try/store/";
  home.textContent = "ID";
  home.setAttribute("aria-label", "Back to Launchpad");
  start.append(home);

  const toggle = doc.createElement("button");
  toggle.type = "button";
  toggle.className = "id-shell-toggle";
  toggle.textContent = "Apps";
  toggle.setAttribute("aria-expanded", "false");
  toggle.setAttribute("aria-controls", "id-shell-nav");
  start.append(toggle);

  const nav = doc.createElement("nav");
  nav.className = "id-shell-nav";
  nav.id = "id-shell-nav";
  nav.setAttribute("aria-label", "ID apps");
  nav.setAttribute("data-open", "false");

  for (const app of SHELL_APPS) {
    const link = doc.createElement("a");
    link.href = app.href;
    link.textContent = app.label;
    if (isCurrentPath(app.href, pathname)) {
      link.setAttribute("aria-current", "page");
    }
    nav.append(link);
  }

  toggle.addEventListener("click", () => {
    const open = nav.getAttribute("data-open") === "true";
    nav.setAttribute("data-open", open ? "false" : "true");
    toggle.setAttribute("aria-expanded", open ? "false" : "true");
  });

  const end = doc.createElement("div");
  end.className = "id-shell-end";

  const sync = doc.createElement("span");
  sync.className = "id-shell-sync";
  sync.setAttribute("data-id-sync-badge", "");
  sync.setAttribute("role", "status");
  sync.setAttribute("aria-live", "polite");
  const initial = syncStateLabel(options.initialSync ?? { state: "local-cache" });
  sync.setAttribute("data-state", initial.state);
  sync.textContent = initial.text;

  // Profile chip always links straight to /try/community/ (never ?account=1 or ?signin=1).
  const profile = doc.createElement("a");
  profile.className = "id-shell-profile";
  profile.href = "/try/community/";
  profile.textContent = "Profile";
  profile.setAttribute("aria-label", "Open profile and linked accounts");

  end.append(sync, profile);
  bar.append(start, nav, end);

  if (typeof doc.body.prepend === "function") doc.body.prepend(bar);
  else if (typeof doc.body.insertBefore === "function") doc.body.insertBefore(bar, doc.body.firstChild ?? null);
  else doc.body.append?.(bar);

  return bar;
}

if (typeof document !== "undefined" && typeof window !== "undefined") {
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => mountShell(), { once: true });
  } else {
    mountShell();
  }
}
