/**
 * Main entry point for the id web interface.
 * Initializes SPA navigation, the ProseMirror editor, and theme switching.
 */

import "@starfederation/datastar";
import { initHome } from "./home";
import "./world";
import "./world";
import { AutoSaveManager, type SaveResult } from "./auto-save";
import { DraftStore, restoreOfflineDraftState } from "./draft-store";
import { buildCollabWsUrl, type CollabConnection, initCollab } from "./collab";
import { type EditorInstance, getEditorState } from "./editor";
import { updateHeaderSubtitle } from "./header-subtitle";
import {
  identityNeedsRefresh,
  meResponseCarriesName,
  parseIdentityMeResponse,
  parseIdentityNameResponse,
  parseIdentityRegisterResponse,
} from "./identity-refresh";
import { clientIdForDisplay } from "./settings-identity";
import { closeDownloadMenu, toggleDownloadMenu } from "./download-menu";
import { closeImageBrowser } from "./image-browser";
import { createNavigation } from "./navigation";
import { resolveSaveFilename } from "./save-filename";
import { parseTagsResponse, parseTagWsEvent } from "./tags-response";
import {
  isCopyFileResponse,
  isNewFileResponse,
  isRenameFileResponse,
  isSaveFileResponse,
  isSendFileResponse,
} from "./file-op-responses";
import { isSaveShortcut } from "./save-shortcut";
import { registerShellServiceWorker } from "./sw-policy";
import { cycleTheme, initTheme, setTheme, type Theme } from "./theme";

/**
 * The offline-draft store (#16808), opened lazily on first use.
 * IndexedDB can be unavailable (private mode, blocked open); the
 * promise then resolves null and drafts degrade to no-ops — a draft
 * failure must never break editing or saving.
 */
let draftStorePromise: Promise<DraftStore | null> | null = null;

function getDraftStore(): Promise<DraftStore | null> {
  if (draftStorePromise === null) {
    draftStorePromise = DraftStore.open().catch((err: unknown) => {
      console.warn("[id] Draft store unavailable:", err);
      return null;
    });
  }
  return draftStorePromise;
}

declare global {
  interface Window {
    idApp: IdApp;
    cycleTheme: typeof cycleTheme;
  }
}

interface IdApp {
  collab: CollabConnection | null;
  tagsWs: WebSocket | null;
  tagsWsReconnectAttempts: number;
  setTheme: (theme: Theme) => void;
  openEditor: (docId: string) => Promise<void>;
  closeEditor: () => void;
  saveFile: () => Promise<SaveResult>;
  createFile: (event: Event) => Promise<void>;
  downloadFile: (format: string) => Promise<void>;
  renameFile: () => Promise<void>;
  copyFile: () => Promise<void>;
  connectTagsWs: () => void;
  disconnectTagsWs: () => void;
  loadFileTags: (filename: string) => Promise<void>;
  renderEditorTags: (tags: Array<{ key: string; value: string | null }>) => void;
  renderEditorTagsLoadError: () => void;
  addTagInline: () => Promise<void>;
  removeTag: (subject: string, key: string, value: string | null) => Promise<void>;
  bulkAddTag: () => Promise<void>;
  bulkSendToServer: () => Promise<void>;
  bulkClearSelection: () => void;
  initBulkSelect: () => void;
  navHistory: string[];
  currentPath: string;
  lastFilename: string | null;
  lastFilePath: string | null;
  autoSave: AutoSaveManager | null;
  persistDraft: (filename: string, baseHash: string, doc: unknown) => void;
  dropDraft: (filename: string) => void;
  syncDraft: (filename: string) => Promise<void>;
  _editorChangeHandler: (() => void) | null;
  triggerSave: () => void;
}

// =============================================================================
// Client Identity Management
// =============================================================================

const IDENTITY_TOKEN_KEY = "id_identity_token";
const IDENTITY_NAME_KEY = "id_identity_name";
const IDENTITY_CLIENT_ID_KEY = "id_identity_client_id";
const IDENTITY_REFRESHED_AT_KEY = "id_identity_refreshed_at";

/** How often to re-validate identity with the server (milliseconds). */
const IDENTITY_REFRESH_INTERVAL_MS = 24 * 60 * 60 * 1000; // 24 hours

/** Stored identity state from localStorage. */
interface IdentityState {
  token: string;
  clientId: string;
  name: string | null;
}

/** Read identity from localStorage (if exists). */
function getStoredIdentity(): IdentityState | null {
  const token = localStorage.getItem(IDENTITY_TOKEN_KEY);
  const clientId = localStorage.getItem(IDENTITY_CLIENT_ID_KEY);
  if (!token || !clientId) return null;
  return {
    token,
    clientId,
    name: localStorage.getItem(IDENTITY_NAME_KEY),
  };
}

/** Save identity to localStorage. Also records the current time as last refresh. */
function saveIdentity(token: string, clientId: string, name: string | null): void {
  localStorage.setItem(IDENTITY_TOKEN_KEY, token);
  localStorage.setItem(IDENTITY_CLIENT_ID_KEY, clientId);
  localStorage.setItem(IDENTITY_REFRESHED_AT_KEY, Date.now().toString());
  if (name) {
    localStorage.setItem(IDENTITY_NAME_KEY, name);
  } else {
    localStorage.removeItem(IDENTITY_NAME_KEY);
  }
}

/** Update the display name in localStorage (keeps token/clientId). */
function updateStoredName(name: string | null): void {
  if (name) {
    localStorage.setItem(IDENTITY_NAME_KEY, name);
  } else {
    localStorage.removeItem(IDENTITY_NAME_KEY);
  }
}

/** Check if the identity token needs refreshing (older than 24h). */
function needsRefresh(): boolean {
  return identityNeedsRefresh(
    localStorage.getItem(IDENTITY_REFRESHED_AT_KEY),
    Date.now(),
    IDENTITY_REFRESH_INTERVAL_MS,
  );
}

/**
 * Called when the server sends a refreshed token via WS AUTH_OK.
 * Saves the new token to localStorage without a full re-validation.
 */
function handleTokenRefresh(freshToken: string): void {
  const stored = getStoredIdentity();
  if (stored) {
    saveIdentity(freshToken, stored.clientId, stored.name);
    if (currentIdentity) {
      currentIdentity.token = freshToken;
    }
    console.log("[id] Token refreshed via WS AUTH_OK");
  }
}

/**
 * Ensure we have a valid identity. Checks localStorage first,
 * validates with server, registers if needed.
 * Returns the identity state or null on failure.
 */
async function ensureIdentity(): Promise<IdentityState | null> {
  // Check localStorage for existing identity
  const stored = getStoredIdentity();
  if (stored) {
    // Validate token with server
    try {
      const resp = await fetch(`/api/identity/me?token=${encodeURIComponent(stored.token)}`);
      if (resp.ok) {
        const rawBody: unknown = await resp.json();
        const data = parseIdentityMeResponse(rawBody);
        // A wrong-shape me body carrying no name field at all must not
        // wipe the stored display name (#7838): the parser maps an
        // absent name to null, so presence is checked on the raw body.
        const nameCarried = meResponseCarriesName(rawBody);
        // Server returns a refreshed token on each validation, resetting the
        // 30-day expiry clock. Save it so the client stays authenticated as
        // long as they visit within every 30 days.
        if (data.token) {
          stored.token = data.token;
          saveIdentity(stored.token, stored.clientId, nameCarried ? data.name : stored.name);
        }
        // Update name from server (may have changed via another tab/session)
        const serverName = data.name;
        if (nameCarried && serverName !== stored.name) {
          updateStoredName(serverName);
          stored.name = serverName;
        }
        console.log("[id] Identity validated:", stored.clientId, stored.name);
        return stored;
      }
      // Token invalid — fall through to register
      console.log("[id] Stored token invalid, re-registering");
    } catch (err) {
      console.warn("[id] Identity check failed:", err);
      // Network error — use stored identity optimistically
      return stored;
    }
  }

  // Register new identity
  try {
    const resp = await fetch("/api/identity/register", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: null }),
    });
    if (!resp.ok) {
      console.error("[id] Identity registration failed:", resp.status);
      return null;
    }
    const data = parseIdentityRegisterResponse(await resp.json());
    const identity: IdentityState = {
      token: data.token,
      clientId: data.clientId,
      name: data.name,
    };
    saveIdentity(identity.token, identity.clientId, identity.name);
    console.log("[id] New identity registered:", identity.clientId);
    return identity;
  } catch (err) {
    console.error("[id] Identity registration error:", err);
    return null;
  }
}

