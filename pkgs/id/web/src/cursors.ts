/**
 * Collaborative cursor plugin for ProseMirror.
 * Tracks and displays remote user cursors/selections.
 *
 * Features:
 * - Opacity fading based on cursor age (30s fade start, 60s minimum, 5m hidden)
 * - Strobe animation that slows as cursors age (1s→3s cycle)
 * - Strobe pauses on WebSocket disconnect
 * - Hover interactions with delayed restore
 * - Reconnect cleanup (removes stale cursors after Init)
 *
 * Note on inactive tabs: Browsers heavily throttle setInterval/setTimeout
 * in background tabs. We handle this by:
 * 1. Using a visibility change listener to refresh on tab focus
 * 2. Storing timestamps and computing opacity on-demand during render
 *
 * Architecture note: Per-view state (strobeInfos, hover timers) is stored in a
 * WeakMap keyed by EditorView to support multiple editors without interference.
 */

import { type EditorState, Plugin, PluginKey, Selection, type Transaction } from "prosemirror-state";
import { Decoration, DecorationSet, type EditorView } from "prosemirror-view";
import {
  type CursorDisplayState,
  type CursorForMerge,
  type CursorLifecycleEvent,
  type TooltipDisplay,
  type TooltipMode,
  clusterOverlappingGroups,
  DEFAULT_CURSOR_DISPLAY_STATE,
  FADE_START_MS,
  formatCursorLifecycleLog,
  getCursorDisplayState,
  getColorForClient,
  getEnlargeStage,
  getOpacityForAge,
  getStrobeDurationMs,
  groupCursorsByPosition,
  HIDE_MS,
  isLightColor,
  lifecycleEventsForAge,
  LINE_THRESHOLD_PX,
  nextTooltipMode,
  partitionCursorsByMinimized,
  type PositionGroup,
  resolveTooltipDisplay,
} from "./cursor-utils";

// Additional timing constants (not exported from utils)
const REFRESH_INTERVAL_MS = 1_000; // Refresh every 1s for smoother opacity updates
const RECONNECT_CLEANUP_DELAY_MS = 3_000; // Wait 3s after Init before cleanup (allow slow networks)
const HOVER_RESTORE_DELAY_MS = 1_000; // 1s delay before restoring after hover
const PENDING_REMOVAL_MS = 5_000; // Show fading cursor for 5s after disconnect

export interface CursorInfo {
  clientID: string | number;
  head: number;
  anchor: number;
  name?: string;
  color?: string;
  lastUpdate: number;
  /** If set, cursor is pending removal and should fade out then disappear */
  pendingRemovalAt?: number;
}

export const cursorPluginKey = new PluginKey<CursorPluginState>("cursors");

/**
 * Plugin state - serializable cursor data managed by ProseMirror transactions.
 */
interface CursorPluginState {
  cursors: Map<string | number, CursorInfo>;
  /** Fresh cursor IDs received since last Init (for reconnect cleanup) */
  freshCursorIDs: Set<string | number>;
  /** Connection state affects strobe animations */
  connectionState: "connected" | "disconnected";
}

// ============================================================================
// Per-View State Management
// ============================================================================

/**
 * Per-view instance state (not serializable, contains DOM references).
 * Stored in a WeakMap to support multiple editors without interference.
 */
interface CursorViewState {
  privateSession: boolean;
  strobeInfos: Map<string | number, StrobeInfo>;
  hoverRestoreTimers: Map<string | number, ReturnType<typeof setTimeout>>;
  reconnectCleanupTimer: ReturnType<typeof setTimeout> | null;
  view: EditorView;
  /** #1790: global tooltip visibility mode for this view. */
  tooltipMode: TooltipMode;
  /** #1790: per-cursor pin/minimize/enlarge/hover state (mutable working copy). */
  displayStates: Map<string | number, CursorDisplayState>;
  /** #1790 slice 3: age-based lifecycle events already logged per cursor. */
  lifecycleLogged: Map<string | number, Set<CursorLifecycleEvent>>;
  /** #1790: mode-toggle + minimized-restore chrome element, if mounted. */
  chromeElement: HTMLElement | null;
}

interface StrobeInfo {
  element: HTMLElement;
  baseOpacity: number;
  paused: boolean; // True when hover-paused
}

/**
 * WeakMap to store per-view state. This ensures:
 * 1. Multiple editors don't share state
 * 2. State is automatically cleaned up when view is garbage collected
 */
const viewStates = new WeakMap<EditorView, CursorViewState>();

/**
 * Get or create view state for an editor view.
 */
function getViewState(view: EditorView): CursorViewState {
  let state = viewStates.get(view);
  if (!state) {
    state = {
      privateSession: false,
      strobeInfos: new Map(),
      hoverRestoreTimers: new Map(),
      reconnectCleanupTimer: null,
      view,
      tooltipMode: "full",
      displayStates: new Map(),
      lifecycleLogged: new Map(),
      chromeElement: null,
    };
    viewStates.set(view, state);
  }
  return state;
}

/**
 * Clean up view state when editor is destroyed.
 */
function cleanupViewState(view: EditorView): void {
  const state = viewStates.get(view);
  if (state) {
    // Clear all hover timers
    state.hoverRestoreTimers.forEach((timer) => {
      clearTimeout(timer);
    });
    state.hoverRestoreTimers.clear();
    // Clear reconnect timer
    if (state.reconnectCleanupTimer) {
      clearTimeout(state.reconnectCleanupTimer);
    }
    // Clear strobe tracking
    state.strobeInfos.clear();
    // #1790: drop per-cursor UX state and the chrome element
    state.displayStates.clear();
    state.lifecycleLogged.clear();
    if (state.chromeElement) {
      state.chromeElement.remove();
      state.chromeElement = null;
    }
    viewStates.delete(view);
  }
}

// ============================================================================
// #1790 Tooltip Modes, Pin/Minimize, Enlarge, Lifecycle Logging
// ============================================================================

/** Mutable per-cursor display state, created at the resting default. */
function getDisplayStateMut(viewState: CursorViewState, clientID: string | number): CursorDisplayState {
  let ds = viewState.displayStates.get(clientID);
  if (!ds) {
    ds = { ...DEFAULT_CURSOR_DISPLAY_STATE };
    viewState.displayStates.set(clientID, ds);
  }
  return ds;
}

