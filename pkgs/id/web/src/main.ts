/**
 * Main entry point for the id web interface.
 * Initializes SPA navigation, the ProseMirror editor, and theme switching.
 */

import "@starfederation/datastar";
import { installGraphEditor } from "./collab-graph-mount";
import { bindFileBatch } from "./file-batch";
import { bindFileRows, bindFileSearch, fileListUrl, hydratePager } from "./file-browser";
import { initHome } from "./home";
import "./world";
import { AutoSaveManager, isStaleSaveConflict, type SaveResult } from "./auto-save";
import { bindServerOpener } from "./server-opener";
import { DraftPersistenceNotice, DraftStore, restoreOfflineDraftState, showDraftQuotaNotice } from "./draft-store";
import { buildCollabWsUrl, type CollabConnection, initCollab } from "./collab";
import { type EditorInstance, getEditorState } from "./editor";
import { updateHeaderSubtitle } from "./header-subtitle";
import {
  ensureIdentity,
  getStoredIdentity,
  type IdentityState,
  isTemporaryIdentity,
  needsRefresh,
  refreshSession,
  saveIdentity,
  sessionExpiryStatus,
  updateDisplayName,
} from "./identity-session";
import {
  clientIdForDisplay,
  EDITOR_PREFERENCES_EVENT,
  loadEditorPreferences,
  saveEditorPreferences,
  type CursorPreference,
  type EditorPreferences,
} from "./settings-identity";
import { closeDownloadMenu, toggleDownloadMenu } from "./download-menu";
import { closeImageBrowser } from "./image-browser";
import { createNavigation } from "./navigation";
import { captureRenameTarget, resolveSaveFilename } from "./save-filename";
import { type FileTag, fileOrigin, parseTagsResponse, parseTagWsEvent, shortId, tagProvenance } from "./tags-response";
import { createEditorTagLoadGuard } from "./editor-tag-load";
import { isCopyFileResponse, isNewFileResponse, isRenameFileResponse, isSaveFileResponse } from "./file-op-responses";
import { isSaveShortcut } from "./save-shortcut";
import { registerShellServiceWorker } from "./sw-policy";
import { checkAssetsAfterReconnect, loadedAssetManifest, swapStylesheet } from "./asset-reload";
import { cycleTheme, getTheme, initTheme, setTheme, syncThemeButtons, type Theme } from "./theme";
import { initMarkColor, isValidMarkColor, setMarkColor, syncMarkColorButtons, syncMarkImages } from "./mark-color";
import { fetchWorldGet, fetchWorldRequest } from "./world-http";

/**
 * The offline-draft store (#16808), opened lazily on first use.
 * IndexedDB can be unavailable (private mode, blocked open); the
 * promise then resolves null and drafts degrade to no-ops — a draft
 * failure must never break editing or saving.
 */
let draftStorePromise: Promise<DraftStore | null> | null = null;
const draftPersistenceNotice = new DraftPersistenceNotice(document);