/**
 * Update the display name on the server and in localStorage.
 * Returns the updated name or null on failure.
 */
async function updateDisplayName(token: string, name: string | null): Promise<string | null> {
  try {
    const resp = await fetch("/api/identity/name", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token, name: name || null }),
    });
    if (!resp.ok) {
      console.error("[id] Name update failed:", resp.status);
      return null;
    }
    const data = parseIdentityNameResponse(await resp.json());
    const updatedName = data.name;
    updateStoredName(updatedName);
    console.log("[id] Display name updated:", updatedName);
    return updatedName;
  } catch (err) {
    console.error("[id] Name update error:", err);
    return null;
  }
}

// Global identity state (initialized in init())
let currentIdentity: IdentityState | null = null;

/**
 * Update the editor status indicator.
 */
function updateStatus(status: "connecting" | "connected" | "disconnected" | "error"): void {
  const statusEl = document.getElementById("editor-status");
  if (!statusEl) return;

  const statusText: Record<string, string> = {
    connecting: "connecting...",
    connected: "connected",
    disconnected: "disconnected",
    error: "error",
  };

  statusEl.textContent = statusText[status] || status;
  statusEl.className = `editor-status status-${status}`;
}

/**
 * Initialize scroll-show behavior for inline header and footer.
 *
 * Header: In normal flow at top. When scrolled past, becomes fixed and
 *         shows on scroll-up, hides on scroll-down.
 *
 * Footer: In normal flow at bottom. When not at bottom, becomes fixed and
 *         shows on scroll-up (with header), hides on scroll-down.
 *         Also shows when at top (with header).
 */
function initScrollShowHeader(
  headerSelector: string = ".editor-inline-header",
  footerSelector: string = ".editor-inline-footer",
): (() => void) | null {
  const header = document.querySelector(headerSelector) as HTMLElement | null;
  const footer = document.querySelector(footerSelector) as HTMLElement | null;

  if (!header) {
    return null;
  }

  const headerHeight = header.offsetHeight;
  const footerHeight = footer?.offsetHeight || 18;
  let lastScrollTop = window.scrollY || document.documentElement.scrollTop;
  let ticking = false;

  const handleScroll = (): void => {
    const scrollTop = window.scrollY || document.documentElement.scrollTop;
    const windowHeight = window.innerHeight;
    const docHeight = document.documentElement.scrollHeight;
    const scrollBottom = docHeight - scrollTop - windowHeight;
    const isScrollingUp = scrollTop < lastScrollTop;
    const atTop = scrollTop <= headerHeight;
    const atBottom = scrollBottom <= footerHeight;

    if (!ticking) {
      window.requestAnimationFrame(() => {
        // === HEADER ===
        if (atTop) {
          // At the very top - in normal document flow
          header.classList.remove("floating", "visible");
        } else {
          // Scrolled past header - floating behavior
          if (!header.classList.contains("floating")) {
            header.classList.add("floating");
          }
          if (isScrollingUp) {
            header.classList.add("visible");
          } else {
            header.classList.remove("visible");
          }
        }

        // === FOOTER ===
        if (footer) {
          if (atBottom) {
            // At the very bottom - in normal document flow
            footer.classList.remove("floating", "visible");
          } else if (atTop) {
            // At the very top - show footer floating (with header visible)
            if (!footer.classList.contains("floating")) {
              footer.classList.add("floating");
            }
            footer.classList.add("visible");
          } else {
            // In the middle - floating behavior
            if (!footer.classList.contains("floating")) {
              footer.classList.add("floating");
            }
            if (isScrollingUp) {
              footer.classList.add("visible");
            } else {
              footer.classList.remove("visible");
            }
          }
        }

        lastScrollTop = scrollTop;
        ticking = false;
      });
      ticking = true;
    }
  };

  // Initial state check
  const scrollTop = window.scrollY || document.documentElement.scrollTop;
  const windowHeight = window.innerHeight;
  const docHeight = document.documentElement.scrollHeight;
  const scrollBottom = docHeight - scrollTop - windowHeight;
  const atTop = scrollTop <= headerHeight;
  const atBottom = scrollBottom <= footerHeight;

  if (footer) {
    if (atBottom) {
      footer.classList.remove("floating", "visible");
    } else if (atTop) {
      footer.classList.add("floating", "visible");
    } else {
      footer.classList.add("floating");
      footer.classList.remove("visible");
    }
  }

  window.addEventListener("scroll", handleScroll, { passive: true });

  // Return cleanup function
  return () => {
    window.removeEventListener("scroll", handleScroll);
    header.classList.remove("floating", "visible");
    footer?.classList.remove("floating", "visible");
  };
}

/**
 * Update back link based on app navigation history.
 * If there's history, use SPA navigation. Otherwise, grey out but still allow browser back.
 */
function updateBackLink(navHistory: string[], currentPath: string): void {
  const backLink = document.getElementById("back-link");
  if (!backLink) return;

  // Find previous path (not current)
  const prevPath = navHistory.length > 0 ? navHistory[navHistory.length - 1] : null;

  if (prevPath && prevPath !== currentPath) {
    // Has app history - use SPA navigation
    backLink.classList.remove("disabled");
    backLink.setAttribute("href", prevPath);
    backLink.setAttribute("data-nav", "");
    backLink.removeAttribute("onclick");
  } else {
    // No app history - grey out but use browser back as fallback
    backLink.classList.add("disabled");
    backLink.setAttribute("href", "#");
    backLink.removeAttribute("data-nav");
    backLink.setAttribute("onclick", "history.back(); return false;");
  }
}

// The SSR button cannot submit until its inline handler has a live app.
function enableReadyFileCreate(): void {
  const submit = document.querySelector<HTMLButtonElement>("#new-file-form button[type='submit']");
  if (submit && typeof window.idApp?.createFile === "function") submit.disabled = false;
}

/**
 * Initialize file filter: search input and show-auto checkbox.
 * Filters .file-item elements based on data-name and data-kind attributes.
 */
function initFileFilter(): void {
  const showAutoCheckbox = document.getElementById("show-auto") as HTMLInputElement | null;

  if (!showAutoCheckbox) return;

  const applyFilter = (): void => {
    const showAuto = showAutoCheckbox?.checked || false;
    const items = document.querySelectorAll(".file-item[data-kind]");

    items.forEach((el) => {
      const item = el as HTMLElement;
      const kind = item.getAttribute("data-kind") || "";

      // Hide auto/archive unless checkbox is checked
      if ((kind === "auto" || kind === "archive") && !showAuto) {
        item.style.display = "none";
        return;
      }

      item.style.display = "";
    });
  };

  // Guard against duplicate listeners (element persists across SPA navigation)
  if (!showAutoCheckbox.dataset.filterInit) {
    showAutoCheckbox.addEventListener("change", applyFilter);
    showAutoCheckbox.dataset.filterInit = "1";
  }

  // Apply filter immediately (auto files hidden by default)
  applyFilter();
}