/** Recompute decorations and refresh the mode/minimized chrome. */
function refreshCursorUx(viewState: CursorViewState): void {
  viewState.view.dispatch(viewState.view.state.tr);
  updateCursorChrome(viewState);
}

/**
 * Render the #1790 chrome: a tooltip-mode toggle button plus one restore
 * button per minimized cursor (the minimize/restore list). Rebuilt on
 * every call; mounted once by the plugin view.
 */
function updateCursorChrome(viewState: CursorViewState): void {
  const chrome = viewState.chromeElement;
  if (!chrome) return;
  const pluginState = cursorPluginKey.getState(viewState.view.state);
  chrome.textContent = "";

  const modeButton = document.createElement("button");
  modeButton.className = "collab-cursor-mode";
  modeButton.textContent = `Cursors: ${viewState.tooltipMode}`;
  modeButton.title = "Cycle cursor tooltip mode: full -> minimal -> hidden";
  modeButton.addEventListener("click", () => {
    viewState.tooltipMode = nextTooltipMode(viewState.tooltipMode);
    refreshCursorUx(viewState);
    // updateCursorChrome rebuilds the controls; keep keyboard focus on the
    // replacement toggle instead of dropping it onto the document body.
    chrome.querySelector<HTMLButtonElement>(".collab-cursor-mode")?.focus();
  });
  chrome.appendChild(modeButton);

  if (pluginState) {
    const { minimized } = partitionCursorsByMinimized([...pluginState.cursors.values()], viewState.displayStates);
    minimized.forEach((cursor) => {
      const restore = document.createElement("button");
      restore.className = "collab-cursor-restore";
      restore.textContent = `Restore ${cursor.name ?? String(cursor.clientID)}`;
      restore.title = "Restore this minimized cursor";
      restore.addEventListener("click", () => {
        getDisplayStateMut(viewState, cursor.clientID).minimized = false;
        refreshCursorUx(viewState);
      });
      chrome.appendChild(restore);
    });
  }
}

/** Click on a cursor label: start the enlarge chain, or clear a rested one. */
function handleCursorLabelClick(clientID: string | number, viewState: CursorViewState): void {
  const ds = getDisplayStateMut(viewState, clientID);
  const stage = getEnlargeStage(ds.enlargedAt, Date.now());
  ds.enlargedAt = stage === "minimal" ? null : Date.now();
  refreshCursorUx(viewState);
}

function handleCursorPinToggle(clientID: string | number, viewState: CursorViewState): void {
  const ds = getDisplayStateMut(viewState, clientID);
  ds.pinned = !ds.pinned;
  refreshCursorUx(viewState);
}

function handleCursorMinimize(clientID: string | number, viewState: CursorViewState): void {
  const ds = getDisplayStateMut(viewState, clientID);
  ds.minimized = true;
  ds.enlargedAt = null;
  refreshCursorUx(viewState);
}

/** Set the tooltip visibility mode for a view (#1790). */
export function setCursorTooltipMode(view: EditorView, mode: TooltipMode): void {
  const viewState = getViewState(view);
  viewState.tooltipMode = mode;
  refreshCursorUx(viewState);
}

/** Current tooltip visibility mode for a view (#1790). */
export function getCursorTooltipMode(view: EditorView): TooltipMode {
  return getViewState(view).tooltipMode;
}

// ============================================================================
// Strobe and Hover State Management
// ============================================================================

/**
 * Handle mouse entering a cursor label.
 * Sets hovered state immediately (100% opacity, no strobe, bolder, elevated z-index).
 */
function handleCursorMouseEnter(clientID: string | number, viewState: CursorViewState): void {
  // #1790: record hover start (minimal mode shows the tooltip at >= 1s of
  // hover) and log the lifecycle event.
  getDisplayStateMut(viewState, clientID).hoverSince = Date.now();
  if (!viewState.privateSession) console.info(formatCursorLifecycleLog("hover", clientID));

  // Clear any pending restore timer
  const timer = viewState.hoverRestoreTimers.get(clientID);
  if (timer) {
    clearTimeout(timer);
    viewState.hoverRestoreTimers.delete(clientID);
  }

  const info = viewState.strobeInfos.get(clientID);
  if (!info) return;

  // Mark as hover-paused
  info.paused = true;

  // Add hover class (CSS handles visual changes)
  info.element.classList.add("collab-cursor-hovered");
}

/**
 * Handle mouse leaving a cursor label.
 * Starts 1s timer before restoring normal state.
 */
function handleCursorMouseLeave(
  clientID: string | number,
  viewState: CursorViewState,
  getConnectionState: () => "connected" | "disconnected",
): void {
  // Start delayed restore
  const timer = setTimeout(() => {
    viewState.hoverRestoreTimers.delete(clientID);
    restoreCursorFromHover(clientID, viewState, getConnectionState);
  }, HOVER_RESTORE_DELAY_MS);

  viewState.hoverRestoreTimers.set(clientID, timer);
}

/**
 * Restore cursor to normal state after hover.
 */
function restoreCursorFromHover(
  clientID: string | number,
  viewState: CursorViewState,
  getConnectionState: () => "connected" | "disconnected",
): void {
  // #1790: hover ended — clear the hover clock and log the lifecycle event.
  const ds = viewState.displayStates.get(clientID);
  if (ds && ds.hoverSince !== null) {
    ds.hoverSince = null;
    if (!viewState.privateSession) console.info(formatCursorLifecycleLog("unhover", clientID));
  }

  const info = viewState.strobeInfos.get(clientID);
  if (!info) return;

  // Remove hover class
  info.element.classList.remove("collab-cursor-hovered");

  // Resume strobe if connected
  info.paused = false;
  if (getConnectionState() === "connected") {
    const durationMs = getStrobeDurationMs(info.baseOpacity);
    info.element.style.setProperty("--strobe-state", durationMs > 0 ? "running" : "paused");
  }
}

/**
 * Clean up hover timer for a cursor being removed.
 */
function cleanupHoverTimer(clientID: string | number, viewState: CursorViewState): void {
  const timer = viewState.hoverRestoreTimers.get(clientID);
  if (timer) {
    clearTimeout(timer);
    viewState.hoverRestoreTimers.delete(clientID);
  }
}