function getDraftStore(): Promise<DraftStore | null> {
  if (draftStorePromise === null) {
    draftStorePromise = DraftStore.open({
      onQuotaEviction: (names, latestSaved) => showDraftQuotaNotice(document, names.length, latestSaved),
    }).catch((err: unknown) => {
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
  renderEditorTags: (tags: FileTag[], origin?: string | null) => void;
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
  renameSaveLocked: boolean;
  persistDraft: (filename: string, baseHash: string, doc: unknown, attempt: number) => void;
  dropDraft: (filename: string, attempt: number) => void;
  syncDraft: (filename: string) => Promise<void>;
  _editorChangeHandler: (() => void) | null;
  triggerSave: () => void;
}

// =============================================================================
// Client Identity Management
// =============================================================================

/** A refreshed socket token belongs to this tab's active identity. */
function handleTokenRefresh(freshToken: string): void {
  if (!currentIdentity) return;
  currentIdentity.token = freshToken;
  const stored = getStoredIdentity();
  if (stored?.clientId === currentIdentity.clientId) {
    saveIdentity(freshToken, stored.clientId, stored.name);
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
    if (!ticking) {
      window.requestAnimationFrame(() => {
        // A checkbox selection and a scroll can both change layout in one
        // frame. Use the latest position when we paint the navigation.
        const scrollTop = window.scrollY || document.documentElement.scrollTop;
        const windowHeight = window.innerHeight;
        const docHeight = document.documentElement.scrollHeight;
        const scrollBottom = docHeight - scrollTop - windowHeight;
        const isScrollingUp = scrollTop < lastScrollTop;
        const atTop = scrollTop <= headerHeight;
        const atBottom = scrollBottom <= footerHeight;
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

// Track cleanup function for scroll handler
let scrollCleanup: (() => void) | null = null;

// Track peers auto-refresh interval
let peersRefreshInterval: ReturnType<typeof setInterval> | null = null;

// Whether the tags socket has ever connected in this page (#26248):
// every later onopen is a reconnect (or a switch to another server),
// which is when the served shell assets may have changed.
let tagsWsHasConnected = false;

let fileBatch: ReturnType<typeof bindFileBatch>;
let fileRows: ReturnType<typeof bindFileRows>;
let clearFileSearch: (() => void) | undefined;

// Navigation + partial swaps live in navigation.ts, with supersession
// (#1462): only the most recently issued request may write the DOM, push
// history, or run swap side effects. The swap callbacks are function
// declarations below, hoisted, so they can be wired in here.
const { fetchPartial, navigateTo } = createNavigation({ onPartialSwapped, onMainSwapped });

/**
 * Session-expiry warning (#26195): shown only inside the warning
 * window derived in identity-session.ts. The refresh action uses the
 * existing validation flow (a fresh token, no navigation); on success
 * the stamp moves and the banner removes itself on the re-check.
 */
function updateSessionExpiryWarning(): void {
  const status = sessionExpiryStatus();
  let banner = document.getElementById("identity-expiry-warning");
  if (!status.warningDue || status.timeToExpiryMs === null) {
    banner?.remove();
    return;
  }
  if (!banner) {
    banner = document.createElement("div");
    banner.id = "identity-expiry-warning";
    banner.setAttribute("role", "alert");
    const text = document.createElement("span");
    text.id = "identity-expiry-warning-text";
    const action = document.createElement("button");
    action.type = "button";
    action.textContent = "Refresh session";
    action.addEventListener("click", () => {
      action.disabled = true;
      void refreshSession()
        .then((identity) => {
          if (identity) currentIdentity = identity;
        })
        .catch(() => {
          // Non-critical — the banner re-check below keeps it visible.
        })
        .finally(() => {
          action.disabled = false;
          updateSessionExpiryWarning();
        });
    });
    banner.append(text, action);
    document.body.prepend(banner);
  }
  const hours = Math.max(1, Math.round(status.timeToExpiryMs / (60 * 60 * 1000)));
  const label = hours >= 48 ? `${Math.round(hours / 24)} days` : `${hours} hours`;
  const text = document.getElementById("identity-expiry-warning-text");
  if (text) text.textContent = `Your session expires in ${label}. `;
}

/**
 * Called after #main content is swapped. Handles re-initialization of UI components
 * including scroll behavior, navigation state, editor, filters, and auto-refresh.
 */
function onMainSwapped(): void {
  const app = (window as unknown as Record<string, IdApp>).idApp;
  if (!app) return;
  syncThemeButtons();
  syncMarkImages();
  syncMarkColorButtons();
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
  updateSessionExpiryWarning();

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

  // Dispose work even when navigating directly to the editor.
  fileBatch = undefined;
  fileRows?.dispose();
  fileRows = undefined;
  clearFileSearch?.();
  initPeersAutoRefresh();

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
    // Bind visibility and keyboard navigation before reading bulk selections.
    fileRows = bindFileRows();
    // Re-initialize bulk select checkboxes
    app.initBulkSelect();
    // Re-initialize search debounce (new DOM elements)
    clearFileSearch = bindFileSearch((url) => void fetchPartial(url, "#file-list-content"));
    // Populate display name input on settings page
    initSettingsIdentity();
    initShellRepl();
  }
  initHome();
}

/**
 * Called after a partial content swap (e.g. #file-list-content).
 * Re-initializes filters and other UI state for the swapped content.
 */
function onPartialSwapped(targetSelector: string): void {
  if (targetSelector !== "#file-list-content") return;
  hydratePager();
  // Re-apply show-auto before reconciling visible selections.
  fileRows?.refresh();
  fileBatch?.refresh();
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
    if (!document.hidden && peersContent.isConnected) {
      fetchPartial("/api/peers", "#peers-content", { skipIfInFlight: true });
    }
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
    if (isTemporaryIdentity()) {
      clientIdEl.append(" (temporary, browser storage unavailable)");
    }
  }
}

/**
 * Mount the shell-contract REPL panel (#26246) when the page carries a
 * #shell-repl host. The panel module and the contract document load
 * lazily so pages without the host pay nothing for them. No-op elsewhere.
 */
function initShellRepl(): void {
  const host = document.getElementById("shell-repl");
  if (!host) return;
  void (async () => {
    const [{ bindReplPanel }, { parseShellContract }, contractJson] = await Promise.all([
      import("./repl-panel"),
      import("./shell-contract"),
      import("../../contract/shell-contract.v1.json"),
    ]);
    bindReplPanel(host, parseShellContract(contractJson.default));
  })().catch((err: unknown) => {
    console.warn("[id] Shell REPL unavailable:", err);
  });
}

/**
 * Wire the settings page's Editor Preferences panel (#26267): theme,
 * word wrap and cursor controls backed by the settings-identity.ts
 * storage record. Every change persists immediately and applies live —
 * theme through setTheme, wrap/cursor through the
 * EDITOR_PREFERENCES_EVENT that open editors listen for — so nothing
 * needs a reload. No-op off the settings page.
 */
function initEditorPreferences(): void {
  const themeSelect = document.getElementById("editor-pref-theme") as HTMLSelectElement | null;
  const wrapCheckbox = document.getElementById("editor-pref-wrap") as HTMLInputElement | null;
  const cursorSelect = document.getElementById("editor-pref-cursor") as HTMLSelectElement | null;
  if (!themeSelect && !wrapCheckbox && !cursorSelect) return;

  const prefs = loadEditorPreferences();
  if (themeSelect) themeSelect.value = prefs.theme;
  if (wrapCheckbox) wrapCheckbox.checked = prefs.wrap;
  if (cursorSelect) cursorSelect.value = prefs.cursor;

  const applyChange = () => {
    const next: EditorPreferences = {
      theme: (themeSelect?.value as Theme | undefined) ?? prefs.theme,
      wrap: wrapCheckbox?.checked ?? prefs.wrap,
      cursor: (cursorSelect?.value as CursorPreference | undefined) ?? prefs.cursor,
    };
    saveEditorPreferences(next);
    if (next.theme !== getTheme()) setTheme(next.theme);
    window.dispatchEvent(new CustomEvent(EDITOR_PREFERENCES_EVENT, { detail: next }));
  };
  themeSelect?.addEventListener("change", applyChange);
  wrapCheckbox?.addEventListener("change", applyChange);
  cursorSelect?.addEventListener("change", applyChange);
}

function initSettingsIdentity(): void {
  refreshSettingsClientId();
  initEditorPreferences();

  const input = document.getElementById("display-name-input") as HTMLInputElement | null;
  if (!input) return; // Not on settings page

  document.getElementById("display-name-status")?.setAttribute("role", "status");

  // Populate with current display name
  if (currentIdentity?.name) {
    input.value = currentIdentity.name;
  }

  input.addEventListener("input", () => {
    const status = document.getElementById("display-name-status");
    if (status) status.textContent = "";
  });

  // Show warning for long names (> 8 chars)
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
  // Dedicated shell. Markup only selects an empty surface. Admission is
  // explicit and private. Skip file identity, autosave, tags and SW setup.
  const graph = document.querySelector<HTMLElement>("body > main[data-id-graph-editor]");
  if (graph) {
    initTheme();
    initMarkColor();
    installGraphEditor(graph);
    return;
  }

  // Expose cycleTheme globally for onclick handlers
  window.cycleTheme = cycleTheme;

  // Initialize theme system
  initTheme();

  // Initialize mark color (the ID mark colorway preference)
  initMarkColor();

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

  const beginEditorTagLoad = createEditorTagLoadGuard(() => document.getElementById("editor-tag-panel"));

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
    renameSaveLocked: false,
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

        // Rebuilt-server check (#26248): on reconnect, compare the
        // served asset manifest against the loaded one — swap a
        // changed stylesheet in place, reload only when the shell
        // script changed, and warn first when a draft is dirty.
        const isReconnect = tagsWsHasConnected;
        tagsWsHasConnected = true;
        if (isReconnect) {
          void checkAssetsAfterReconnect({
            fetchManifest: async () => {
              const res = await fetchWorldGet(fetch, "/assets/manifest.json", { cache: "no-store" });
              if (!res.ok) throw new Error(`manifest HTTP ${res.status}`);
              return (await res.json()) as unknown;
            },
            loaded: () => loadedAssetManifest(),
            draftDirty: () => document.getElementById("editor-container")?.dataset.dirty !== undefined,
            warn: (pending) =>
              window.confirm(
                pending === "reload-document"
                  ? "The server was updated and this page needs to reload, but you have unsaved changes. Reload now?"
                  : "The server was updated with new styles, but you have unsaved changes. Apply the new styles now?",
              ),
            swap: (href) => {
              swapStylesheet(href);
            },
            reload: () => window.location.reload(),
          });
        }

        // Reconnection cannot replay missed broadcast events. Refresh the
        // visible views after every connection so a server close after lag
        // restores the current state rather than only resuming future events.
        const fileListContent = document.getElementById("file-list-content");
        if (fileListContent) {
          fetchPartial(fileListUrl(), "#file-list-content");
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
              fetchPartial(fileListUrl(), "#file-list-content");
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
      const isCurrent = beginEditorTagLoad(filename);
      if (!isCurrent) return;
      try {
        const response = await fetchWorldGet(fetch, `/api/tags?subject=${encodeURIComponent(filename)}`);
        if (!isCurrent()) return;
        if (!response.ok) {
          console.error(`[id] Failed to load file tags for ${filename}: HTTP ${response.status}`);
          this.renderEditorTagsLoadError();
          return;
        }
        const raw: unknown = await response.json();
        if (!isCurrent()) return;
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
        // Filter out system tags (created, modified, deleted, origin,
        // archive.*); the upload origin gets its own line (#26228).
        const userTags = tags.filter(
          (t: { key: string }) =>
            t.key !== "created" &&
            t.key !== "modified" &&
            t.key !== "deleted" &&
            t.key !== "origin" &&
            !t.key.startsWith("archive."),
        );
        this.renderEditorTags(userTags, fileOrigin(tags));
      } catch (err) {
        if (!isCurrent()) return;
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
    renderEditorTags(tags: FileTag[], origin: string | null = null): void {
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
        // Provenance (#26228): who applied the tag and when, with the
        // full author id, on hover and for assistive tech.
        const provenance = tagProvenance(tag);
        if (provenance) {
          pill.title = tag.author ? `${provenance} (author ${tag.author})` : provenance;
          pill.dataset.provenance = provenance;
        }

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

      // Uploaded-file origin (#26228): the node the file came from.
      if (origin) {
        const line = document.createElement("span");
        line.className = "tag-origin text-muted";
        line.textContent = `origin: ${shortId(origin)}`;
        line.title = `Uploaded from node ${origin}`;
        line.style.fontSize = "9px";
        list.appendChild(line);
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

        const response = await fetchWorldRequest(fetch, "/api/tags", {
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

        const response = await fetchWorldRequest(fetch, "/api/tags", {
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

    async bulkAddTag(): Promise<void> {
      await fileBatch?.run("tag");
    },

    async bulkSendToServer(): Promise<void> {
      await fileBatch?.run("send");
    },

    bulkClearSelection(): void {
      fileBatch?.clear();
    },

    initBulkSelect(): void {
      fileBatch = bindFileBatch(() => void fetchPartial(fileListUrl(), "#file-list-content"));
    },

    async openEditor(docId: string): Promise<void> {
      // Guard against double initialization
      if (this.collab) {
        return;
      }

      draftPersistenceNotice.clear();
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
            // Rename captures the view to reject stale responses. Starting before
            // the first view exists would make initialization look like navigation.
            const renameBtn = document.getElementById("rename-btn") as HTMLButtonElement | null;
            if (renameBtn) renameBtn.disabled = false;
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
          (conflict) => {
            // Conflict UI (#26263): both versions stay available in the
            // frozen state; live sync resumes only after the user picks
            // a resolution. The local editor keeps every keystroke
            // while this prompt is open.
            console.error("[id] Collaboration conflict:", conflict.draftName);
            const choice = window.prompt(
              `This document changed on the server while you had unsaved edits.\n` +
                `Your copy is frozen as "${conflict.draftName}".\n` +
                `Type "mine" to keep your version, "theirs" to take the server version, ` +
                `or "manual" to keep editing your copy here and sync it as the merged result:`,
              "mine",
            );
            if (choice === "theirs") {
              this.collab?.resolveConflict("theirs");
            } else if (choice === "manual") {
              const state = this.collab?.editor ? getEditorState(this.collab.editor.view) : null;
              const doc = state?.doc as { toJSON?: () => unknown } | undefined;
              this.collab?.resolveConflict("manual", doc?.toJSON ? doc.toJSON() : state?.doc);
            } else if (choice === "mine") {
              this.collab?.resolveConflict("mine");
            }
            // Dismissing the prompt leaves the conflict frozen; the
            // user can resolve it on the next reconnect prompt.
          },
        );
        console.log("[id] Collab connection initiated");
      } catch (err) {
        console.error("[id] Error initializing editor:", err);
        updateStatus("error");
      }
    },

    closeEditor(): void {
      draftPersistenceNotice.clear();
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
      this.renameSaveLocked = false;
      updateStatus("disconnected");
    },

    async saveFile(): Promise<SaveResult> {
      if (this.renameSaveLocked) return { ok: false };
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
      const draftAttempt = draftPersistenceNotice.begin();
      const saveBtn = document.getElementById("save-btn") as HTMLButtonElement | null;

      try {
        if (saveBtn) {
          saveBtn.disabled = true;
          saveBtn.textContent = "saving\u2026";
        }

        const response = await fetchWorldRequest(fetch, "/api/save", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            doc_id: hash,
            name: filename,
            doc: state.doc,
            ...(Number.isInteger(state.version) && state.version >= 0 ? { collab_version: state.version } : {}),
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
          this.persistDraft(filename, hash, state.doc, draftAttempt);
          return isStaleSaveConflict(response.status, errorText) ? { ok: false, staleBase: true } : { ok: false };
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
        this.dropDraft(filename, draftAttempt);

        return { ok: true };
      } catch (err) {
        console.error("[id] Save error:", err);
        // Network-level failure (offline): persist a local draft.
        this.persistDraft(filename, hash, state.doc, draftAttempt);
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
    persistDraft(filename: string, baseHash: string, doc: unknown, attempt: number): void {
      void (async () => {
        const store = await getDraftStore();
        if (!store) {
          draftPersistenceNotice.settle(attempt, false);
          return;
        }
        try {
          await store.saveDraft(filename, baseHash, doc);
          draftPersistenceNotice.settle(attempt, true);
        } catch (err) {
          draftPersistenceNotice.settle(attempt, false);
          console.warn(`[id] Could not persist offline draft for ${filename}:`, err);
        }
      })();
    },

    /** Drop the offline draft for `filename`. Best-effort, like persistDraft. */
    dropDraft(filename: string, attempt: number): void {
      draftPersistenceNotice.clear(attempt);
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
        let response = await fetchWorldRequest(fetch, "/api/save", {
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
          response = await fetchWorldRequest(fetch, "/api/save", {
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
        const response = await fetchWorldRequest(fetch, "/api/new", {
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
        const response = await fetchWorldRequest(fetch, "/api/download", {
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
      const page = editorContainer ?? viewerActions;
      if (!page) return;
      const stillHere = captureRenameTarget(page, () => this.collab?.editor?.view);
      const editorView = this.collab?.editor?.view ?? null;
      let navigatingAfterRename = false;
      const showRenameError = (): void => {
        if (!renameBtn || !stillHere()) return;
        renameBtn.disabled = false;
        renameBtn.textContent = "error!";
        setTimeout(() => {
          renameBtn.textContent = "rename";
        }, 2000);
      };

      try {
        if (renameBtn) {
          renameBtn.disabled = true;
          renameBtn.textContent = "renaming...";
        }

        // Freeze edits before waiting for pending saves. The destination move
        // must not race a save that still targets the old filename.
        editorView?.setProps({ editable: () => false });
        const flushResult = this.autoSave
          ? await this.autoSave.flush()
          : editorView
            ? await this.saveFile()
            : { ok: true as const };
        // The user may have opened another document while the save drained.
        if (!stillHere()) return;
        if (!flushResult.ok) {
          console.error("[id] Rename cancelled: current edits could not be saved");
          showRenameError();
          return;
        }
        this.renameSaveLocked = Boolean(editorView);

        const response = await fetchWorldRequest(fetch, "/api/rename", {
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
          showRenameError();
          return;
        }

        const result: unknown = await response.json();
        // A completed move must never close a replacement editor.
        if (!stillHere()) return;
        if (!isRenameFileResponse(result)) {
          console.error("[id] Rename failed: unexpected /api/rename response shape", result);
          showRenameError();
          return;
        }
        console.log("[id] File renamed:", result);

        if (renameBtn) {
          renameBtn.textContent = "renamed!";
        }

        // Navigate to the new file name
        const fileUrl = `/edit/${encodeURIComponent(result.name)}`;
        navigatingAfterRename = true;
        await navigateTo(fileUrl, true, true);
      } catch (err) {
        console.error("[id] Rename error:", err);
        showRenameError();
      } finally {
        if (!navigatingAfterRename && stillHere()) this.renameSaveLocked = false;
        if (!navigatingAfterRename && editorView && stillHere()) {
          editorView.setProps({ editable: () => true });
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

        const response = await fetchWorldRequest(fetch, "/api/copy", {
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
            } else if (result.staleBase) {
              btn.textContent = "save conflict";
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

    // Handle mark color buttons on the settings page
    const markBtn = target.closest("[data-mark-color]");
    if (markBtn?.classList.contains("mark-btn")) {
      const color = markBtn.getAttribute("data-mark-color");
      if (color && isValidMarkColor(color)) {
        setMarkColor(color);
      }
    }

    // Handle display name save button on settings page
    if (target.id === "display-name-save" || target.closest("#display-name-save")) {
      const input = document.getElementById("display-name-input") as HTMLInputElement | null;
      const status = document.getElementById("display-name-status");
      if (!currentIdentity?.token) {
        if (status) status.textContent = "Identity unavailable. Reconnect and try again.";
      } else if (input) {
        const identity = currentIdentity;
        const btn = document.getElementById("display-name-save") as HTMLButtonElement | null;
        if (btn) btn.disabled = true;
        if (status) status.textContent = "Saving…";
        updateDisplayName(identity.token, input.value.trim() || null).then((result) => {
          if (btn) btn.disabled = false;
          if (result && currentIdentity?.clientId === identity.clientId) {
            currentIdentity.name = result.name;
            if (status) status.textContent = "Saved";
          } else if (status) {
            status.textContent = "Could not save. Try again.";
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
      } else if (target.id === "bulk-send-dest") {
        event.preventDefault();
        app.bulkSendToServer();
      }
    }
  });

  bindServerOpener();

  // SPA navigation: click delegation for [data-nav] links
  document.addEventListener("click", (event: MouseEvent) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      event.shiftKey
    ) {
      return;
    }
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
        fetchPartial(target === "#file-list-content" ? fileListUrl(url) : url, target);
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

  // Direct entry needs the same keyboard model as SPA navigation.
  fileRows = bindFileRows();
  // Initialize bulk select checkboxes on main page
  app.initBulkSelect();
  // Initialize search debounce for file search input
  clearFileSearch = bindFileSearch((url) => void fetchPartial(url, "#file-list-content"));
  // Initialize auto-refresh for peers page
  initPeersAutoRefresh();
  // Populate display name on settings page (if direct navigation)
  initSettingsIdentity();
  initShellRepl();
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