// Track cleanup function for scroll handler
let scrollCleanup: (() => void) | null = null;

// Track peers auto-refresh interval
let peersRefreshInterval: ReturnType<typeof setInterval> | null = null;

// Track search debounce timer
let searchDebounceTimer: ReturnType<typeof setTimeout> | null = null;

// Navigation + partial swaps live in navigation.ts, with supersession
// (#1462): only the most recently issued request may write the DOM, push
// history, or run swap side effects. The swap callbacks are function
// declarations below, hoisted, so they can be wired in here.
const { fetchPartial, navigateTo } = createNavigation({ onPartialSwapped, onMainSwapped });

/**
 * Called after #main content is swapped. Handles re-initialization of UI components
 * including scroll behavior, navigation state, editor, filters, and auto-refresh.
 */
function onMainSwapped(): void {
  const app = (window as unknown as Record<string, IdApp>).idApp;
  if (!app) return;
  enableReadyFileCreate();

  // Refresh identity token if it's been more than 24 hours since last refresh.
  // This keeps the 30-day token alive for users who navigate via SPA (no full
  // page loads) or use datastar SSE-based navigation.
  if (needsRefresh()) {
    ensureIdentity()
      .then((identity) => {
        if (identity) {
          currentIdentity = identity;
          // Codex P2 on PR #7328: if this refresh re-registered (expired
          // token), the settings page may already have rendered the old
          // client id — refresh the displayed id to match the new identity.
          refreshSettingsClientId();
        }
      })
      .catch(() => {
        // Non-critical — token stays valid until 30-day expiry
      });
  }

  const newPath = window.location.pathname;

  // Track navigation: push previous path to history
  if (app.currentPath && app.currentPath !== newPath) {
    app.navHistory.push(app.currentPath);
    // Limit history size
    if (app.navHistory.length > 50) {
      app.navHistory.shift();
    }
  }
  app.currentPath = newPath;

  const editorContainer = document.getElementById("editor-container");
  const docId = editorContainer?.dataset.docId;

  // Clean up previous scroll handler
  if (scrollCleanup) {
    scrollCleanup();
    scrollCleanup = null;
  }

  if (docId && !app.collab) {
    app.openEditor(docId);
  } else {
    // Initialize scroll handler for main page
    scrollCleanup = initScrollShowHeader(".inline-header", ".inline-footer");
    // Update back button on main page
    updateBackLink(app.navHistory, app.currentPath);
    // Update header subtitle (show last filename if we have history)
    updateHeaderSubtitle(app.lastFilename, app.lastFilePath, app.navHistory.length > 0);
    // Re-initialize file filter after swap to file list
    initFileFilter();
    // Re-initialize bulk select checkboxes
    app.initBulkSelect();
    // Re-initialize search debounce (new DOM elements)
    initSearchDebounce();
    // Re-initialize peers auto-refresh if on peers page
    initPeersAutoRefresh();
    // Populate display name input on settings page
    initSettingsIdentity();
  }
  initHome();
}

/**
 * Called after a partial content swap (e.g. #file-list-content).
 * Re-initializes filters and other UI state for the swapped content.
 */
function onPartialSwapped(_targetSelector: string): void {
  // Re-apply show-auto filter after file-list-content swaps
  initFileFilter();
}

/**
 * Initialize search debounce for file search input and show-deleted checkbox.
 * Search triggers after 300ms of inactivity; checkbox triggers immediately.
 */
/**
 * Current file-list query params: search + show-deleted + the #4973
 * sort/origin controls. Every partial refresh (search debounce,
 * show-deleted toggle, tag WebSocket events) must carry all of them, or
 * the refresh silently drops the sort order and origin filter while the
 * controls still show them selected (Codex review, PR #5191).
 */
function currentFileListParams(): URLSearchParams {
  const searchInput = document.getElementById("file-search") as HTMLInputElement | null;
  const showDeletedCheckbox = document.getElementById("show-deleted") as HTMLInputElement | null;
  const sortSelect = document.getElementById("file-sort") as HTMLSelectElement | null;
  const originInput = document.getElementById("file-origin") as HTMLInputElement | null;
  const params = new URLSearchParams();
  if (searchInput?.value) params.set("search", searchInput.value);
  if (showDeletedCheckbox?.checked) params.set("show_deleted", "true");
  if (sortSelect?.value) params.set("sort", sortSelect.value);
  if (originInput?.value) params.set("origin", originInput.value);
  return params;
}

function initSearchDebounce(): void {
  const searchInput = document.getElementById("file-search") as HTMLInputElement | null;
  const showDeletedCheckbox = document.getElementById("show-deleted") as HTMLInputElement | null;

  if (!searchInput && !showDeletedCheckbox) return;

  const doSearch = () => {
    if (searchDebounceTimer) clearTimeout(searchDebounceTimer);
    searchDebounceTimer = setTimeout(() => {
      const qs = currentFileListParams().toString();
      const url = qs ? `/api/files?${qs}` : "/api/files";
      fetchPartial(url, "#file-list-content");
    }, 300);
  };

  if (searchInput) {
    searchInput.addEventListener("keyup", doSearch);
    searchInput.addEventListener("search", doSearch); // For clearing via X button
  }
  if (showDeletedCheckbox) {
    showDeletedCheckbox.addEventListener("change", () => {
      // Immediate on checkbox change (no debounce)
      if (searchDebounceTimer) clearTimeout(searchDebounceTimer);
      const qs = currentFileListParams().toString();
      const url = qs ? `/api/files?${qs}` : "/api/files";
      fetchPartial(url, "#file-list-content");
    });
  }
}

/**
 * Initialize peers auto-refresh via setInterval.
 * Reads interval from the data-auto-refresh attribute (in seconds).
 */
function initPeersAutoRefresh(): void {
  // Clear any existing interval
  if (peersRefreshInterval) {
    clearInterval(peersRefreshInterval);
    peersRefreshInterval = null;
  }

  const peersContent = document.querySelector("[data-auto-refresh]");
  if (!peersContent) return;

  const interval = parseInt(peersContent.getAttribute("data-auto-refresh") || "10", 10) * 1000;
  peersRefreshInterval = setInterval(() => {
    fetchPartial("/api/peers", "#peers-content");
  }, interval);
}

/**
 * Populate the display name input on the settings page (if present).
 * Reads the current name from the identity state and fills the input.
 */
/**
 * Render the settings page client id (#1792): the stable, server-issued
 * client id. It persists across in-site navigation because the identity
 * is kept in localStorage; fall back to the stored value when the
 * in-memory identity has not been populated yet. Called both when the
 * settings page initializes and when an async identity refresh completes
 * (re-registration after token expiry changes the id under a page that
 * already rendered the old one — Codex P2, PR #7328).
 */
function refreshSettingsClientId(): void {
  const clientIdEl = document.getElementById("client-id-value");
  if (clientIdEl) {
    clientIdEl.textContent = clientIdForDisplay(currentIdentity?.clientId, getStoredIdentity()?.clientId);
  }
}

function initSettingsIdentity(): void {
  refreshSettingsClientId();

  const input = document.getElementById("display-name-input") as HTMLInputElement | null;
  if (!input) return; // Not on settings page

  // Populate with current display name
  if (currentIdentity?.name) {
    input.value = currentIdentity.name;
  }

  // Show warning for long names (> 4 chars)
  const warning = document.getElementById("display-name-warning");
  function updateWarning() {
    if (warning) {
      const show = input!.value.trim().length > 8;
      warning.classList.toggle("hidden", !show);
    }
  }
  updateWarning();
  input.addEventListener("input", updateWarning);

  // Also handle Enter key to save
  input.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      const saveBtn = document.getElementById("display-name-save") as HTMLButtonElement | null;
      if (saveBtn) saveBtn.click();
    }
  });
}