/**
 * Remove cursor from strobe tracking and clean up hover state.
 */
function unregisterCursorStrobe(clientID: string | number, viewState: CursorViewState): void {
  cleanupHoverTimer(clientID, viewState);
  viewState.strobeInfos.delete(clientID);
}

/**
 * Update strobe state for all cursors when connection state changes.
 */
function updateStrobeStates(viewState: CursorViewState, connectionState: "connected" | "disconnected"): void {
  viewState.strobeInfos.forEach((info) => {
    if (connectionState === "disconnected") {
      // Pause strobing, set to base opacity
      info.element.style.setProperty("--strobe-state", "paused");
      info.element.style.opacity = String(info.baseOpacity);
    } else if (!info.paused) {
      // Resume strobing (unless hover-paused)
      const durationMs = getStrobeDurationMs(info.baseOpacity);
      info.element.style.setProperty("--strobe-state", durationMs > 0 ? "running" : "paused");
    }
  });
}

// ============================================================================
// Connection State Management
// ============================================================================

/**
 * Set the connection state for a specific editor view.
 * When disconnected, all cursor strobing is paused.
 */
export function setConnectionState(view: EditorView, state: "connected" | "disconnected"): void {
  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "setConnectionState",
    connectionState: state,
  });
  view.dispatch(tr);
}

// ============================================================================
// Reconnect Cleanup
// ============================================================================

/**
 * Mark a cursor as fresh (received update since Init).
 * Call this when receiving a cursor update from the server.
 */
export function markCursorFresh(view: EditorView, clientID: string | number): void {
  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "markFresh",
    clientID,
  });
  view.dispatch(tr);
}

/**
 * Called when Init message is received.
 * Resets fresh cursor tracking and schedules stale cursor cleanup.
 */
export function onInitReceived(view: EditorView): void {
  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "initReceived",
  });
  view.dispatch(tr);
}

/**
 * Remove cursors that weren't marked fresh after reconnect.
 */
function performReconnectCleanup(view: EditorView): void {
  const pluginState = cursorPluginKey.getState(view.state);
  if (!pluginState) return;

  const viewState = getViewState(view);
  const staleCursors: (string | number)[] = [];

  pluginState.cursors.forEach((_, clientID) => {
    if (!pluginState.freshCursorIDs.has(clientID)) {
      staleCursors.push(clientID);
    }
  });

  // Remove stale cursors
  staleCursors.forEach((clientID) => {
    if (!viewState.privateSession) console.log("[cursors] Removing stale cursor:", clientID);
    removeCursorInternal(view, clientID);
    unregisterCursorStrobe(clientID, viewState);
  });
}

// ============================================================================
// Same-Line Detection
// ============================================================================

type CoordsGetter = (pos: number) => { left: number; top: number; right: number; bottom: number } | null;

/**
 * Check if a remote cursor position is on the same rendered line as the local selection.
 * Uses EditorView.coordsAtPos() or cached CoordsGetter for accurate DOM-based line detection.
 */
function isOnSameLineAsLocal(
  remoteCursorPos: number,
  localSelectionHead: number,
  view: EditorView,
  getCoords?: CoordsGetter,
): boolean {
  try {
    const localCoords = getCoords ? getCoords(localSelectionHead) : view.coordsAtPos(localSelectionHead);
    const remoteCoords = getCoords ? getCoords(remoteCursorPos) : view.coordsAtPos(remoteCursorPos);

    if (!localCoords || !remoteCoords) return false;

    // Compare Y positions (top of the line)
    return Math.abs(localCoords.top - remoteCoords.top) < LINE_THRESHOLD_PX;
  } catch {
    // coordsAtPos can throw if position is invalid
    return false;
  }
}

// ============================================================================
// Cursor Decoration Creation
// ============================================================================

/**
 * Create a merged tooltip bar for multiple position groups that overlap
 */
function createMergedBar(
  groups: PositionGroup[],
  handleMouseEnter: (clientID: string | number) => void,
  handleMouseLeave: (clientID: string | number) => void,
  connectionState: "connected" | "disconnected",
  handleLabelClick?: (clientID: string | number) => void,
): HTMLElement {
  const bar = document.createElement("span");
  bar.className = "collab-cursor-bar";

  groups.forEach((group, groupIndex) => {
    // Add divider BETWEEN position groups (not within same position)
    if (groupIndex > 0) {
      const divider = document.createElement("span");
      divider.className = "collab-cursor-bar-divider";
      bar.appendChild(divider);
    }

    // Add all cursors in this position group (no dividers between them)
    group.cursors.forEach((cursor) => {
      const segment = document.createElement("span");
      segment.className = "collab-cursor-bar-segment";
      segment.style.backgroundColor = cursor.color;
      segment.style.color = isLightColor(cursor.color) ? "#000" : "#fff";
      // #1790: minimal display renders a name-less segment; big marks the
      // enlarged stage of the click-to-enlarge chain.
      if (cursor.tooltipDisplay === "minimal") {
        segment.classList.add("collab-cursor-bar-segment-minimal");
        segment.textContent = "";
      } else {
        segment.textContent = cursor.name;
      }
      if (cursor.tooltipDisplay === "big") {
        segment.classList.add("collab-cursor-bar-segment-big");
      }
      segment.setAttribute("data-client-id", String(cursor.clientID));
      segment.setAttribute("data-position", String(cursor.head));

      // Set up strobe animation for this segment
      const strobeDurationMs = getStrobeDurationMs(cursor.baseOpacity);
      const shouldStrobe = strobeDurationMs > 0 && connectionState === "connected";
      segment.style.setProperty("--strobe-duration", `${strobeDurationMs}ms`);
      segment.style.setProperty("--strobe-state", shouldStrobe ? "running" : "paused");
      segment.style.setProperty("--base-opacity", String(cursor.opacity));
      segment.style.opacity = String(cursor.opacity);

      // Hover handlers for individual segments
      segment.addEventListener("mouseenter", () => handleMouseEnter(cursor.clientID));
      segment.addEventListener("mouseleave", () => handleMouseLeave(cursor.clientID));
      if (handleLabelClick) {
        segment.addEventListener("click", () => handleLabelClick(cursor.clientID));
      }

      bar.appendChild(segment);
    });
  });

  return bar;
}

/**
 * Create cursor line element with strobe animation
 */
function createCursorLine(
  cursor: CursorForMerge,
  isMerged: boolean,
  connectionState: "connected" | "disconnected",
  allClientIDs?: (string | number)[],
): HTMLElement {
  const cursorLine = document.createElement("span");
  cursorLine.className = isMerged ? "collab-cursor collab-cursor-merged" : "collab-cursor";

  cursorLine.style.borderColor = cursor.color;

  if (isMerged && allClientIDs) {
    cursorLine.setAttribute("data-client-ids", allClientIDs.join(","));
  } else {
    cursorLine.setAttribute("data-client-id", String(cursor.clientID));
  }

  // Set up CSS custom properties for strobe animation
  // Remote cursor opacity is based solely on age
  const strobeDurationMs = getStrobeDurationMs(cursor.baseOpacity);
  const shouldStrobe = strobeDurationMs > 0 && connectionState === "connected";

  cursorLine.style.setProperty("--strobe-duration", `${strobeDurationMs}ms`);
  cursorLine.style.setProperty("--strobe-state", shouldStrobe ? "running" : "paused");
  cursorLine.style.setProperty("--base-opacity", String(cursor.opacity));
  cursorLine.style.opacity = String(cursor.opacity);

  return cursorLine;
}

/**
 * Create standalone cursor with attached label
 */
function createStandaloneCursor(
  cursor: CursorForMerge,
  connectionState: "connected" | "disconnected",
  viewState: CursorViewState,
  handleMouseEnter: (clientID: string | number) => void,
  handleMouseLeave: (clientID: string | number) => void,
): HTMLElement {
  const cursorWidget = createCursorLine(cursor, false, connectionState);

  // Register for strobe tracking
  viewState.strobeInfos.set(cursor.clientID, {
    element: cursorWidget,
    baseOpacity: cursor.opacity,
    paused: false,
  });

  // #1790: minimal display is the cursor line only, no label.
  if (cursor.tooltipDisplay === "minimal") {
    cursorWidget.classList.add("collab-cursor-minimal");
    // Clicking the bare cursor still starts the enlarge chain.
    cursorWidget.addEventListener("click", () => handleCursorLabelClick(cursor.clientID, viewState));
    return cursorWidget;
  }

  const label = document.createElement("span");
  label.className = "collab-cursor-label";
  label.style.backgroundColor = cursor.color;
  label.style.color = isLightColor(cursor.color) ? "#000" : "#fff";

  if (cursor.tooltipDisplay === "big") {
    // #1790: the enlarged tooltip carries the pin/unpin and minimize
    // controls; the revert chain (big -> tooltip -> minimal) is timed by
    // getEnlargeStage against displayStates.enlargedAt.
    label.classList.add("collab-cursor-label-big");
    const nameSpan = document.createElement("span");
    nameSpan.textContent = cursor.name;
    label.appendChild(nameSpan);

    const ds = getCursorDisplayState(viewState.displayStates, cursor.clientID);
    const pinButton = document.createElement("button");
    pinButton.className = "collab-cursor-action";
    pinButton.textContent = ds.pinned ? "unpin" : "pin";
    pinButton.title = ds.pinned ? "Unpin this cursor" : "Pin this cursor (exempts it from hidden mode)";
    pinButton.addEventListener("click", (event) => {
      event.stopPropagation();
      handleCursorPinToggle(cursor.clientID, viewState);
    });
    label.appendChild(pinButton);

    const minimizeButton = document.createElement("button");
    minimizeButton.className = "collab-cursor-action";
    minimizeButton.textContent = "minimize";
    minimizeButton.title = "Minimize this cursor (restore it from the cursor chrome)";
    minimizeButton.addEventListener("click", (event) => {
      event.stopPropagation();
      handleCursorMinimize(cursor.clientID, viewState);
    });
    label.appendChild(minimizeButton);
  } else {
    label.textContent = cursor.name;
  }

  // Add hover event listeners
  label.addEventListener("mouseenter", () => handleMouseEnter(cursor.clientID));
  label.addEventListener("mouseleave", () => handleMouseLeave(cursor.clientID));
  // Click-to-enlarge (#1790): starts the chain, or clears a rested one.
  label.addEventListener("click", () => handleCursorLabelClick(cursor.clientID, viewState));

  cursorWidget.appendChild(label);
  return cursorWidget;
}

/**
 * Create the cursor decoration for a remote user.
 * @param view - EditorView for same-line detection and view state access
 */