/**
 * Initialize the application.
 */
async function init(): Promise<void> {
  // Expose cycleTheme globally for onclick handlers
  window.cycleTheme = cycleTheme;

  // Initialize theme system
  initTheme();

  // Offline app shell (#13918): the service worker keeps this build's
  // assets and visited pages readable with no network. Best-effort and
  // secure-context only; never blocks start-up.
  void registerShellServiceWorker(
    "serviceWorker" in navigator ? navigator.serviceWorker : undefined,
    window.isSecureContext,
  );

  // A program-only surface (#2146 phase 2) has no Explorer identity
  // or tags endpoints on its listener: registering an identity or
  // connecting the tags WebSocket there would only fail and retry
  // forever. The world presenter (world.ts) is the whole surface.
  const programSurface = document.querySelector("[data-world-program]") !== null;

  // Initialize client identity (register if needed, validate if stored)
  currentIdentity = programSurface ? null : await ensureIdentity();

  // Create app API
  const app: IdApp = {
    collab: null,
    tagsWs: null,
    tagsWsReconnectAttempts: 0,
    setTheme,
    navHistory: [],
    currentPath: window.location.pathname,
    lastFilename: null,
    lastFilePath: null,
    autoSave: null,
    _editorChangeHandler: null,

    /**
     * Connect to the tags WebSocket for live tag change notifications.
     * On tag events, refresh the file list on the home page.
     */
    connectTagsWs(): void {
      if (this.tagsWs && this.tagsWs.readyState <= WebSocket.OPEN) return;

      const wsProtocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const wsUrl = `${wsProtocol}//${window.location.host}/ws/tags`;
      console.log("[id] Tags WS connecting:", wsUrl);
      const ws = new WebSocket(wsUrl);
      this.tagsWs = ws;

      ws.onopen = () => {
        console.log("[id] Tags WS connected");
        this.tagsWsReconnectAttempts = 0;

        // Reconnection cannot replay missed broadcast events. Refresh the
        // visible views after every connection so a server close after lag
        // restores the current state rather than only resuming future events.
        const fileListContent = document.getElementById("file-list-content");
        if (fileListContent) {
          const qs = currentFileListParams().toString();
          const url = qs ? `/api/files?${qs}` : "/api/files";
          fetchPartial(url, "#file-list-content");
        }
        const editorContainer = document.getElementById("editor-container");
        if (editorContainer) {
          const filenameEncoded = editorContainer.dataset.filename;
          const filename = filenameEncoded ? decodeURIComponent(filenameEncoded) : null;
          if (filename) this.loadFileTags(filename);
        }
      };

      ws.onmessage = (event: MessageEvent) => {
        try {
          // #7983 item 2: the broadcast frame is validated at the
          // boundary before any field is read. A wrong-shape frame
          // (scalar, array, or an object without the TagEvent `type`
          // tag) is ignored — never refreshed against.
          if (typeof event.data !== "string") return;
          const data = parseTagWsEvent(JSON.parse(event.data));
          if (data === null) return;
          console.log("[id] Tag event:", data);

          // On any tag change, refresh the file list if we're on the home page
          const fileListContent = document.getElementById("file-list-content");
          if (fileListContent) {
            // Debounce: don't refresh more than once per 500ms
            const now = Date.now();
            const lastRefresh = (window as unknown as Record<string, number>).__tagRefreshTs || 0;
            if (now - lastRefresh > 500) {
              (window as unknown as Record<string, number>).__tagRefreshTs = now;
              const qs = currentFileListParams().toString();
              const url = qs ? `/api/files?${qs}` : "/api/files";
              fetchPartial(url, "#file-list-content");
            }
          }

          // On editor page, refresh tags for the current file
          const editorContainer = document.getElementById("editor-container");
          if (editorContainer && data.subject) {
            const filenameEncoded = editorContainer.dataset.filename;
            const filename = filenameEncoded ? decodeURIComponent(filenameEncoded) : null;
            if (filename && data.subject === filename) {
              console.log("[id] Tag changed for current file:", data.key, "=", data.value);
              this.loadFileTags(filename);
            }
          }
        } catch {
          // Ignore non-JSON messages
        }
      };

      ws.onclose = () => {
        this.tagsWs = null;
        const delay = Math.min(3000 * 2 ** this.tagsWsReconnectAttempts, 30000);
        const jitter = delay * 0.2 * Math.random();
        this.tagsWsReconnectAttempts++;
        console.log(
          `[id] Tags WS disconnected, reconnecting in ${Math.round((delay + jitter) / 1000)}s (attempt ${this.tagsWsReconnectAttempts})`,
        );
        setTimeout(() => this.connectTagsWs(), delay + jitter);
      };

      ws.onerror = (err) => {
        console.warn("[id] Tags WS error:", err);
        ws.close();
      };
    },

    disconnectTagsWs(): void {
      if (this.tagsWs) {
        this.tagsWs.onclose = null; // Prevent auto-reconnect
        this.tagsWs.close();
        this.tagsWs = null;
      }
    },

    /**
     * Load tags for a file from the REST API and render them in the editor tag panel.
     */
    async loadFileTags(filename: string): Promise<void> {
      try {
        const response = await fetch(`/api/tags?subject=${encodeURIComponent(filename)}`);
        if (!response.ok) {
          console.error(`[id] Failed to load file tags for ${filename}: HTTP ${response.status}`);
          this.renderEditorTagsLoadError();
          return;
        }
        const raw: unknown = await response.json();
        // API may return { tags: [...] } or a flat array. Validate the
        // shape at the fetch boundary (#7841): a wrong-shape 200 fails
        // closed into the explicit load-failure state — never a false
        // "none", never the previous file's pills left in place, never
        // a coerced "[object Object]" pill.
        const tags = parseTagsResponse(raw);
        if (tags === null) {
          console.error(`[id] Failed to load file tags for ${filename}: unexpected /api/tags response shape`);
          this.renderEditorTagsLoadError();
          return;
        }
        // Filter out system tags (created, modified, deleted, archive.*)
        const userTags = tags.filter(
          (t: { key: string }) =>
            t.key !== "created" && t.key !== "modified" && t.key !== "deleted" && !t.key.startsWith("archive."),
        );
        this.renderEditorTags(userTags);
      } catch (err) {
        console.error("[id] Failed to load file tags:", err);
        this.renderEditorTagsLoadError();
      }
    },

    /**
     * Render the explicit tag load-failure state (#7841): the panel
     * says the tags could not be loaded, replacing whatever the
     * previous file's render left behind.
     */
    renderEditorTagsLoadError(): void {
      const list = document.getElementById("editor-tag-list");
      if (!list) return;

      list.innerHTML = "";
      const error = document.createElement("span");
      error.className = "tag-load-error text-muted";
      error.textContent = "failed to load tags";
      error.style.fontSize = "9px";
      list.appendChild(error);
    },

    /**
     * Render tag pills in the editor tag panel.
     */
    renderEditorTags(tags: Array<{ key: string; value: string | null }>): void {
      const list = document.getElementById("editor-tag-list");
      if (!list) return;

      const panel = document.getElementById("editor-tag-panel");
      const filename = panel?.dataset.filename ? decodeURIComponent(panel.dataset.filename) : null;

      list.innerHTML = "";
      for (const tag of tags) {
        const pill = document.createElement("span");
        pill.className = "tag-pill-removable";
        const label = tag.value ? `${tag.key}: ${tag.value}` : tag.key;
        pill.textContent = label;

        // Add remove button
        const removeBtn = document.createElement("button");
        removeBtn.className = "tag-remove-btn";
        removeBtn.textContent = "\u00d7";
        removeBtn.title = "Remove tag";
        removeBtn.setAttribute("aria-label", `Remove tag ${label}`);
        removeBtn.onclick = (e) => {
          e.preventDefault();
          if (filename) {
            this.removeTag(filename, tag.key, tag.value);
          }
        };
        pill.appendChild(removeBtn);
        list.appendChild(pill);
      }

      if (tags.length === 0) {
        const empty = document.createElement("span");
        empty.className = "text-muted";
        empty.textContent = "none";
        empty.style.fontSize = "9px";
        list.appendChild(empty);
      }
    },

    /**
     * Add a tag from the inline inputs on the editor page.
     */
    async addTagInline(): Promise<void> {
      const keyInput = document.getElementById("tag-add-key") as HTMLInputElement | null;
      const valueInput = document.getElementById("tag-add-value") as HTMLInputElement | null;
      const panel = document.getElementById("editor-tag-panel");
      const filename = panel?.dataset.filename ? decodeURIComponent(panel.dataset.filename) : null;

      if (!keyInput || !filename) return;
      const key = keyInput.value.trim();
      if (!key) return;
      const value = valueInput?.value.trim() || null;

      try {
        const body: Record<string, string> = { subject: filename, key };
        if (value) body.value = value;

        const response = await fetch("/api/tags", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });

        if (response.ok) {
          keyInput.value = "";
          if (valueInput) valueInput.value = "";
          // Tags WS will trigger a refresh, but also reload immediately
          this.loadFileTags(filename);
        } else {
          console.error("[id] Failed to add tag:", await response.text());
        }
      } catch (err) {
        console.error("[id] Add tag error:", err);
      }
    },

    /**
     * Remove a tag via the REST API.
     */
    async removeTag(subject: string, key: string, value: string | null): Promise<void> {
      try {
        const body: Record<string, string | null> = { subject, key };
        if (value !== null) body.value = value;

        const response = await fetch("/api/tags", {
          method: "DELETE",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });

        if (response.ok) {
          // Reload tags
          this.loadFileTags(subject);
        } else {
          console.error("[id] Failed to remove tag:", await response.text());
        }
      } catch (err) {
        console.error("[id] Remove tag error:", err);
      }
    },

    /**
     * Bulk add a tag to all selected files on the home page.
     */
    async bulkAddTag(): Promise<void> {
      const keyInput = document.getElementById("bulk-tag-key") as HTMLInputElement | null;
      const valueInput = document.getElementById("bulk-tag-value") as HTMLInputElement | null;
      if (!keyInput) return;

      const key = keyInput.value.trim();
      if (!key) return;
      const value = valueInput?.value.trim() || null;

      const checkboxes = document.querySelectorAll(".file-select:checked") as NodeListOf<HTMLInputElement>;
      const subjects: string[] = [];
      checkboxes.forEach((cb) => {
        const name = cb.dataset.name;
        if (name) subjects.push(name);
      });

      if (subjects.length === 0) return;

      let successCount = 0;
      for (const subject of subjects) {
        try {
          const body: Record<string, string> = { subject, key };
          if (value) body.value = value;

          const response = await fetch("/api/tags", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(body),
          });
          if (response.ok) successCount++;
        } catch {
          // continue with others
        }
      }

      console.log(`[id] Bulk tag: added "${key}" to ${successCount}/${subjects.length} files`);
      keyInput.value = "";
      if (valueInput) valueInput.value = "";
      // Tags WS will refresh the file list
    },

    /**
     * Send each selected file to another server (#5346).
     *
     * One POST /api/files/send per selected file: the browser carries
     * only the file name and the destination node ID — this server
     * performs each transfer itself, server-to-server. A file counts
     * as sent only when the response is OK *and* carries a well-shaped
     * receipt (the server answers 200 only after the destination
     * confirmed the send); every other outcome is reported as failed
     * for that file, never as success.
     */
    async bulkSendToServer(): Promise<void> {
      const destInput = document.getElementById("bulk-send-dest") as HTMLInputElement | null;
      if (!destInput) return;

      const dest = destInput.value.trim();
      if (!dest) return;

      const checkboxes = document.querySelectorAll(".file-select:checked") as NodeListOf<HTMLInputElement>;
      const subjects: string[] = [];
      checkboxes.forEach((cb) => {
        const name = cb.dataset.name;
        if (name) subjects.push(name);
      });

      if (subjects.length === 0) return;

      let successCount = 0;
      const failures: string[] = [];
      for (const name of subjects) {
        try {
          const response = await fetch("/api/files/send", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ name, dest }),
          });
          const result: unknown = await response.json().catch(() => null);
          if (response.ok && isSendFileResponse(result)) {
            successCount++;
          } else {
            failures.push(name);
            console.error("[id] Send failed for", name, result);
          }
        } catch (err) {
          failures.push(name);
          console.error("[id] Send error for", name, err);
        }
      }

      console.log(
        `[id] Bulk send: sent ${successCount}/${subjects.length} files to ${dest}` +
          (failures.length > 0 ? `; failed: ${failures.join(", ")}` : ""),
      );
    },

    /**
     * Clear all file selection checkboxes on the home page.
     */
    bulkClearSelection(): void {
      const checkboxes = document.querySelectorAll(".file-select:checked") as NodeListOf<HTMLInputElement>;
      checkboxes.forEach((cb) => {
        cb.checked = false;
      });
      const bar = document.getElementById("bulk-action-bar");
      if (bar) bar.style.display = "none";
    },

    /**
     * Initialize bulk select checkbox listeners on file list items.
     */
    initBulkSelect(): void {
      // Use event delegation on the file list content
      const container = document.getElementById("file-list-content");
      if (!container) return;

      container.addEventListener("change", (event: Event) => {
        const target = event.target as HTMLInputElement;
        if (!target.classList.contains("file-select")) return;

        const checked = document.querySelectorAll(".file-select:checked");
        const bar = document.getElementById("bulk-action-bar");
        const countEl = document.getElementById("bulk-count");

        if (checked.length > 0) {
          if (bar) bar.style.display = "flex";
          if (countEl) countEl.textContent = `${checked.length} selected`;
        } else {
          if (bar) bar.style.display = "none";
        }
      });
    },

    async openEditor(docId: string): Promise<void> {
      // Guard against double initialization
      if (this.collab) {
        return;
      }

      const editorContainer = document.getElementById("editor-container");
      const container = document.getElementById("editor");
      if (!container || !editorContainer) {
        console.error("[id] Editor container not found");
        return;
      }

      try {
        // Get filename from data attribute (URL-encoded by server)
        const filenameEncoded = editorContainer.dataset.filename;
        const filename = filenameEncoded ? decodeURIComponent(filenameEncoded) : undefined;
        console.log("[id] Filename:", filename);

        // Track the filename and path for header subtitle
        if (filename) {
          this.lastFilename = filename;
          this.lastFilePath = this.currentPath;
          // Restore matching offline draft UI state early (#17070) so `#save-btn`
          // is explicitly enabled even before the collab WebSocket finishes init.
          void getDraftStore().then((store) => {
            if (!store) return;
            const initialSaveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;
            return restoreOfflineDraftState({
              store,
              filename,
              currentHash: editorContainer.dataset.hash,
              saveBtn: initialSaveBtn,
              editorContainer,
              onDirty: () => this.autoSave?.markDirty(),
            });
          });
        }

        // Clear container - server doc comes via WebSocket Init message
        container.innerHTML = "";

        // Connect to collab server - editor will be initialized after receiving server doc
        updateStatus("connecting");
        const wsProtocol = window.location.protocol === "https:" ? "wss:" : "ws:";
        const wsUrl = buildCollabWsUrl(wsProtocol, window.location.host, docId);
        console.log("[id] Connecting to WebSocket:", wsUrl);

        this.collab = initCollab(
          wsUrl,
          container,
          docId,
          filename,
          currentIdentity?.token ?? null,
          handleTokenRefresh,
          updateStatus,
          (editor: EditorInstance) => {
            console.log("[id] Editor initialized with server version, mode:", editor.mode);
            // Initialize scroll-show header after editor is ready
            scrollCleanup = initScrollShowHeader();
            // Update back link based on navigation history
            updateBackLink(this.navHistory, this.currentPath);
            // Enable save button (#17070: clear both property and HTML attribute)
            const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;
            if (saveBtn) {
              saveBtn.disabled = false;
              saveBtn.removeAttribute("disabled");
            }
            // Create AutoSaveManager and wire editor:change listener
            this.autoSave = new AutoSaveManager(() => this.saveFile());
            const onEditorChange = () => this.autoSave?.onContentChange();
            const editorContainer2 = document.getElementById("editor-container");
            if (editorContainer2) {
              editorContainer2.addEventListener("editor:change", onEditorChange);
            }
            // Store reference for cleanup in closeEditor
            this._editorChangeHandler = onEditorChange;
            // Load tags for the current file
            if (filename) {
              this.loadFileTags(filename);
            }
            // Sync any offline draft for this file through the store
            // layer (#14774 slice 4, #17070); conflicts stay local by design.
            if (filename) {
              void this.syncDraft(filename);
            }
          },
          (hash: string, _name: string) => {
            // NewVersion callback — update the stored hash so the next save
            // sends the correct hash for archiving, without touching the doc_id (filename)
            console.log("[id] NewVersion received: updating hash to", hash);
            const editorContainer = document.getElementById("editor-container");
            if (editorContainer) {
              editorContainer.dataset.hash = hash;
            }
            // Cancel any pending auto-save — their version is newer
            this.autoSave?.onNewVersion();
          },
        );
        console.log("[id] Collab connection initiated");
      } catch (err) {
        console.error("[id] Error initializing editor:", err);
        updateStatus("error");
      }
    },

    closeEditor(): void {
      // The image browser overlay lives on document.body and holds the
      // editor view in its closures — close it before the view is
      // destroyed or it stays stuck over the next document (#1381).
      closeImageBrowser();
      // Cancel auto-save timers and remove editor:change listener
      if (this.autoSave) {
        this.autoSave.cancel();
        this.autoSave = null;
      }
      if (this._editorChangeHandler) {
        const editorContainer = document.getElementById("editor-container");
        if (editorContainer) {
          editorContainer.removeEventListener("editor:change", this._editorChangeHandler);
        }
        this._editorChangeHandler = null;
      }
      // Clean up scroll handler
      if (scrollCleanup) {
        scrollCleanup();
        scrollCleanup = null;
      }

      if (this.collab) {
        // Disconnect first (closes WebSocket, removes event listeners)
        // This must happen before destroying the view to avoid dispatch errors
        this.collab.disconnect();
        // Then destroy the editor view
        if (this.collab.editor) {
          this.collab.editor.view.destroy();
        }
        this.collab = null;
      }
      updateStatus("disconnected");
    },

    async saveFile(): Promise<SaveResult> {
      if (!this.collab?.editor) {
        console.warn("[id] No editor to save");
        return { ok: false };
      }

      const editorContainer = document.getElementById("editor-container");
      if (!editorContainer) return { ok: false };

      const filename = resolveSaveFilename(editorContainer.dataset);
      const hash = editorContainer.dataset.hash;

      if (!filename || !hash) {
        console.error("[id] Missing filename or hash for save");
        return { ok: false };
      }

      // Get current editor state
      const state = getEditorState(this.collab.editor.view);
      const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;

      try {
        if (saveBtn) {
          saveBtn.disabled = true;
          saveBtn.textContent = "saving\u2026";
        }

        const response = await fetch("/api/save", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            doc_id: hash,
            name: filename,
            doc: state.doc,
          }),
        });

        if (response.status === 429) {
          const errorText = await response.text();
          console.warn("[id] Save rate limited:", errorText);
          // Parse "Save rate limited. Try again in Xs." → extract seconds
          const match = errorText.match(/(\d+)s/);
          const serverDelaySec = match ? Number.parseInt(match[1], 10) : 5;
          const RATE_LIMIT_BUFFER_MS = 500;
          return { ok: false, retryAfterMs: serverDelaySec * 1000 + RATE_LIMIT_BUFFER_MS };
        }

        if (!response.ok) {
          const errorText = await response.text();
          console.error("[id] Save failed:", errorText);
          // Offline drafts (#14774 slice 4): keep the edited doc in the
          // local store so a failed save no longer loses it.
          this.persistDraft(filename, hash, state.doc);
          return { ok: false };
        }

        const result: unknown = await response.json();
        if (!isSaveFileResponse(result)) {
          console.error("[id] Save failed: unexpected /api/save response shape", result);
          return { ok: false };
        }
        console.log("[id] File saved:", result);

        // Update the hash in the container (doc_id stays as filename)
        editorContainer.dataset.hash = result.hash;
        delete editorContainer.dataset.dirty;
        delete editorContainer.dataset.draftRestored;

        // The server now holds this content; any offline draft is stale.
        this.dropDraft(filename);

        return { ok: true };
      } catch (err) {
        console.error("[id] Save error:", err);
        // Network-level failure (offline): persist a local draft.
        this.persistDraft(filename, hash, state.doc);
        return { ok: false };
      } finally {
        // Always re-enable save button — fixes the disabled-forever bug (#17070)
        if (saveBtn) {
          saveBtn.disabled = false;
          saveBtn.removeAttribute("disabled");
        }
      }
    },

    /**
     * Persist an offline draft for `filename` through the store layer
     * (#14774 slice 4). Best-effort: never throws into the save flow.
     */
    persistDraft(filename: string, baseHash: string, doc: unknown): void {
      void (async () => {
        const store = await getDraftStore();
        if (!store) return;
        try {
          await store.saveDraft(filename, baseHash, doc);
        } catch (err) {
          console.warn(`[id] Could not persist offline draft for ${filename}:`, err);
        }
      })();
    },

    /** Drop the offline draft for `filename`. Best-effort, like persistDraft. */
    dropDraft(filename: string): void {
      void (async () => {
        const store = await getDraftStore();
        if (!store) return;
        try {
          await store.clearDraft(filename);
        } catch (err) {
          console.warn(`[id] Could not clear offline draft for ${filename}:`, err);
        }
      })();
    },

    /**
     * Sync a stored offline draft for `filename` through the normal
     * save path. Runs at editor open: the draft is pushed only when
     * the server version it was written against is still current —
     * otherwise it conflicts and is kept, per the design record
     * (conflicts surface in the store layer, never as silent
     * overwrites). When restored (`baseHash === currentHash`), `#save-btn`
     * is explicitly enabled and dirty state is marked (#17070) so a failed
     * background sync still lets the user save immediately.
     */
    async syncDraft(filename: string): Promise<void> {
      const store = await getDraftStore();
      if (!store) return;
      try {
        const editorContainer = document.getElementById("editor-container");
        const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;
        const { decision, draft } = await restoreOfflineDraftState({
          store,
          filename,
          currentHash: editorContainer?.dataset.hash,
          saveBtn,
          editorContainer,
          onDirty: () => this.autoSave?.markDirty(),
        });
        if (decision === "none" || draft === null) return;
        if (decision === "conflict") {
          console.warn(
            `[id] Offline draft for ${filename} conflicts with the current server version; keeping it unsynced`,
          );
          return;
        }
        // The save endpoint refuses with 429 while another save of
        // the same file is in flight (#2466), and at editor open the
        // editor's own first save races this push — the refusal is
        // transient, so retry on the server's stated delay (the same
        // contract the editor's save path follows) instead of
        // stranding the draft until the next open (#14774).
        let response = await fetch("/api/save", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ doc_id: draft.baseHash, name: filename, doc: draft.doc }),
        });
        for (let attempt = 0; response.status === 429 && attempt < 3; attempt += 1) {
          const errorText = await response.text();
          // Parse "Save rate limited. Try again in Xs." → seconds,
          // mirroring the editor save path's handling.
          const match = errorText.match(/(\d+)s/);
          const serverDelaySec = match ? Number.parseInt(match[1], 10) : 5;
          await new Promise((resolve) => setTimeout(resolve, serverDelaySec * 1000 + 500));
          response = await fetch("/api/save", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ doc_id: draft.baseHash, name: filename, doc: draft.doc }),
          });
        }
        if (!response.ok) {
          console.warn(`[id] Draft sync for ${filename} failed: HTTP ${response.status}; keeping the draft`);
          if (saveBtn) {
            saveBtn.disabled = false;
            saveBtn.removeAttribute("disabled");
          }
          return;
        }
        const result: unknown = await response.json();
        if (!isSaveFileResponse(result)) {
          console.warn(`[id] Draft sync for ${filename} failed: unexpected response shape; keeping the draft`);
          if (saveBtn) {
            saveBtn.disabled = false;
            saveBtn.removeAttribute("disabled");
          }
          return;
        }
        if (editorContainer) {
          editorContainer.dataset.hash = result.hash;
          delete editorContainer.dataset.dirty;
          delete editorContainer.dataset.draftRestored;
        }
        await store.clearDraft(filename);
        console.log(`[id] Offline draft for ${filename} synced`);
      } catch (err) {
        console.warn(`[id] Draft sync for ${filename} failed:`, err);
        const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;
        if (saveBtn) {
          saveBtn.disabled = false;
          saveBtn.removeAttribute("disabled");
        }
      }
    },

    async createFile(event: Event): Promise<void> {
      event.preventDefault();
      const input = document.getElementById("new-file-name") as HTMLInputElement | null;
      if (!input) return;
      const status = document.getElementById("new-file-status");
      const failure = "Could not create the file. Try again.";
      if (status) status.textContent = "";

      const name = input.value.trim();
      if (!name) return;

      try {
        const response = await fetch("/api/new", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ name }),
        });

        if (!response.ok) {
          const errorText = await response.text();
          console.error("[id] Create file failed:", errorText);
          if (status) {
            status.textContent =
              response.status === 409 ? "A file with that name already exists. Choose a different name." : failure;
          }
          return;
        }

        const result: unknown = await response.json();
        if (!isNewFileResponse(result)) {
          console.error("[id] Create file failed: unexpected /api/new response shape", result);
          if (status) status.textContent = failure;
          return;
        }
        console.log("[id] File created:", result);

        // Clear input
        input.value = "";

        // Navigate to the new file's editor
        const editUrl = `/edit/${encodeURIComponent(result.name)}`;
        await navigateTo(editUrl);
      } catch (err) {
        console.error("[id] Create file error:", err);
        if (status) status.textContent = failure;
      }
    },

    async downloadFile(format: string): Promise<void> {
      if (!this.collab?.editor) {
        console.warn("[id] No editor for download");
        return;
      }

      const editorContainer = document.getElementById("editor-container");
      if (!editorContainer) return;

      const filenameEncoded = editorContainer.dataset.filename;
      const filename = filenameEncoded ? decodeURIComponent(filenameEncoded) : "download";

      // Get current editor state
      const state = getEditorState(this.collab.editor.view);

      try {
        const response = await fetch("/api/download", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            doc: state.doc,
            name: filename,
            format,
          }),
        });

        if (!response.ok) {
          console.error("[id] Download failed:", await response.text());
          return;
        }

        // Get filename from Content-Disposition header or use default
        const disposition = response.headers.get("Content-Disposition");
        let dlFilename = filename;
        if (disposition) {
          const match = disposition.match(/filename="?([^"]+)"?/);
          if (match) dlFilename = decodeURIComponent(match[1]);
        }

        // Create blob and trigger download
        const blob = await response.blob();
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = dlFilename;
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        URL.revokeObjectURL(url);
      } catch (err) {
        console.error("[id] Download error:", err);
      }
    },

    async renameFile(): Promise<void> {
      // Find filename from editor page or viewer page
      const editorContainer = document.getElementById("editor-container");
      const viewerActions = document.querySelector(".viewer-actions") as HTMLElement | null;
      const filenameEncoded = editorContainer?.dataset.filename ?? viewerActions?.dataset.filename;
      const currentName = filenameEncoded ? decodeURIComponent(filenameEncoded) : null;
      if (!currentName) {
        console.error("[id] No filename for rename");
        return;
      }

      const newName = prompt(`Rename "${currentName}" to:`, currentName);
      if (!newName || newName.trim() === "" || newName.trim() === currentName) return;

      const trimmedName = newName.trim();
      const archive = confirm("Archive the original name as a backup?");

      const renameBtn = document.getElementById("rename-btn") as HTMLButtonElement | null;

      try {
        if (renameBtn) {
          renameBtn.disabled = true;
          renameBtn.textContent = "renaming...";
        }

        const response = await fetch("/api/rename", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            name: currentName,
            new_name: trimmedName,
            archive,
          }),
        });

        if (!response.ok) {
          const errorText = await response.text();
          console.error("[id] Rename failed:", errorText);
          if (renameBtn) renameBtn.textContent = "error!";
          setTimeout(() => {
            if (renameBtn) renameBtn.textContent = "rename";
          }, 2000);
          return;
        }

        const result: unknown = await response.json();
        if (!isRenameFileResponse(result)) {
          console.error("[id] Rename failed: unexpected /api/rename response shape", result);
          if (renameBtn) renameBtn.textContent = "error!";
          setTimeout(() => {
            if (renameBtn) renameBtn.textContent = "rename";
          }, 2000);
          return;
        }
        console.log("[id] File renamed:", result);

        if (renameBtn) {
          renameBtn.textContent = "renamed!";
        }

        // Navigate to the new file name
        const fileUrl = `/edit/${encodeURIComponent(result.name)}`;
        await navigateTo(fileUrl);
      } catch (err) {
        console.error("[id] Rename error:", err);
        if (renameBtn) {
          renameBtn.textContent = "error!";
          setTimeout(() => {
            if (renameBtn) renameBtn.textContent = "rename";
          }, 2000);
        }
      }
    },

    async copyFile(): Promise<void> {
      // Find filename from editor page or viewer page
      const editorContainer = document.getElementById("editor-container");
      const viewerActions = document.querySelector(".viewer-actions") as HTMLElement | null;
      const filenameEncoded = editorContainer?.dataset.filename ?? viewerActions?.dataset.filename;
      const currentName = filenameEncoded ? decodeURIComponent(filenameEncoded) : null;
      if (!currentName) {
        console.error("[id] No filename for copy");
        return;
      }

      const newName = prompt(`Copy "${currentName}" to:`, currentName);
      if (!newName || newName.trim() === "" || newName.trim() === currentName) return;

      const trimmedName = newName.trim();
      const copyBtn = document.getElementById("copy-btn") as HTMLButtonElement | null;

      try {
        if (copyBtn) {
          copyBtn.disabled = true;
          copyBtn.textContent = "copying...";
        }

        const response = await fetch("/api/copy", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            name: currentName,
            new_name: trimmedName,
          }),
        });

        if (!response.ok) {
          const errorText = await response.text();
          console.error("[id] Copy failed:", errorText);
          if (copyBtn) copyBtn.textContent = "error!";
          setTimeout(() => {
            if (copyBtn) copyBtn.textContent = "copy";
          }, 2000);
          return;
        }

        const result: unknown = await response.json();
        if (!isCopyFileResponse(result)) {
          console.error("[id] Copy failed: unexpected /api/copy response shape", result);
          if (copyBtn) copyBtn.textContent = "error!";
          setTimeout(() => {
            if (copyBtn) copyBtn.textContent = "copy";
          }, 2000);
          return;
        }
        console.log("[id] File copied:", result);

        if (copyBtn) {
          copyBtn.textContent = "copied!";
        }

        // Navigate to the copied file
        const fileUrl = `/edit/${encodeURIComponent(result.name)}`;
        await navigateTo(fileUrl);
      } catch (err) {
        console.error("[id] Copy error:", err);
        if (copyBtn) {
          copyBtn.textContent = "error!";
          setTimeout(() => {
            if (copyBtn) copyBtn.textContent = "copy";
          }, 2000);
        }
      }
    },

    triggerSave(): void {
      if (this.autoSave) {
        this.autoSave.saveNow();
      } else if (this.collab?.editor) {
        // Fallback: direct save if AutoSaveManager not yet initialized.
        // saveFile() resolves with { ok: false } for handled failures, but a
        // rejection must not go unhandled (#1494): surface it as a save error.
        this.saveFile()
          .then((result) => {
            const btn = document.getElementById("save-btn") as HTMLButtonElement | null;
            if (!btn) return;
            if (result.ok) {
              btn.textContent = "saved \u2713";
              setTimeout(() => {
                btn.textContent = "save";
              }, 2000);
            } else if (!result.retryAfterMs) {
              btn.textContent = "error!";
              setTimeout(() => {
                btn.textContent = "save";
              }, 2000);
            }
          })
          .catch((err: unknown) => {
            console.error("[id] Save error:", err);
            const btn = document.getElementById("save-btn") as HTMLButtonElement | null;
            if (!btn) return;
            btn.textContent = "error!";
            setTimeout(() => {
              btn.textContent = "save";
            }, 2000);
          });
      }
    },
  };

  window.idApp = app;
  enableReadyFileCreate();

  // Event delegation for theme buttons (handles both header and settings page buttons)
  document.body.addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    // Handle theme buttons with data-theme attribute
    const themeBtn = target.closest("[data-theme]");
    if (themeBtn?.classList.contains("theme-btn")) {
      const theme = themeBtn.getAttribute("data-theme");
      if (theme === "sneak" || theme === "arch" || theme === "mech") {
        setTheme(theme);
      }
    }

    // Handle display name save button on settings page
    if (target.id === "display-name-save" || target.closest("#display-name-save")) {
      const input = document.getElementById("display-name-input") as HTMLInputElement | null;
      const status = document.getElementById("display-name-status");
      if (input && currentIdentity?.token) {
        const newName = input.value.trim() || null;
        const btn = document.getElementById("display-name-save") as HTMLButtonElement | null;
        if (btn) btn.disabled = true;
        if (status) status.textContent = "saving...";

        updateDisplayName(currentIdentity.token, newName).then((updatedName) => {
          if (btn) btn.disabled = false;
          if (updatedName !== null || newName === null) {
            // Success: update local state
            if (currentIdentity) currentIdentity.name = updatedName;
            if (status) {
              status.textContent = "saved!";
              setTimeout(() => {
                if (status) status.textContent = "";
              }, 2000);
            }
          } else {
            if (status) {
              status.textContent = "failed";
              setTimeout(() => {
                if (status) status.textContent = "";
              }, 2000);
            }
          }
        });
      }
    }

    // Handle download format buttons
    const dlBtn = target.closest("[data-dl-format]");
    if (dlBtn) {
      const format = dlBtn.getAttribute("data-dl-format");
      if (format) {
        app.downloadFile(format);
      }
      // Choosing an action dismisses the menu; keep focus on the toggle
      // instead of letting it fall to the body with the hidden item.
      closeDownloadMenu(document, { restoreFocus: true });
    }

    // Toggle download dropdown
    if (target.closest("#download-btn")) {
      toggleDownloadMenu();
    } else if (!target.closest("#download-dropdown")) {
      // Close dropdown when clicking outside
      closeDownloadMenu();
    }
  });

  // Ctrl+S to save, Enter to submit tags
  document.addEventListener("keydown", (event: KeyboardEvent) => {
    if (isSaveShortcut(event)) {
      event.preventDefault();
      if (app.collab?.editor && app.autoSave) {
        app.autoSave.saveNow();
      }
      return;
    }

    // Escape dismisses the download menu and returns focus to its toggle.
    // A no-op when the menu is closed, so editor dialogs keep their own
    // Escape handling.
    if (event.key === "Escape") {
      closeDownloadMenu(document, { restoreFocus: true });
    }

    // Enter key on tag inputs submits the tag
    if (event.key === "Enter") {
      const target = event.target as HTMLElement;
      if (target.id === "tag-add-key" || target.id === "tag-add-value") {
        event.preventDefault();
        app.addTagInline();
      } else if (target.id === "bulk-tag-key" || target.id === "bulk-tag-value") {
        event.preventDefault();
        app.bulkAddTag();
      }
    }
  });

  // SPA navigation: click delegation for [data-nav] links
  document.addEventListener("click", (event: MouseEvent) => {
    const link = (event.target as Element)?.closest<HTMLAnchorElement>("a[data-nav]");
    if (link) {
      event.preventDefault();
      const url = link.getAttribute("href");
      if (url) {
        navigateTo(url, true);
      }
      return;
    }

    // Pagination links: [data-page-nav] buttons
    const pageBtn = (event.target as Element)?.closest<HTMLElement>("[data-page-nav]");
    if (pageBtn) {
      event.preventDefault();
      const url = pageBtn.getAttribute("data-page-nav");
      const target = pageBtn.getAttribute("data-target") || "#file-list-content";
      if (url) {
        fetchPartial(url, target);
      }
    }
  });

  // Browser back/forward navigation
  window.addEventListener("popstate", () => {
    const url = window.location.pathname + window.location.search;
    navigateTo(url, false);
  });

  console.log("[id] Web interface initialized");

  // Connect tags WebSocket for live updates (global — stays connected across pages)
  if (!programSurface) app.connectTagsWs();

  // Initialize back button on main page
  updateBackLink(app.navHistory, app.currentPath);

  // Initialize scroll-show header for main page
  const mainHeader = document.getElementById("main-header");
  if (mainHeader) {
    scrollCleanup = initScrollShowHeader(".inline-header", ".inline-footer");
  }

  // Initialize file filter on main page (if file list is present)
  initFileFilter();
  // Initialize bulk select checkboxes on main page
  app.initBulkSelect();
  // Initialize search debounce for file search input
  initSearchDebounce();
  // Initialize auto-refresh for peers page
  initPeersAutoRefresh();
  // Populate display name on settings page (if direct navigation)
  initSettingsIdentity();
  initHome();

  // Check if we're on an editor page (direct navigation)
  const editorContainer = document.getElementById("editor-container");
  const docId = editorContainer?.dataset.docId;
  if (docId) {
    console.log("[id] Found editor container, initializing for doc:", docId);
    app.openEditor(docId);
  }
}

// Initialize when DOM is ready
if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", init);
} else {
  init();
}

export { init };