function createCursorDecorations(
  state: EditorState,
  pluginState: CursorPluginState,
  myClientID: string | number | null,
  view: EditorView | null,
): DecorationSet {
  const decorations: Decoration[] = [];
  const docSize = state.doc.content.size;
  const now = Date.now();
  const localHead = state.selection.head;

  // Normalize myClientID to number for comparison (handles string/number mismatch)
  const myClientIDNum = myClientID !== null ? Number(myClientID) : null;

  // Get view state for strobe tracking (if view available)
  const viewState = view ? getViewState(view) : null;
  const connectionState = pluginState.connectionState;

  // ⚡ Bolt optimization: Cache view.coordsAtPos calls per decoration calculation pass to avoid
  // expensive layout reflows/recomputations when multiple cursors or lines are queried.
  const coordsCache = new Map<number, { left: number; top: number; right: number; bottom: number } | null>();
  const getCachedCoords: CoordsGetter = view
    ? (pos: number) => {
        if (coordsCache.has(pos)) {
          return coordsCache.get(pos)!;
        }
        try {
          const coords = view.coordsAtPos(pos);
          coordsCache.set(pos, coords);
          return coords;
        } catch {
          coordsCache.set(pos, null);
          return null;
        }
      }
    : () => null;

  // Create hover handlers bound to this view's state
  const handleMouseEnter = viewState
    ? (clientID: string | number): void => handleCursorMouseEnter(clientID, viewState)
    : (): void => {};
  const handleMouseLeave = viewState
    ? (clientID: string | number): void => handleCursorMouseLeave(clientID, viewState, () => connectionState)
    : (): void => {};

  // First pass: collect all visible cursors with computed properties
  // Also track cursors that need to be removed after pending timeout
  const visibleCursors: CursorForMerge[] = [];
  const cursorsToRemove: (string | number)[] = [];

  pluginState.cursors.forEach((cursor, clientID) => {
    // Normalize clientID for comparison
    const clientIDNum = Number(clientID);

    // Check if this is our own cursor
    const isOwnCursor = myClientIDNum !== null && clientIDNum === myClientIDNum;

    // Check if cursor is pending removal (user disconnected)
    if (cursor.pendingRemovalAt) {
      const pendingAge = now - cursor.pendingRemovalAt;
      if (pendingAge >= PENDING_REMOVAL_MS) {
        // Time's up - mark for actual removal
        cursorsToRemove.push(clientID);
        return;
      }
      // Pending removal - show at low opacity (0.3) while fading out
      const color = cursor.color || getColorForClient(clientID);
      const name = cursor.name || `${String(clientID).slice(-4)}`;
      const head = Math.max(0, Math.min(cursor.head, docSize));
      const anchor = Math.max(0, Math.min(cursor.anchor, docSize));
      const onSameLine = view !== null && isOnSameLineAsLocal(head, localHead, view, getCachedCoords);

      visibleCursors.push({
        clientID,
        head,
        anchor,
        name,
        color,
        lastUpdate: cursor.pendingRemovalAt,
        opacity: 0.3,
        baseOpacity: 0.3,
        onSameLine,
        isOwnCursor: false,
      });
      return;
    }

    const ageMs = now - cursor.lastUpdate;

    // #1790 slice 3: log first-inactive / minimum-reached once per cursor
    // per inactive stretch (the logged set resets when the cursor is
    // active again). Age is time since the last relayed cursor frame.
    if (!isOwnCursor && viewState) {
      if (ageMs < FADE_START_MS) {
        viewState.lifecycleLogged.delete(clientID);
      } else {
        const logged = viewState.lifecycleLogged.get(clientID) ?? new Set<CursorLifecycleEvent>();
        const events = lifecycleEventsForAge(ageMs, logged);
        events.forEach((event) => {
          logged.add(event);
          if (!viewState.privateSession) console.info(formatCursorLifecycleLog(event, clientID, cursor.name));
        });
        if (events.length > 0) viewState.lifecycleLogged.set(clientID, logged);
      }
    }

    // Hide completely after HIDE_MS (but not own cursor)
    if (!isOwnCursor && ageMs >= HIDE_MS) return;

    // Get base opacity (own cursor is always full opacity)
    const baseOpacity = isOwnCursor ? 1.0 : getOpacityForAge(ageMs);

    // Skip if base opacity is 0 (hidden) - doesn't apply to own cursor
    if (baseOpacity <= 0) return;

    const color = cursor.color || getColorForClient(clientID);
    const name = cursor.name || `${String(clientID).slice(-4)}`;

    // Clamp positions to valid range
    // For own cursor, use instant local position instead of stale server data
    const head = isOwnCursor ? localHead : Math.max(0, Math.min(cursor.head, docSize));
    const anchor = isOwnCursor ? state.selection.anchor : Math.max(0, Math.min(cursor.anchor, docSize));

    // Check if this cursor is on the same line as the local cursor (for CSS styling)
    // Pass getCachedCoords to utilize the per-pass coordsCache and prevent layout thrashing
    const onSameLine = view !== null && isOnSameLineAsLocal(head, localHead, view, getCachedCoords);
    // Remote cursor opacity is based solely on age, not affected by local cursor position
    const opacity = baseOpacity;

    // #1790 slice 2: resolve the tooltip display for this cursor from the
    // view's mode plus its pin/minimize/enlarge/hover state. "hidden"
    // cursors stay tracked in plugin state but render nothing.
    let tooltipDisplay: TooltipDisplay | undefined;
    if (!isOwnCursor) {
      const ds = viewState ? getDisplayStateMut(viewState, clientID) : DEFAULT_CURSOR_DISPLAY_STATE;
      tooltipDisplay = resolveTooltipDisplay({
        mode: viewState?.tooltipMode ?? "full",
        pinned: ds.pinned,
        minimized: ds.minimized,
        enlargedAt: ds.enlargedAt,
        hoverSince: ds.hoverSince,
        now,
      });
      if (tooltipDisplay === "hidden") return;
    }

    visibleCursors.push({
      clientID,
      head,
      anchor,
      name,
      color,
      lastUpdate: cursor.lastUpdate,
      opacity,
      baseOpacity,
      onSameLine,
      isOwnCursor,
      tooltipDisplay,
    });
  });

  // Schedule removal of cursors that have finished their pending period
  // This happens outside the forEach to avoid modifying state during iteration
  if (cursorsToRemove.length > 0 && view) {
    setTimeout(() => {
      if (view.isDestroyed) return;
      const viewState = getViewState(view);
      cursorsToRemove.forEach((clientID) => {
        // A reconnect or a fresh cursor may have superseded this timer.
        const pending = cursorPluginKey.getState(view.state)?.cursors.get(clientID)?.pendingRemovalAt;
        if (!pending || Date.now() - pending < PENDING_REMOVAL_MS) return;
        removeCursorInternal(view, clientID);
        unregisterCursorStrobe(clientID, viewState);
      });
    }, 0);
  }

  // Find own cursor for special handling
  const ownCursor = visibleCursors.find((c) => c.isOwnCursor);

  // Group ALL cursors (including own) by rendered line (Y position)
  // Own cursor participates in overlap detection so bars form correctly
  const lineGroups = new Map<number, CursorForMerge[]>();

  if (view) {
    visibleCursors.forEach((cursor) => {
      const coords = getCachedCoords(cursor.head);
      if (coords) {
        // Round Y to group cursors on same visual line
        const lineY = Math.round(coords.top / LINE_THRESHOLD_PX) * LINE_THRESHOLD_PX;

        const existing = lineGroups.get(lineY) || [];
        existing.push(cursor);
        lineGroups.set(lineY, existing);
      } else {
        // If coordsAtPos fails, put in a separate group
        const existing = lineGroups.get(-1) || [];
        existing.push(cursor);
        lineGroups.set(-1, existing);
      }
    });
  } else {
    // No view available, treat each cursor individually
    visibleCursors.forEach((cursor, idx) => {
      lineGroups.set(idx, [cursor]);
    });
  }

  // Helper to get left coordinate using cached lookup.
  // #831: a failed lookup must THROW, not return a fictitious left of
  // 0 — clusterOverlappingGroups is built around the throw contract
  // (on failure it puts every group in its own cluster). Returning 0
  // merged unrelated cursor groups into one bar at the left edge.
  const getLeftCoord = view
    ? (pos: number): number => {
        const coords = getCachedCoords(pos);
        if (!coords) {
          throw new Error(`coordsAtPos failed for position ${pos}`);
        }
        return coords.left;
      }
    : null;

  // Process each line group
  lineGroups.forEach((lineCursors) => {
    // Group by position within this line
    const positionGroups = groupCursorsByPosition(lineCursors);

    // Cluster overlapping groups - only merge those that actually overlap
    const clusters = clusterOverlappingGroups(positionGroups, getLeftCoord);

    clusters.forEach((cluster) => {
      // Check if own cursor is in this cluster
      const clusterHasOwnCursor = cluster.groups.some((g) => g.cursors.some((c) => c.isOwnCursor));

      // Filter out own cursor from groups for bar creation (own cursor doesn't get tooltip)
      const groupsForBar = cluster.groups
        .map((g) => ({
          ...g,
          cursors: g.cursors.filter((c) => !c.isOwnCursor),
        }))
        .filter((g) => g.cursors.length > 0);

      // Recalculate mostRecentColor for filtered groups
      groupsForBar.forEach((g) => {
        if (g.cursors.length > 0) {
          g.mostRecentColor = g.cursors[0].color;
        }
      });

      // Create own cursor decoration if present in cluster
      if (clusterHasOwnCursor && ownCursor) {
        decorations.push(
          Decoration.widget(
            ownCursor.head,
            () => {
              const ownCursorLine = document.createElement("span");
              ownCursorLine.className = "collab-cursor collab-cursor-own";
              ownCursorLine.style.borderColor = ownCursor.color;
              ownCursorLine.setAttribute("data-client-id", String(ownCursor.clientID));
              return ownCursorLine;
            },
            {
              side: 1,
              key: `cursor-own-${ownCursor.clientID}-${ownCursor.color}`,
            },
          ),
        );
      }

      // Now handle remote cursors
      if (groupsForBar.length === 0) {
        // Only own cursor in cluster, already handled above
        return;
      }

      const needsBar = groupsForBar.length > 1 || groupsForBar[0].cursors.length > 1 || clusterHasOwnCursor;

      if (needsBar) {
        // Multiple groups overlap OR own cursor triggered bar formation
        // Create merged bar for all remote cursors
        const leftmostPos = Math.min(...groupsForBar.map((g) => g.position));

        // Create a cluster-wide key that includes ALL client IDs, positions, opacities, and connection state in the cluster
        // This ensures widgets are recreated when cluster membership, positions, or dynamic states change
        const clusterKey = groupsForBar
          .flatMap((g) =>
            g.cursors.map(
              (c) =>
                `${c.clientID}@${c.head}-${c.opacity}-${c.color}-${connectionState}-${encodeURIComponent(c.name)}-${c.tooltipDisplay ?? "tooltip"}`,
            ),
          )
          .sort()
          .join("-");

        // Create cursor lines for each position group (no attached labels)
        groupsForBar.forEach((group) => {
          decorations.push(
            Decoration.widget(
              group.position,
              () => {
                const firstCursor = group.cursors[0];
                const allClientIDs = group.cursors.map((c) => c.clientID);
                const cursorLine = createCursorLine(firstCursor, true, connectionState, allClientIDs);
                cursorLine.style.borderColor = group.mostRecentColor;

                // For merged cursor lines with bars, use full opacity on the line
                // (the bar segments handle their own individual opacities)
                if (group.position === leftmostPos) {
                  cursorLine.style.opacity = "1";
                  cursorLine.style.setProperty("--base-opacity", "1");
                  cursorLine.style.animation = "none"; // No strobe on bar container

                  // Create merged tooltip bar and attach to leftmost cursor line
                  // (appending to cursor line ensures proper positioning via position: relative)
                  const mergedBar = createMergedBar(
                    groupsForBar,
                    handleMouseEnter,
                    handleMouseLeave,
                    connectionState,
                    viewState ? (clientID) => handleCursorLabelClick(clientID, viewState) : undefined,
                  );
                  cursorLine.appendChild(mergedBar);
                }

                // Register all cursors in this group for strobe tracking
                if (viewState) {
                  group.cursors.forEach((cursor) => {
                    viewState.strobeInfos.set(cursor.clientID, {
                      element: cursorLine,
                      baseOpacity: cursor.opacity,
                      paused: false,
                    });
                  });
                }

                return cursorLine;
              },
              {
                side: 1,
                key: `cursor-cluster-${group.position}-${clusterKey}`,
              },
            ),
          );
        });
      } else {
        // Single remote cursor, no overlap - simple standalone cursor
        const group = groupsForBar[0];
        const cursor = group.cursors[0];

        decorations.push(
          Decoration.widget(
            cursor.head,
            () =>
              viewState
                ? createStandaloneCursor(cursor, connectionState, viewState, handleMouseEnter, handleMouseLeave)
                : createCursorLine(cursor, false, connectionState),
            {
              side: 1,
              key: `cursor-${cursor.clientID}-${cursor.opacity}-${cursor.color}-${connectionState}-${encodeURIComponent(cursor.name)}-${cursor.tooltipDisplay ?? "tooltip"}`,
            },
          ),
        );
      }
    });

    // Add selection decorations for all cursors on this line
    lineCursors.forEach((cursor) => {
      if (cursor.head !== cursor.anchor) {
        const from = Math.min(cursor.head, cursor.anchor);
        const to = Math.max(cursor.head, cursor.anchor);
        const selectionOpacity = Math.round(0x80 * cursor.opacity)
          .toString(16)
          .padStart(2, "0");
        decorations.push(
          Decoration.inline(
            from,
            to,
            {
              class: "collab-selection",
              style: `background-color: ${cursor.color}${selectionOpacity};`,
            },
            {
              key: `selection-${cursor.clientID}-${cursor.opacity}-${cursor.color}`,
            },
          ),
        );
      }
    });
  });

  return DecorationSet.create(state.doc, decorations);
}

// A cursor may arrive ahead of its signed edit. A position at doc.content.size
// would put an uneditable widget *after* the final paragraph. Keep the widget
// in an actual inline parent, even after remapping through a remote edit.
function inlineCursor(doc: EditorState["doc"], pos: number): number | undefined {
  const at = doc.resolve(Math.min(doc.content.size, Math.max(0, pos)));
  if (at.parent.inlineContent) return at.pos;
  const selection = Selection.findFrom(at, -1, true) ?? Selection.findFrom(at, 1, true);
  return selection?.head;
}

export type SendCursorFn = (head: number, anchor: number) => void;

/**
 * Create a ProseMirror plugin for collaborative cursors.
 *
 * @param myClientID - This client's ID (to filter out own cursor)
 * @param sendCursor - Callback to send cursor updates to server
 */
export function createCursorPlugin(
  myClientID: string | number | null,
  sendCursor: SendCursorFn,
  privateSession = false,
): Plugin {
  let lastSentSelection = { head: -1, anchor: -1 };
  let sendTimeout: ReturnType<typeof setTimeout> | null = null;
  let refreshInterval: ReturnType<typeof setInterval> | null = null;
  let currentView: EditorView | null = null;

  return new Plugin<CursorPluginState>({
    key: cursorPluginKey,

    state: {
      init(): CursorPluginState {
        return {
          cursors: new Map(),
          freshCursorIDs: new Set(),
          connectionState: "disconnected",
        };
      },

      apply(tr: Transaction, pluginState: CursorPluginState): CursorPluginState {
        // Check for cursor update meta
        const cursorUpdate = tr.getMeta(cursorPluginKey);
        if (cursorUpdate) {
          switch (cursorUpdate.type) {
            case "update": {
              const newCursors = new Map(pluginState.cursors);
              // If idleSecs is provided (initial load), backdate lastUpdate
              const lastUpdate = cursorUpdate.idleSecs ? Date.now() - cursorUpdate.idleSecs * 1000 : Date.now();
              // Preserve cached name if the incoming message doesn't provide one
              const existing = pluginState.cursors.get(cursorUpdate.clientID);
              const name = cursorUpdate.name ?? existing?.name;
              const head = privateSession ? inlineCursor(tr.doc, cursorUpdate.head) : cursorUpdate.head;
              const anchor = privateSession ? inlineCursor(tr.doc, cursorUpdate.anchor) : cursorUpdate.anchor;
              if (head === undefined || anchor === undefined) return pluginState;
              newCursors.set(cursorUpdate.clientID, {
                clientID: cursorUpdate.clientID,
                head,
                anchor,
                name,
                color: cursorUpdate.color,
                lastUpdate,
              });
              return { ...pluginState, cursors: newCursors };
            }

            case "remove": {
              const newCursors = new Map(pluginState.cursors);
              newCursors.delete(cursorUpdate.clientID);
              // Note: strobe cleanup is handled by the caller
              return { ...pluginState, cursors: newCursors };
            }

            case "markPendingRemoval": {
              // Mark cursor as pending removal - it will fade out over 3 seconds
              const existing = pluginState.cursors.get(cursorUpdate.clientID);
              if (!existing) return pluginState;

              const newCursors = new Map(pluginState.cursors);
              newCursors.set(cursorUpdate.clientID, {
                ...existing,
                pendingRemovalAt: Date.now(),
              });
              return { ...pluginState, cursors: newCursors };
            }

            case "setConnectionState": {
              const newState = cursorUpdate.connectionState as "connected" | "disconnected";
              // Update strobe states for all cursors
              if (currentView) {
                const viewState = getViewState(currentView);
                updateStrobeStates(viewState, newState);

                // Cancel reconnect cleanup timer on disconnect
                if (newState === "disconnected" && viewState.reconnectCleanupTimer) {
                  clearTimeout(viewState.reconnectCleanupTimer);
                  viewState.reconnectCleanupTimer = null;
                }
              }
              if (privateSession && newState === "disconnected") {
                if (sendTimeout) clearTimeout(sendTimeout);
                lastSentSelection = { head: -1, anchor: -1 };
                if (currentView) {
                  const state = getViewState(currentView);
                  state.hoverRestoreTimers.forEach((timer) => {
                    clearTimeout(timer);
                  });
                  state.hoverRestoreTimers.clear();
                  state.displayStates.clear();
                  state.lifecycleLogged.clear();
                  state.strobeInfos.clear();
                  updateCursorChrome(state);
                }
                return { cursors: new Map(), freshCursorIDs: new Set(), connectionState: newState };
              }
              return { ...pluginState, connectionState: newState };
            }

            case "markFresh": {
              const newFreshIDs = new Set(pluginState.freshCursorIDs);
              newFreshIDs.add(cursorUpdate.clientID);
              return { ...pluginState, freshCursorIDs: newFreshIDs };
            }

            case "initReceived": {
              // Reset fresh cursor tracking and schedule cleanup
              if (currentView) {
                const viewState = getViewState(currentView);
                const view = currentView;

                // Cancel any existing cleanup timer
                if (viewState.reconnectCleanupTimer) {
                  clearTimeout(viewState.reconnectCleanupTimer);
                }

                // Start cleanup timer
                viewState.reconnectCleanupTimer = setTimeout(() => {
                  const currentPluginState = cursorPluginKey.getState(view.state);
                  if (currentPluginState && currentPluginState.connectionState === "connected") {
                    performReconnectCleanup(view);
                  }
                  viewState.reconnectCleanupTimer = null;
                }, RECONNECT_CLEANUP_DELAY_MS);
              }
              return { ...pluginState, freshCursorIDs: new Set() };
            }

            default:
              return pluginState;
          }
        }

        // If document changed, we need to map cursor positions
        if (tr.docChanged) {
          const newCursors = new Map<string | number, CursorInfo>();
          pluginState.cursors.forEach((cursor, clientID) => {
            const mappedHead = tr.mapping.map(cursor.head);
            const mappedAnchor = tr.mapping.map(cursor.anchor);
            const newHead = privateSession ? inlineCursor(tr.doc, mappedHead) : mappedHead;
            const newAnchor = privateSession ? inlineCursor(tr.doc, mappedAnchor) : mappedAnchor;
            if (newHead === undefined || newAnchor === undefined) return;
            newCursors.set(clientID, {
              ...cursor,
              head: newHead,
              anchor: newAnchor,
            });
          });
          return { ...pluginState, cursors: newCursors };
        }

        return pluginState;
      },
    },

    props: {
      decorations(state: EditorState): DecorationSet {
        const pluginState = cursorPluginKey.getState(state);
        if (!pluginState) return DecorationSet.empty;

        return createCursorDecorations(state, pluginState, myClientID, currentView);
      },
    },

    view(editorView: EditorView) {
      // Store view reference for use in decorations and state transitions
      currentView = editorView;
      const _viewState = getViewState(editorView);
      _viewState.privateSession = privateSession;

      // #1790: mount the cursor chrome (tooltip-mode toggle + minimized
      // restore list) next to the editor.
      const chrome = document.createElement("div");
      chrome.className = "collab-cursor-chrome";
      _viewState.chromeElement = chrome;
      editorView.dom.parentElement?.appendChild(chrome);
      updateCursorChrome(_viewState);

      // Send cursor position on selection change
      const sendSelectionUpdate = (): void => {
        if (privateSession && cursorPluginKey.getState(editorView.state)?.connectionState !== "connected") return;
        const { head, anchor } = editorView.state.selection;

        // Only send if changed
        if (head === lastSentSelection.head && anchor === lastSentSelection.anchor) {
          return;
        }

        lastSentSelection = { head, anchor };

        // Debounce sends to avoid flooding
        if (sendTimeout) clearTimeout(sendTimeout);
        sendTimeout = setTimeout(() => {
          sendCursor(head, anchor);
        }, 50);
      };

      // Refresh decorations to update cursor opacity based on age
      const refreshCursorDecorations = (): void => {
        const pluginState = cursorPluginKey.getState(editorView.state);
        if (pluginState && pluginState.cursors.size > 0) {
          // Check if any cursors need opacity updates
          const now = Date.now();
          let needsRefresh = false;
          pluginState.cursors.forEach((cursor, clientID) => {
            if (clientID !== myClientID) {
              // Refresh if cursor is pending removal (fading out before disappearing)
              if (cursor.pendingRemovalAt) {
                needsRefresh = true;
              } else {
                const age = now - cursor.lastUpdate;
                // Refresh if in the fading range or just past hide threshold
                if (age >= FADE_START_MS && age < HIDE_MS + 1000) {
                  needsRefresh = true;
                }
              }
            }
          });
          // #1790: the enlarge revert chain and the minimal-mode hover
          // tooltip are time-based even for fresh cursors, and the chrome
          // (minimized list) must stay in sync.
          const tickViewState = getViewState(editorView);
          tickViewState.displayStates.forEach((ds) => {
            if (ds.enlargedAt !== null) needsRefresh = true;
            if (tickViewState.tooltipMode === "minimal" && ds.hoverSince !== null) needsRefresh = true;
          });
          updateCursorChrome(tickViewState);

          if (needsRefresh) {
            // Dispatch empty transaction to trigger decoration refresh
            editorView.dispatch(editorView.state.tr);
          }
        }
      };

      // Periodically refresh decorations to update fading cursors
      // Note: This interval may be throttled in inactive tabs, which is fine -
      // we'll catch up when the tab becomes visible again
      refreshInterval = setInterval(refreshCursorDecorations, REFRESH_INTERVAL_MS);

      // Handle visibility changes to refresh cursors when tab becomes active
      // This is crucial because setInterval is heavily throttled in background tabs
      const handleVisibilityChange = (): void => {
        if (document.visibilityState === "visible") {
          // Tab became visible - immediately refresh cursor decorations
          // This catches up on any fading that should have happened while tab was inactive
          refreshCursorDecorations();

          // Also re-send our cursor position to trigger a sync with other clients
          // This helps ensure our cursor is visible to others after being inactive
          // Reset lastSentSelection to force re-send
          lastSentSelection = { head: -1, anchor: -1 };
          sendSelectionUpdate();
        }
      };
      document.addEventListener("visibilitychange", handleVisibilityChange);

      return {
        update(view: EditorView, prevState: EditorState): void {
          if (!view.state.selection.eq(prevState.selection)) {
            sendSelectionUpdate();
          }
        },
        destroy(): void {
          if (sendTimeout) clearTimeout(sendTimeout);
          if (refreshInterval) clearInterval(refreshInterval);
          document.removeEventListener("visibilitychange", handleVisibilityChange);
          cleanupViewState(editorView);
          currentView = null;
        },
      };
    },
  });
}

/**
 * Update a remote cursor in the editor.
 * @param idleSecs - If provided, backdate lastUpdate by this many seconds (for initial load)
 */
export function updateCursor(
  view: EditorView,
  clientID: string | number,
  head: number,
  anchor: number,
  name?: string,
  idleSecs?: number,
): void {
  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "update",
    clientID,
    head,
    anchor,
    name,
    idleSecs,
  });
  view.dispatch(tr);
}

/**
 * Remove a remote cursor from the editor (internal use - immediate removal).
 */
function removeCursorInternal(view: EditorView, clientID: string | number): void {
  // #1790 slice 3: removal is a lifecycle event; drop the UX state with it.
  const viewState = getViewState(view);
  if (!viewState.privateSession) console.info(formatCursorLifecycleLog("removed", clientID));
  viewState.displayStates.delete(clientID);
  viewState.lifecycleLogged.delete(clientID);

  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "remove",
    clientID,
  });
  view.dispatch(tr);
}

/**
 * Mark a cursor as pending removal - it will fade out then be removed.
 */
function markCursorPendingRemoval(view: EditorView, clientID: string | number): void {
  const tr = view.state.tr.setMeta(cursorPluginKey, {
    type: "markPendingRemoval",
    clientID,
  });
  view.dispatch(tr);
}

/**
 * Remove a remote cursor from the editor.
 * The cursor will fade out over 3 seconds before being fully removed.
 */
export function removeCursor(view: EditorView, clientID: string | number): void {
  // Mark as pending removal instead of immediately removing
  // The cursor will be fully removed after PENDING_REMOVAL_MS
  markCursorPendingRemoval(view, clientID);

  // Note: strobe cleanup happens when cursor is actually removed (after fade)
}
