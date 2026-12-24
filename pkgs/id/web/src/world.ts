/** Browser presentation for the server-authoritative world session. */

import { createFormPresenter, type FormPresenter, type FormSurface } from "./world-form";
import { renderCapabilityGrants } from "./capability-grants";
import { renderBrowserTicketJoinDisclosure } from "./world-ticket-preflight";
import {
  advanceHostViewCursor,
  fetchWorldGet,
  fetchWorldRequest,
  parseGrantPageResponse,
  parseWorldHostViewPage,
  parseWorldInviteResponse,
  resolveCurrentWorldRelease,
  WorldRequestTimeoutError,
  type VerifiedWorldRelease,
} from "./world-http";
import { richTerminalBytesForKey, terminalBytesForKey } from "./world-keyboard";
import { renderWorldDocuments } from "./world-documents-list";
import { decodeViewPatchAsync } from "./screen-codec";
import { parseWorldSeed } from "./world-seed";
import {
  documentFrame,
  documentsFrame,
  documentsRefusal,
  nextDocumentsCursor,
  parseDocumentRead,
  parseDocumentsPage,
} from "./documents";
import { loadWorldSnapshot, saveWorldSnapshot, type StoredWorldSnapshot } from "./world-snapshot-store";
import {
  documentOfflineReadiness,
  forgetOfflineWorkingSet,
  loadOfflineWorkingSet,
  offlineReadinessLabel,
  planOfflineWorkingSet,
  observationsFromSelectedResponse,
  saveOfflineWorkingSet,
  type OfflineWorkingSetPlan,
  type OfflineWorkingSetRequest,
} from "./offline-working-set";
import { applyScreenPatchAndRender, renderWorldSurface, type ScreenPatch, type ScreenSurface } from "./world-surface";
import {
  GraphZoomModel,
  MAX_GRAPH_SCALE,
  MIN_GRAPH_SCALE,
  viewportCellsForPane,
  type ZoomSnapshot,
} from "./world-viewport";

/* ------------------------------------------------------------------ */
/* Reconnect backoff + telemetry (#26266).                             */
/*                                                                     */
/* Keepalive: this client sends no application-level keepalive — the   */
/* browser WebSocket API exposes no ping frame, and no empty-string    */
/* keepalive is sent on this socket. Liveness is the socket's close    */
/* event; recovery is the reconnect below.                             */
/*                                                                     */
/* Backoff: the nominal delay for attempt n is                         */
/* min(BASE * 2^n, MAX) — the schedule this client has always used —   */
/* jittered into [nominal / 2, nominal] so a fleet of clients dropped  */
/* by the same server restart does not retry in lockstep. Delays are   */
/* therefore always inside those documented bounds.                    */
/* ------------------------------------------------------------------ */

export const WORLD_RECONNECT_BASE_MS = 500;
export const WORLD_RECONNECT_MAX_MS = 10_000;

export interface WorldReconnectTelemetry {
  /** Reconnect attempts since the last successful open. */
  attempts: number;
  /** Delay scheduled for the most recent attempt, or null before any. */
  lastDelayMs: number | null;
  /** Close code of the most recent disconnect, or null before any. */
  lastCloseCode: number | null;
  /** Close reason of the most recent disconnect ("" when none given). */
  lastCloseReason: string;
  /** Total reconnect attempts over this page's lifetime. */
  totalAttempts: number;
}

export function createWorldReconnectTelemetry(): WorldReconnectTelemetry {
  return { attempts: 0, lastDelayMs: null, lastCloseCode: null, lastCloseReason: "", totalAttempts: 0 };
}

/** Nominal (unjittered) backoff for a 0-based attempt, capped. */
export function worldReconnectNominalDelayMs(attempt: number): number {
  const n = Number.isFinite(attempt) && attempt > 0 ? Math.floor(attempt) : 0;
  return Math.min(WORLD_RECONNECT_BASE_MS * 2 ** n, WORLD_RECONNECT_MAX_MS);
}

/**
 * Jittered delay for a 0-based attempt, always within
 * [nominal / 2, nominal]. `random` is injectable for tests.
 */
export function worldReconnectDelayMs(attempt: number, random: () => number = Math.random): number {
  const nominal = worldReconnectNominalDelayMs(attempt);
  const fraction = Math.min(1, Math.max(0, random()));
  return Math.round(nominal / 2 + fraction * (nominal / 2));
}

/**
 * Record one disconnect: bumps the attempt counters, stores the close
 * code/reason and the delay about to be scheduled, and returns that
 * delay. The attempt index used for backoff is the count of attempts
 * already made since the last open, so the first disconnect waits on
 * the attempt-0 bounds, exactly as the pre-telemetry code did.
 */
export function recordWorldReconnect(
  telemetry: WorldReconnectTelemetry,
  close: { code: number | null; reason: string },
  random: () => number = Math.random,
): number {
  const delay = worldReconnectDelayMs(telemetry.attempts, random);
  telemetry.attempts += 1;
  telemetry.totalAttempts += 1;
  telemetry.lastDelayMs = delay;
  telemetry.lastCloseCode = close.code;
  telemetry.lastCloseReason = close.reason;
  return delay;
}

/** A successful open ends the outage: the backoff attempt count resets. */
export function noteWorldReconnectOpen(telemetry: WorldReconnectTelemetry): void {
  telemetry.attempts = 0;
}

type WorldFrame = {
  type:
    | "snapshot"
    | "event"
    | "view"
    | "records"
    | "selected_records"
    | "documents"
    | "document"
    | "invite"
    | "upload_ready"
    | "module_installed"
    | "compiled"
    | "form_result_status"
    | "gap_reset"
    | "error";
  after?: number;
  oldest_retained?: number;
  snapshot?: {
    world_id: string;
    current_sequence: number;
    active_module_hash?: string | null;
    participants: Array<{ id: number; display_name: string }>;
  };
  event?: {
    sequence: number;
    participant_id: number;
    kind: { kind: "chat" | "input"; data: string | number[] };
  };
  sequence?: number;
  data?: string;
  surface?: ScreenSurface | FormSurface;
  form_id?: string;
  ok?: boolean;
  presentation_token?: string | null;
  error?: string;
  reason?: string;
  view_revision?: number;
  base_view_revision?: number;
  patch?: ScreenPatch;
  resume_token?: string | null;
  invite?: { capability?: string; participant_id?: number; display_name?: string };
  capability?: string;
  records?: Record<string, unknown>;
  requestId?: number;
  selection?: unknown;
  names?: string[];
  size?: number;
  text?: string;
  next_after?: string | null;
  chunk_bytes?: number;
  module_hash?: string;
  diagnostics?: string;
  participant_id?: number;
  display_name?: string;
  message?: string;
  code?: string;
};

function element<T extends HTMLElement>(root: HTMLElement, selector: string): T | null {
  return root.querySelector<T>(selector);
}

function appendLine(log: HTMLOListElement, text: string): void {
  const row = document.createElement("li");
  row.textContent = text;
  log.append(row);
  while (log.childElementCount > 200) log.firstElementChild?.remove();
  log.scrollTop = log.scrollHeight;
}

function initWorld(): void {
  const root = document.querySelector<HTMLElement>("[data-world-app]");
  if (!root || root.dataset.initialized === "true") return;
  root.dataset.initialized = "true";

  const name = element<HTMLInputElement>(root, "[data-world-name]");
  const admin = element<HTMLInputElement>(root, "[data-world-admin]");
  const capability = element<HTMLInputElement>(root, "[data-world-capability]");
  const inviteButton = element<HTMLButtonElement>(root, "[data-world-invite]");
  const moduleInput = element<HTMLInputElement>(root, "[data-world-module]");
  const sourceInput = element<HTMLInputElement>(root, "[data-world-source]");
  const moduleSeed = element<HTMLInputElement>(root, "[data-world-seed]");
  const installButton = element<HTMLButtonElement>(root, "[data-world-install]");
  const compileButton = element<HTMLButtonElement>(root, "[data-world-compile]");
  const joinButton = element<HTMLButtonElement>(root, "[data-world-join]");
  const hostViewButton = element<HTMLButtonElement>(root, "[data-world-host-view]");
  const chatForm = element<HTMLFormElement>(root, "[data-world-chat-form]");
  const chatInput = element<HTMLInputElement>(root, "[data-world-chat]");
  const inputForm = element<HTMLFormElement>(root, "[data-world-input-form]");
  const gameInput = element<HTMLInputElement>(root, "[data-world-input]");
  const log = element<HTMLOListElement>(root, "[data-world-log]");
  const view = element<HTMLElement>(root, "[data-world-view]");
  const participants = element<HTMLElement>(root, "[data-world-participants]");
  const status = element<HTMLElement>(root, "[data-world-status]");
  const worldInput = element<HTMLInputElement>(root, "[data-world-world]");
  const recordsView = element<HTMLElement>(root, "[data-world-records]");
  const recordsRefresh = element<HTMLButtonElement>(root, "[data-world-records-refresh]");
  const workingSetIds = element<HTMLInputElement>(root, "[data-world-working-set-ids]");
  const workingSetMaxObjects = element<HTMLInputElement>(root, "[data-world-working-set-max-objects]");
  const workingSetMaxBytes = element<HTMLInputElement>(root, "[data-world-working-set-max-bytes]");
  const workingSetPlanButton = element<HTMLButtonElement>(root, "[data-world-working-set-plan]");
  const workingSetForgetButton = element<HTMLButtonElement>(root, "[data-world-working-set-forget]");
  const workingSetStatus = element<HTMLOutputElement>(root, "[data-world-working-set-status]");
  const workingSetResults = element<HTMLOListElement>(root, "[data-world-working-set-results]");
  const documentsList = element<HTMLElement>(root, "[data-world-documents]");
  const documentsView = element<HTMLElement>(root, "[data-world-document]");
  const documentsRefresh = element<HTMLButtonElement>(root, "[data-world-documents-refresh]");
  const documentsPrefix = element<HTMLInputElement>(root, "[data-world-documents-prefix]");
  const copyButton = element<HTMLButtonElement>(root, "[data-world-copy]");
  const inviteOutput = element<HTMLElement>(root, "[data-world-invite-output]");
  const grantPage = element<HTMLDetailsElement>(root, "[data-world-grant-page]");
  const grantPageRefresh = element<HTMLButtonElement>(root, "[data-world-grant-page-refresh]");
  const grantPageStatus = element<HTMLElement>(root, "[data-world-grant-page-status]");
  const grantPageList = element<HTMLElement>(root, "[data-world-grant-page-list]");
  // The notice is only actionable after the signed release and exact module
  // bytes have verified. Unknown, legacy and unsupported releases leave the
  // action disabled, so the notice cannot become a connect bypass.
  const connectNotice = document.createElement("section");
  connectNotice.hidden = true;
  connectNotice.dataset.worldConnectNotice = "unknown";
  connectNotice.setAttribute("role", "alertdialog");
  connectNotice.setAttribute("aria-labelledby", "world-connect-notice-title");
  connectNotice.className = "card border border-warning bg-base-100 p-4 space-y-3";
  connectNotice.innerHTML = `
    <h2 id="world-connect-notice-title" tabindex="-1" class="font-bold">Review this verified release</h2>
    <p data-world-release-summary></p>
    <p>Accept the publisher key and message set in this tab before connecting.</p>
    <div class="flex gap-2">
      <button type="button" data-world-connect-once class="btn btn-primary" disabled>Accept publisher and connect once</button>
      <button type="button" data-world-connect-decline class="btn btn-ghost">Don't connect</button>
    </div>`;
  root.prepend(connectNotice);
  const connectOnceButton = element<HTMLButtonElement>(connectNotice, "[data-world-connect-once]");
  const declineConnectButton = element<HTMLButtonElement>(connectNotice, "[data-world-connect-decline]");
  // The host controls (admin token, invite minting, module install,
  // host view) are optional: the program-only surface (#2146 phase 2)
  // renders a guest page without them, and their wiring below is
  // guarded. The guest surface itself stays required.
  if (
    !name ||
    !capability ||
    !worldInput ||
    !joinButton ||
    !chatForm ||
    !chatInput ||
    !inputForm ||
    !gameInput ||
    !log ||
    !view ||
    !recordsView ||
    !recordsRefresh ||
    !participants ||
    !status ||
    !copyButton ||
    !inviteOutput
  )
    return;

  // Explain the browser/native ticket boundary at the join entry point.
  // This disclosure is informational and its unavailable control stays
  // disabled; it never intercepts or changes the existing capability join.
  const joinSurface = root.querySelector<HTMLElement>('[aria-label="Join world"]');
  joinSurface?.prepend(renderBrowserTicketJoinDisclosure(document));

  // The live channel this page's app bound, rendered by the server
  // as a data attribute on the root element (#2325); the historical
  // /ws/world remains the default for pages rendered without one.
  const worldSocketPath = root.dataset.worldSocket ?? "/ws/world";
  // `/world?world=arena` opens the page on that world.
  worldInput.value = new URLSearchParams(window.location.search).get("world") ?? "";
  // The keyboard encoder for this connection (#787 Slice F): the legacy
  // encoder is the default; `?keyboard=kitty` selects the
  // kitty-disambiguate-v1 rich encoder for worlds compiled with the
  // extended Key module. The choice is fixed for the page's lifetime —
  // switching encoders mid-connection would mix two key grammars on one
  // input stream.
  const encodeKey =
    new URLSearchParams(window.location.search).get("keyboard") === "kitty"
      ? richTerminalBytesForKey
      : terminalBytesForKey;
  // A program-only surface (#2146 phase 2) pins its world server-side:
  // the rendered data-world-program wins over the ?world= parameter.
  if (root.dataset.worldProgram) worldInput.value = root.dataset.worldProgram;
  // The world a request is addressed to; `null` means the server's default.
  const selectedWorld = (): string | null => worldInput.value.trim() || null;
  const acceptedPublisherKey = (world: string | null): string => {
    const worldKey = world === null ? "default" : `named:${encodeURIComponent(world)}`;
    return `id-world-accepted-publisher:${window.location.host}:${worldKey}`;
  };

  const storageKey = `id-world-capability:${window.location.host}`;
  capability.value = sessionStorage.getItem(storageKey) ?? "";
  let socket: WebSocket | null = null;
  let connectConsent: {
    token: string;
    world: string | null;
    moduleHash: string;
    releaseIdentity: string;
    publisher: string;
  } | null = null;
  let pendingRelease: VerifiedWorldRelease | null = null;
  let connectGeneration = 0;
  capability.addEventListener("input", () => {
    connectConsent = null;
    pendingRelease = null;
    connectGeneration += 1;
  });
  worldInput.addEventListener("input", () => {
    connectConsent = null;
    pendingRelease = null;
    connectGeneration += 1;
    invalidateWorkingSetPlan("World selection changed. Join to refresh authorization and local availability.");
  });
  let cursor = 0;
  let renderedSurface: ScreenSurface | null = null;
  let renderedViewRevision: number | null = null;
  let resumeToken: string | null = null;
  let sentViewport: { width: number; height: number } | null = null;
  const graphZoom = new GraphZoomModel();
  let graphZoomSnapshot = graphZoom.resetZoom();
  const graphZoomControls = document.createElement("div");
  graphZoomControls.dataset.worldZoomControls = "";
  graphZoomControls.className = "flex items-center gap-2";
  graphZoomControls.setAttribute("role", "group");
  graphZoomControls.setAttribute("aria-label", "World screen zoom");
  const makeZoomButton = (name: string, label: string): HTMLButtonElement => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "btn btn-ghost btn-xs";
    button.dataset[`worldZoom${name}`] = "";
    button.setAttribute("aria-label", label);
    button.textContent = label;
    return button;
  };
  const zoomOutButton = makeZoomButton("Out", "Zoom out");
  const zoomInButton = makeZoomButton("In", "Zoom in");
  const zoomResetButton = makeZoomButton("Reset", "Reset zoom");
  const zoomLevel = document.createElement("output");
  zoomLevel.dataset.worldZoomLevel = "";
  zoomLevel.setAttribute("aria-live", "polite");
  graphZoomControls.append(zoomOutButton, zoomResetButton, zoomInButton, zoomLevel);
  view.before(graphZoomControls);
  const cssPixels = (value: string): number => Number.parseFloat(value) || 0;
  const graphViewportCenter = () => {
    const style = getComputedStyle(view);
    return {
      x: (view.clientWidth - cssPixels(style.paddingLeft) - cssPixels(style.paddingRight)) / 2,
      y: (view.clientHeight - cssPixels(style.paddingTop) - cssPixels(style.paddingBottom)) / 2,
    };
  };
  const renderGraphZoom = (snapshot = graphZoomSnapshot) => {
    graphZoomSnapshot = snapshot;
    const { scale, offsetX, offsetY } = snapshot.transform;
    zoomLevel.textContent = `${Math.round(scale * 100)}%`;
    const screen = view.querySelector<HTMLElement>(".id-world-screen");
    const hasGraph = screen !== null;
    zoomOutButton.disabled = !hasGraph || scale <= MIN_GRAPH_SCALE;
    zoomInButton.disabled = !hasGraph || scale >= MAX_GRAPH_SCALE;
    zoomResetButton.disabled = !hasGraph || (scale === 1 && offsetX === 0 && offsetY === 0);
    if (!screen) {
      view.style.touchAction = "";
      return;
    }
    // Preserve one-contact browser scrolling while opting out of browser
    // pinch zoom; two-contact gestures are handled as local presentation.
    view.style.touchAction = "pan-x pan-y";
    screen.style.transformOrigin = "0 0";
    screen.style.transform = `translate(${offsetX}px, ${offsetY}px) scale(${scale})`;
  };
  const graphPoint = (event: PointerEvent) => {
    const rect = view.getBoundingClientRect();
    const style = getComputedStyle(view);
    const originX = rect.left + view.clientLeft + cssPixels(style.paddingLeft) - view.scrollLeft;
    const originY = rect.top + view.clientTop + cssPixels(style.paddingTop) - view.scrollTop;
    return { x: event.clientX - originX, y: event.clientY - originY };
  };
  const touchPointers = new Set<number>();
  let suppressPinchClick = false;
  view.addEventListener(
    "pointerdown",
    (event) => {
      if (event.pointerType !== "touch" || !view.querySelector(".id-world-screen")) return;
      const point = graphPoint(event);
      touchPointers.add(event.pointerId);
      renderGraphZoom(graphZoom.handle({ type: "down", id: event.pointerId, ...point }));
      if (graphZoomSnapshot.gesture.kind !== "pinch") return;
      suppressPinchClick = true;
      event.preventDefault();
      for (const pointerId of graphZoomSnapshot.gesture.pointerIds) {
        try {
          view.setPointerCapture(pointerId);
        } catch {
          // A disconnected pane or synthetic pointer can reject capture; the
          // local gesture still works while subsequent events target the pane.
        }
      }
    },
    { passive: false },
  );
  view.addEventListener(
    "pointermove",
    (event) => {
      if (event.pointerType !== "touch" || !touchPointers.has(event.pointerId)) return;
      if (graphZoomSnapshot.gesture.kind === "pinch") event.preventDefault();
      renderGraphZoom(graphZoom.handle({ type: "move", id: event.pointerId, ...graphPoint(event) }));
    },
    { passive: false },
  );
  view.addEventListener(
    "pointerup",
    (event) => {
      if (event.pointerType !== "touch" || !touchPointers.delete(event.pointerId)) return;
      const pinching = graphZoomSnapshot.gesture.kind === "pinch";
      if (pinching) event.preventDefault();
      renderGraphZoom(graphZoom.handle({ type: "up", id: event.pointerId }));
      if (suppressPinchClick && touchPointers.size === 0) {
        window.setTimeout(() => {
          suppressPinchClick = false;
        }, 0);
      }
    },
    { passive: false },
  );
  view.addEventListener("pointercancel", (event) => {
    if (event.pointerType !== "touch" || !touchPointers.delete(event.pointerId)) return;
    touchPointers.clear();
    suppressPinchClick = false;
    renderGraphZoom(graphZoom.handle({ type: "cancel" }));
  });
  view.addEventListener(
    "click",
    (event) => {
      if (!suppressPinchClick || event.detail === 0) return;
      suppressPinchClick = false;
      event.preventDefault();
      event.stopPropagation();
    },
    { capture: true },
  );
  zoomOutButton.addEventListener("click", () => {
    renderGraphZoom(graphZoom.zoomBy(1 / 1.2, graphViewportCenter()));
  });
  zoomInButton.addEventListener("click", () => {
    renderGraphZoom(graphZoom.zoomBy(1.2, graphViewportCenter()));
  });
  zoomResetButton.addEventListener("click", () => renderGraphZoom(graphZoom.resetZoom()));
  renderGraphZoom();
  let records: Record<string, unknown> = {};
  let recordsAfter: string | null = null;
  let recordsPending = false;
  let recordsRefetch = false;
  let pendingWorkingSetRequest: (OfflineWorkingSetRequest & { requestId: number }) | null = null;
  let pendingWorkingSetPersist = false;
  let nextWorkingSetRequestId = 1;
  let workingSetRefetch = false;
  // Current-session records have fresh host authorization only after a
  // complete live records response. A cached snapshot is never enough to
  // assert that the grant is still current while disconnected.
  let liveRecordsReady = false;
  let liveRecordsWorld: string | null = null;
  // A transport socket is not a joined world session. Input and other
  // guest requests stay blocked until this connection receives an
  // authorization-bearing server frame (snapshot/event/view).
  let sessionJoined = false;
  let documentsNames: string[] = [];
  let documentsAfter: string | null = null;
  let documentsPages = 0;
  let documentsPending = false;
  let documentPending = false;
  const reconnectTelemetry = createWorldReconnectTelemetry();
  // Diagnostics exposure (#26266): a live snapshot for the console /
  // support tooling; updated on every disconnect and successful open.
  (window as unknown as Record<string, unknown>).idWorldReconnectTelemetry = () => ({
    ...reconnectTelemetry,
  });
  let intentionalClose = false;
  let hostMode = false;
  // Bumped when a host-view load starts and when the user leaves host
  // mode (Join world): a host response that lands after a mode switch is
  // stale and must not overwrite the guest session (same discipline as
  // the #1461 socket identity guard, for the HTTP path).
  let hostViewGeneration = 0;
  let refreshHostView: () => Promise<void> = async () => {};

  // #10927: the offline read model. `offlineSnapshot` accumulates the
  // rendered state of the world being joined (identity, participants,
  // last applied sequence, rendered view, records) and is written
  // through to the snapshot store after every frame that changes it,
  // so a reload can read the world with no connection at all.
  // `offlineWorld` is the world name (null = default world) the
  // accumulated snapshot belongs to.
  let offlineSnapshot: StoredWorldSnapshot | null = null;
  let offlineWorld: string | null = null;
  // #10927 slice 2: offline cursors and a cursor carried across a
  // disconnect have no durable journal identity. While set, the next join
  // asks for an authoritative snapshot instead of replaying a suffix.
  let requiresFreshSnapshot = false;
  let notificationResyncPending = new URLSearchParams(location.search).has("client-notify");
  const persistOfflineSnapshot = () => {
    if (offlineSnapshot) saveWorldSnapshot(localStorage, window.location.host, offlineWorld, offlineSnapshot);
  };
  const renderParticipants = (list: Array<{ id: number; display_name: string }>, offline = false) => {
    participants.replaceChildren();
    for (const participant of list) {
      const tag = document.createElement("span");
      tag.className = `badge badge-outline mr-2${offline ? " opacity-60" : ""}`;
      tag.dataset.participant = String(participant.id);
      tag.textContent = offline ? `${participant.display_name} (offline)` : participant.display_name;
      participants.append(tag);
    }
  };
  // Restore the stored snapshot for `world` as the offline read
  // state: participants, view and records render with no socket, the
  // resume cursor is seeded from the stored sequence, and the status
  // says the shell is offline (a reader, not a writer).
  const restoreOfflineSnapshot = (world: string | null) => {
    offlineWorld = world;
    const stored = loadWorldSnapshot(localStorage, window.location.host, world);
    offlineSnapshot = stored;
    renderSavedOfflineWorkingSet(world);
    // A world selection or a stored snapshot carries no proof that its
    // sequence belongs to the host's current journal. The next join must
    // re-snapshot rather than replay from that cursor (or the prior world).
    requiresFreshSnapshot = true;
    if (!stored) return;
    cursor = stored.sequence;
    renderParticipants(stored.participants, true);
    if (stored.view?.kind === "surface" && renderWorldSurface(view, stored.view.surface)) {
      renderedSurface = stored.view.surface;
      renderedViewRevision = stored.view_revision;
      renderGraphZoom();
    } else if (stored.view?.kind === "text") {
      view.textContent = stored.view.text;
      renderedViewRevision = stored.view_revision;
      renderGraphZoom();
    }
    records = { ...stored.records };
    recordsView.textContent = JSON.stringify(records, null, 2);
    appendLine(
      log,
      `Showing ${stored.world_id} from the saved snapshot at event ${stored.sequence} (offline, read-only)`,
    );
    setStatus("Offline — saved snapshot");
  };

  const refreshGrantPage = async () => {
    if (!grantPageRefresh || !grantPageStatus || !grantPageList) return;
    grantPageRefresh.disabled = true;
    grantPageStatus.textContent = "Loading remembered permissions…";
    try {
      const clientId = localStorage.getItem("id_identity_client_id")?.trim() || "unregistered";
      const key = `id-capability-baselines:${window.location.host}:${clientId}`;
      let baselineStore: unknown = { baselines: {} };
      const stored = localStorage.getItem(key);
      if (stored) {
        try {
          const parsed: unknown = JSON.parse(stored);
          if (
            typeof parsed === "object" &&
            parsed !== null &&
            !Array.isArray(parsed) &&
            "baselines" in parsed &&
            typeof parsed.baselines === "object" &&
            parsed.baselines !== null &&
            !Array.isArray(parsed.baselines)
          ) {
            baselineStore = parsed;
          }
        } catch {
          baselineStore = { baselines: {} };
        }
      }
      const response = await fetchWorldRequest(fetch, "/api/world/grant-page", {
        method: "POST",
        headers: { "content-type": "application/json", accept: "application/json" },
        body: JSON.stringify({ baseline_store: baselineStore }),
      });
      if (!response.ok) throw new Error(`grant-page request failed (${response.status})`);
      const listing = parseGrantPageResponse(await response.json());
      if (!root.isConnected) return;
      renderCapabilityGrants(grantPageList, listing.worlds);
      grantPageStatus.textContent = `${listing.worlds.length} world${listing.worlds.length === 1 ? "" : "s"} with remembered decisions.`;
    } catch (error) {
      if (root.isConnected) {
        grantPageStatus.textContent =
          error instanceof WorldRequestTimeoutError
            ? "Remembered permissions timed out. Refresh to try again."
            : "Remembered permissions are unavailable.";
      }
    } finally {
      if (grantPageRefresh) grantPageRefresh.disabled = false;
    }
  };
  grantPage?.addEventListener("toggle", () => {
    if (grantPage.open) void refreshGrantPage();
  });
  grantPageRefresh?.addEventListener("click", () => void refreshGrantPage());

  const setStatus = (text: string, state: "idle" | "good" | "error" = "idle") => {
    status.textContent = text;
    status.dataset.state = state;
  };

  const invalidateWorkingSetPlan = (message: string, cancelSelected = true) => {
    liveRecordsReady = false;
    liveRecordsWorld = null;
    if (cancelSelected) {
      pendingWorkingSetRequest = null;
      pendingWorkingSetPersist = false;
      workingSetRefetch = false;
    }
    if (workingSetPlanButton) workingSetPlanButton.disabled = true;
    workingSetResults?.replaceChildren();
    if (workingSetStatus) workingSetStatus.textContent = message;
  };

  const renderWorkingSetItems = (plan: OfflineWorkingSetPlan, label?: string) => {
    if (!workingSetResults) return;
    workingSetResults.replaceChildren();
    // #26251: labelled per-document offline readiness indicator, derived
    // from the same plan so it flips live as caching completes/evicts.
    const readiness = documentOfflineReadiness(
      plan,
      plan.items.map((item) => item.id),
    );
    const indicator = document.createElement("li");
    indicator.dataset.offlineReadiness = readiness;
    indicator.setAttribute("aria-label", `Offline readiness: ${offlineReadinessLabel(readiness)}`);
    indicator.textContent = offlineReadinessLabel(readiness);
    workingSetResults.append(indicator);
    for (const item of plan.items) {
      const row = document.createElement("li");
      row.textContent = `${item.id}: ${label ?? item.status}`;
      workingSetResults.append(row);
    }
  };

  const renderSavedOfflineWorkingSet = (world: string | null) => {
    if (!workingSetIds || !workingSetMaxObjects || !workingSetMaxBytes || !workingSetStatus || !workingSetResults)
      return;
    workingSetResults.replaceChildren();
    const saved = loadOfflineWorkingSet(localStorage, window.location.host, world);
    if (!saved) {
      workingSetStatus.textContent = "No saved working set for this world.";
      return;
    }
    workingSetIds.value = saved.ids.join(", ");
    workingSetMaxObjects.value = String(saved.maxObjects);
    workingSetMaxBytes.value = String(saved.maxBytes);
    workingSetResults.replaceChildren();
    for (const id of saved.ids) {
      const row = document.createElement("li");
      row.textContent = Object.hasOwn(saved.savedRecords, id)
        ? `${id}: saved, authorization unverified`
        : `${id}: missing`;
      workingSetResults.append(row);
    }
    const savedCount = Object.keys(saved.savedRecords).length;
    workingSetStatus.textContent = `Saved but unverified: ${savedCount} saved / ${saved.ids.length} requested. Join to revalidate authorization.`;
  };

  const revalidateSavedWorkingSet = () => {
    const saved = loadOfflineWorkingSet(localStorage, window.location.host, selectedWorld());
    // Multiple completed records refreshes coalesce behind the in-flight
    // selected request rather than replacing its request-scoped evidence.
    if (
      !saved ||
      !workingSetStatus ||
      !sessionJoined ||
      socket?.readyState !== WebSocket.OPEN ||
      pendingWorkingSetRequest
    )
      return;
    pendingWorkingSetRequest = {
      ids: saved.ids,
      maxObjects: saved.maxObjects,
      maxBytes: saved.maxBytes,
      requestId: nextWorkingSetRequestId++,
    };
    pendingWorkingSetPersist = false;
    if (workingSetPlanButton) workingSetPlanButton.disabled = true;
    socket.send(
      JSON.stringify({
        type: "selected_records",
        capability: capability.value.trim(),
        requestId: pendingWorkingSetRequest.requestId,
        ids: saved.ids,
        maxObjects: saved.maxObjects,
        maxBytes: saved.maxBytes,
      }),
    );
    workingSetStatus.textContent = "Rechecking saved IDs with the joined world…";
  };

  const planLiveWorkingSet = () => {
    if (
      !workingSetIds ||
      !workingSetMaxObjects ||
      !workingSetMaxBytes ||
      !workingSetPlanButton ||
      !workingSetStatus ||
      !workingSetResults
    ) {
      return;
    }
    if (
      !liveRecordsReady ||
      liveRecordsWorld !== selectedWorld() ||
      socket?.readyState !== WebSocket.OPEN ||
      hostMode
    ) {
      invalidateWorkingSetPlan("Join the world to refresh authorization and local availability.");
      return;
    }

    if (pendingWorkingSetRequest) return;
    const ids = workingSetIds.value
      .split(/[\n,]/)
      .map((id) => id.trim())
      .filter(Boolean);
    const maxObjects = workingSetMaxObjects.valueAsNumber;
    const maxBytes = workingSetMaxBytes.valueAsNumber;
    if (
      ids.length === 0 ||
      ids.length > 64 ||
      new Set(ids).size !== ids.length ||
      ids.some((id) => new TextEncoder().encode(id).byteLength > 256) ||
      !Number.isSafeInteger(maxObjects) ||
      maxObjects < 0 ||
      maxObjects > 64 ||
      !Number.isSafeInteger(maxBytes) ||
      maxBytes < 0 ||
      maxBytes > 786432
    ) {
      // The form needs correction, not a fresh login or records request.
      workingSetResults.replaceChildren();
      workingSetStatus.textContent = "Enter up to 64 unique non-empty IDs and safe non-negative integer limits.";
      return;
    }
    const request: OfflineWorkingSetRequest & { requestId: number } = {
      ids,
      maxObjects,
      maxBytes,
      requestId: nextWorkingSetRequestId++,
    };
    pendingWorkingSetRequest = request;
    pendingWorkingSetPersist = true;
    workingSetPlanButton.disabled = true;
    if (workingSetStatus) workingSetStatus.textContent = "Checking selected IDs with the joined world…";
    socket.send(
      JSON.stringify({
        type: "selected_records",
        capability: capability.value.trim(),
        requestId: request.requestId,
        ids,
        maxObjects,
        maxBytes,
      }),
    );
  };

  workingSetPlanButton?.addEventListener("click", planLiveWorkingSet);
  workingSetForgetButton?.addEventListener("click", () => {
    // Fence any in-flight save before touching storage. Forget itself sends
    // nothing to the server and cannot modify the offline world snapshot.
    pendingWorkingSetRequest = null;
    pendingWorkingSetPersist = false;
    workingSetRefetch = false;
    if (workingSetPlanButton) workingSetPlanButton.disabled = !liveRecordsReady;
    let forgotten = false;
    try {
      forgotten = forgetOfflineWorkingSet(localStorage, window.location.host, selectedWorld());
    } catch {
      // Some browser policies throw on accessing localStorage itself.
    }
    workingSetResults?.replaceChildren();
    if (forgotten && workingSetIds) workingSetIds.value = "";
    if (workingSetStatus) {
      workingSetStatus.textContent = forgotten
        ? "Saved working set forgotten on this device."
        : "Could not remove and verify the saved working set on this device.";
    }
  });

  const isRecord = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);
  // #7928: fields a socket handler renders or acts on must be strings
  // when present. A present-but-non-string value (object, array,
  // number, null) makes the frame an invalid response for that
  // handler — never coerced into the UI ("[object Object]", "a,b")
  // and never treated as a success.
  const hasNonStringField = (frame: Record<string, unknown>, fields: string[]): boolean =>
    fields.some((field) => frame[field] !== undefined && typeof frame[field] !== "string");
  const isFiniteNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
  // #10401: snapshot/event sequence and participant-id fields are
  // protocol u64s. Finiteness alone accepts -1, 1.5 and 1e100, and an
  // accepted value is assigned to (snapshot) or raised into (event)
  // the reconnect cursor, poisoning resume. Require the same
  // safe-non-negative-integer shape PR #4250's collab INIT version
  // check uses, so such frames fall into the rejectFrame() path.
  const isSafeNonNegativeInteger = (value: unknown): value is number =>
    typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
  const isWorldSnapshot = (value: unknown): value is NonNullable<WorldFrame["snapshot"]> =>
    isRecord(value) &&
    typeof value.world_id === "string" &&
    isSafeNonNegativeInteger(value.current_sequence) &&
    Array.isArray(value.participants) &&
    value.participants.every(
      (participant) =>
        isRecord(participant) &&
        isSafeNonNegativeInteger(participant.id) &&
        typeof participant.display_name === "string",
    );
  const isWorldEvent = (value: unknown): value is NonNullable<WorldFrame["event"]> => {
    if (
      !isRecord(value) ||
      !isSafeNonNegativeInteger(value.sequence) ||
      !isSafeNonNegativeInteger(value.participant_id) ||
      !isRecord(value.kind)
    ) {
      return false;
    }
    if (value.kind.kind === "chat") return typeof value.kind.data === "string";
    if (value.kind.kind === "input") {
      return Array.isArray(value.kind.data) && value.kind.data.every(isFiniteNumber);
    }
    return false;
  };
  // #7908: the records frame is shape-checked like its snapshot/event
  // siblings. `records` merges into the rendered set, so a non-object
  // value (a string merges per-character, an array per-index, a number
  // silently as an empty page) corrupts the render; `next_after` is
  // echoed back verbatim as the `after` cursor, so a non-string cursor
  // poisons the pagination chain. Both must match the declared
  // WorldFrame contract before anything is merged or adopted.
  const isWorldRecords = (frame: WorldFrame): boolean =>
    (frame.records === undefined || isRecord(frame.records)) &&
    (frame.next_after === undefined || frame.next_after === null || typeof frame.next_after === "string");
  const rejectFrame = () => {
    setStatus("Received an invalid world frame", "error");
    appendLine(log, "error: invalid world frame");
  };

  // #8938: presented forms render as trusted widgets inside the view pane.
  // The send callback drops a frame when the socket is not open, so a click
  // during a reconnect never claims an answer was delivered.
  const formPresenter: FormPresenter = createFormPresenter(view, {
    send: (frame) => {
      if (hostMode || socket?.readyState !== WebSocket.OPEN) {
        setStatus("Join the world before answering a form", "error");
        return false;
      }
      socket.send(JSON.stringify(frame));
      return true;
    },
  });

  const showCapability = (value: string) => {
    capability.value = value;
    sessionStorage.setItem(storageKey, value);
    inviteOutput.hidden = false;
  };

  const receiveBinary = async (bytes: Uint8Array) => {
    // Negotiated binary screen transport (#12242, Rust half #12655):
    // a binary message is one versioned MessagePack view patch,
    // applied exactly like a JSON view frame's patch. Compressed
    // version-2 frames (#805) inflate through the async decoder.
    // Anything undecodable or inapplicable falls back to asking for
    // a full view, the same recovery as a JSON patch whose base
    // mismatches.
    try {
      const frame = await decodeViewPatchAsync(bytes);
      if (frame && renderedSurface && renderedViewRevision === frame.base_view_revision) {
        const patched = applyScreenPatchAndRender(view, renderedSurface, frame.patch);
        if (patched) {
          renderGraphZoom();
          sessionJoined = true;
          renderedSurface = patched;
          renderedViewRevision = frame.view_revision;
          resumeToken = frame.resume_token;
          return;
        }
      }
    } catch {
      // Any failure below falls through to a full view.
    }
    sendViewport(true);
  };

  const receive = (raw: string) => {
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw) as unknown;
    } catch {
      rejectFrame();
      return;
    }
    if (!isRecord(parsed) || typeof parsed.type !== "string") {
      rejectFrame();
      return;
    }
    const frame = parsed as WorldFrame;
    switch (frame.type) {
      case "snapshot": {
        const snapshot = frame.snapshot;
        if (!isWorldSnapshot(snapshot)) {
          rejectFrame();
          return;
        }
        cursor = snapshot.current_sequence;
        sessionJoined = true;
        // A live host snapshot proves journal continuity for this page
        // lifetime: later reconnects may resume from the live cursor.
        requiresFreshSnapshot = false;
        invalidateWorkingSetPlan("Loading authorized records from the joined world…");
        renderParticipants(snapshot.participants);
        // #10927: a snapshot (re)starts the offline read model for
        // this world. Records are reset — the records fetch below
        // re-reads them against this snapshot — while the rendered
        // view carries over until the host re-sends it.
        offlineSnapshot = {
          world_id: snapshot.world_id,
          sequence: cursor,
          participants: snapshot.participants.map((participant) => ({
            id: participant.id,
            display_name: participant.display_name,
          })),
          view: offlineSnapshot?.view ?? null,
          view_revision: offlineSnapshot?.view_revision ?? null,
          records: {},
        };
        persistOfflineSnapshot();
        appendLine(log, `Connected to ${snapshot.world_id} at event ${cursor}`);
        setStatus("Connected", "good");
        if (!hostMode) requestRecords();
        break;
      }
      case "event": {
        const event = frame.event;
        if (!isWorldEvent(event)) {
          rejectFrame();
          return;
        }
        sessionJoined = true;
        cursor = Math.max(cursor, event.sequence);
        // #10927: the stored resume position tracks every applied event.
        if (offlineSnapshot) {
          offlineSnapshot.sequence = cursor;
          persistOfflineSnapshot();
        }
        if (event.kind.kind === "chat") {
          const who = participants.querySelector<HTMLElement>(`[data-participant="${event.participant_id}"]`);
          appendLine(log, `${who?.textContent ?? `player ${event.participant_id}`}: ${String(event.kind.data)}`);
        } else {
          appendLine(log, `input #${event.sequence} from player ${event.participant_id}`);
          requestRecords();
        }
        break;
      }
      case "view": {
        // #7924: view frames are shape-checked before any state changes:
        // data must be a string and a present revision must be a finite
        // number, mirroring the snapshot/event rejectFrame() discipline.
        if (
          (frame.data !== undefined && typeof frame.data !== "string") ||
          (frame.view_revision !== undefined && frame.view_revision !== null && !isFiniteNumber(frame.view_revision)) ||
          (frame.base_view_revision !== undefined &&
            frame.base_view_revision !== null &&
            !isFiniteNumber(frame.base_view_revision)) ||
          (frame.resume_token !== undefined && frame.resume_token !== null && typeof frame.resume_token !== "string")
        ) {
          rejectFrame();
          return;
        }
        sessionJoined = true;
        if (frame.patch) {
          if (
            renderedSurface &&
            renderedViewRevision === frame.base_view_revision &&
            typeof frame.view_revision === "number"
          ) {
            const patched = applyScreenPatchAndRender(view, renderedSurface, frame.patch);
            if (patched) {
              renderGraphZoom();
              renderedSurface = patched;
              renderedViewRevision = frame.view_revision;
              resumeToken = frame.resume_token ?? null;
              // #10927: the offline store holds the patched surface.
              if (offlineSnapshot) {
                offlineSnapshot.view = { kind: "surface", surface: patched };
                offlineSnapshot.view_revision = frame.view_revision;
                persistOfflineSnapshot();
              }
              break;
            }
          }
          // A gap or invalid patch means the browser no longer has the exact
          // base. A forced same-size resize asks the server to reset with a
          // full view, and the stale unit is dropped with it.
          sendViewport(true);
          break;
        }
        if (frame.surface && frame.surface.kind === "form") {
          // #8938: a presented form renders trusted widgets built from this
          // browser's own input manifest; the program supplies data only.
          // The authoritative screen is replaced, so drop its patch base.
          renderedSurface = null;
          resumeToken = null;
          renderedViewRevision = frame.view_revision ?? null;
          formPresenter.present(frame.surface);
          renderGraphZoom();
          // #10927: a form is an interactive presentation, not offline
          // content — the store keeps no view behind it.
          if (offlineSnapshot) {
            offlineSnapshot.view = null;
            offlineSnapshot.view_revision = renderedViewRevision;
            persistOfflineSnapshot();
          }
          break;
        }
        if (frame.surface?.kind === "screen" && renderWorldSurface(view, frame.surface)) {
          formPresenter.present(null);
          renderGraphZoom();
          renderedSurface = frame.surface;
          renderedViewRevision = frame.view_revision ?? null;
          resumeToken = frame.resume_token ?? null;
          // #10927: the offline store holds the rendered screen.
          if (offlineSnapshot) {
            offlineSnapshot.view = { kind: "surface", surface: frame.surface };
            offlineSnapshot.view_revision = renderedViewRevision;
            persistOfflineSnapshot();
          }
          break;
        }
        if (frame.data !== undefined) {
          formPresenter.present(null);
          view.textContent = frame.data;
          renderGraphZoom();
          renderedSurface = null;
          resumeToken = null;
          renderedViewRevision = frame.view_revision ?? null;
          // #10927: the offline store holds the rendered text view.
          if (offlineSnapshot) {
            offlineSnapshot.view = { kind: "text", text: frame.data };
            offlineSnapshot.view_revision = renderedViewRevision;
            persistOfflineSnapshot();
          }
        }
        break;
      }
      case "form_result_status": {
        // #8938: the reply to one form answer. Acceptance clears the widget;
        // a rejection that carries a fresh presentation token re-presents
        // the form with that token, exactly as the SSH presenter does.
        formPresenter.settle(frame);
        break;
      }
      case "selected_records": {
        const request = pendingWorkingSetRequest;
        // A late reply must not consume a newer request (including after a
        // reconnect). The socket handlers also reject obsolete connections.
        if (!request || frame.requestId !== request.requestId) return;
        if (
          workingSetRefetch &&
          isSafeNonNegativeInteger(frame.sequence) &&
          frame.sequence < cursor &&
          socket?.readyState === WebSocket.OPEN &&
          sessionJoined
        ) {
          // Ordinary records refreshes preserve the user's selected IDs and
          // save intent. Replace stale evidence with one fresh correlated read.
          pendingWorkingSetRequest = { ...request, requestId: nextWorkingSetRequestId++ };
          workingSetRefetch = false;
          socket.send(
            JSON.stringify({
              type: "selected_records",
              capability: capability.value.trim(),
              ...pendingWorkingSetRequest,
            }),
          );
          return;
        }
        pendingWorkingSetRequest = null;
        const persist = pendingWorkingSetPersist;
        pendingWorkingSetPersist = false;
        workingSetRefetch = false;
        try {
          if (
            !isRecord(frame.records) ||
            new TextEncoder().encode(raw).byteLength > 786432 ||
            (frame.sequence !== undefined && !isSafeNonNegativeInteger(frame.sequence)) ||
            (frame.sequence !== undefined && frame.sequence < cursor)
          ) {
            throw new RangeError("invalid selected records sequence or size");
          }
          const inventory = observationsFromSelectedResponse(request, frame.selection, frame.records, frame.records);
          if (frame.sequence === undefined && inventory.some((item) => item.authorization !== "denied")) {
            throw new RangeError("authorized results need a sequence");
          }
          const livePlan = planOfflineWorkingSet(request, inventory);
          if (livePlan.readyObjects !== Object.keys(frame.records).length) {
            throw new RangeError("selected response exceeded request limits");
          }
          if (
            persist &&
            !saveOfflineWorkingSet(
              localStorage,
              window.location.host,
              selectedWorld(),
              request,
              livePlan,
              frame.records,
            )
          ) {
            throw new RangeError("working set could not be saved and verified locally");
          }
          const stored = loadOfflineWorkingSet(localStorage, window.location.host, selectedWorld());
          const localInventory = observationsFromSelectedResponse(
            request,
            frame.selection,
            frame.records,
            stored?.savedRecords ?? {},
          );
          const plan = planOfflineWorkingSet(request, localInventory);
          renderWorkingSetItems(plan);
          if (workingSetStatus) {
            workingSetStatus.textContent =
              `${plan.readyObjects} ready / ${plan.requestedObjects} requested; ` +
              `${plan.readyBytes} / ${plan.maxBytes} bytes confirmed by local readback.`;
          }
        } catch {
          rejectFrame();
          workingSetResults?.replaceChildren();
          if (workingSetStatus)
            workingSetStatus.textContent = "Selected records could not be verified. No objects are marked ready.";
        }
        if (workingSetPlanButton) workingSetPlanButton.disabled = !liveRecordsReady;
        break;
      }
      case "records": {
        if (!recordsPending) return;
        if (!isWorldRecords(frame)) {
          rejectFrame();
          return;
        }
        // #2953 (define, don't assign): frame.records is peer-supplied, so
        // its keys are stored with define semantics — Object.assign would
        // run a "__proto__" key through the setter instead of storing it.
        for (const [k, v] of Object.entries(frame.records ?? {})) {
          Object.defineProperty(records, k, { value: v, writable: true, enumerable: true, configurable: true });
        }
        recordsAfter = frame.next_after ?? null;
        if (recordsAfter === null) {
          recordsPending = false;
          recordsView.textContent = JSON.stringify(records, null, 2);
          // #10927: a complete records set joins the offline snapshot.
          if (offlineSnapshot) {
            offlineSnapshot.records = { ...records };
            persistOfflineSnapshot();
          }
          if (socket?.readyState === WebSocket.OPEN && !hostMode && liveRecordsWorld === selectedWorld()) {
            liveRecordsReady = true;
            if (workingSetPlanButton) workingSetPlanButton.disabled = false;
            if (loadOfflineWorkingSet(localStorage, window.location.host, selectedWorld())) {
              revalidateSavedWorkingSet();
            } else if (workingSetStatus) {
              workingSetStatus.textContent = "Authorized records loaded. Check the local snapshot against your limits.";
            }
          }
          // #1458: a re-request arrived while this fetch was in flight
          // and was coalesced (see requestRecords). Now that a complete
          // set has rendered, run the refetch it was waiting for.
          if (recordsRefetch) {
            recordsRefetch = false;
            requestRecords();
          }
        } else {
          socket?.send(
            JSON.stringify({
              type: "records",
              capability: capability.value.trim(),
              after: recordsAfter,
            }),
          );
        }
        break;
      }
      case "documents": {
        if (!documentsPending) return;
        const refusal = documentsRefusal(frame);
        if (refusal) {
          documentsPending = false;
          documentsPages = 0;
          setStatus(refusal.message, "error");
          return;
        }
        const page = parseDocumentsPage(frame);
        if (!page) {
          documentsPending = false;
          documentsPages = 0;
          rejectFrame();
          return;
        }
        documentsPages += 1;
        try {
          documentsAfter = nextDocumentsCursor(documentsAfter, page.nextAfter, documentsPages);
        } catch (error) {
          documentsPending = false;
          documentsPages = 0;
          setStatus(error instanceof Error ? error.message : "Documents listing failed", "error");
          return;
        }
        documentsNames.push(...page.names);
        if (documentsAfter === null) {
          documentsPending = false;
          documentsPages = 0;
          renderDocumentsList();
        } else {
          socket?.send(
            JSON.stringify(
              documentsFrame(capability.value.trim(), {
                prefix: documentsPrefix?.value.trim() || null,
                after: documentsAfter,
              }),
            ),
          );
        }
        break;
      }
      case "document": {
        if (!documentPending) return;
        documentPending = false;
        const read = parseDocumentRead(frame);
        if (!read) {
          rejectFrame();
          return;
        }
        if (documentsView)
          documentsView.textContent = `--- ${read.name} (${read.size} bytes; read-only) ---\n${read.text}`;
        break;
      }
      case "invite": {
        const invite = frame.invite ?? frame;
        // #7924: a present capability must be a string before it can be
        // persisted; a missing capability stays a no-op (below).
        if (
          (frame.invite !== undefined && !isRecord(frame.invite)) ||
          (invite.capability !== undefined && invite.capability !== null && typeof invite.capability !== "string") ||
          (invite.display_name !== undefined && invite.display_name !== null && typeof invite.display_name !== "string")
        ) {
          rejectFrame();
          return;
        }
        if (invite.capability) {
          showCapability(invite.capability);
          appendLine(log, `Invite created for ${invite.display_name ?? (name.value || "guest")}`);
          setStatus("Invite ready to share", "good");
        }
        break;
      }
      case "gap_reset": {
        if (
          (frame.after !== undefined && !isSafeNonNegativeInteger(frame.after)) ||
          (frame.oldest_retained !== undefined && !isSafeNonNegativeInteger(frame.oldest_retained))
        ) {
          rejectFrame();
          return;
        }
        requiresFreshSnapshot = true;
        cursor = 0;
        resumeToken = null;
        renderedSurface = null;
        renderedViewRevision = null;
        recordsPending = false;
        recordsRefetch = false;
        documentsPending = false;
        documentPending = false;
        appendLine(log, "Stream history gap detected; requesting fresh world snapshot…");
        setStatus("Resyncing snapshot…");
        if (socket?.readyState === WebSocket.OPEN && capability.value.trim()) {
          const stale = socket;
          socket = null;
          stale.close();
          void connect();
        } else {
          sendViewport(true);
        }
        break;
      }
      case "error": {
        // #7924: a present message must be a string; never display a
        // coerced non-string value.
        if (frame.message !== undefined && frame.message !== null && typeof frame.message !== "string") {
          rejectFrame();
          return;
        }
        documentsPending = false;
        documentsPages = 0;
        documentPending = false;
        if (pendingWorkingSetRequest) {
          pendingWorkingSetRequest = null;
          pendingWorkingSetPersist = false;
          workingSetRefetch = false;
          workingSetResults?.replaceChildren();
          if (workingSetStatus)
            workingSetStatus.textContent = "Selected records request failed. No objects are marked ready.";
          if (workingSetPlanButton) workingSetPlanButton.disabled = !liveRecordsReady;
        }
        // #26637: a records-specific failure terminates that pagination
        // chain. Release coalescing so the next refresh can send a fresh
        // first page; unrelated errors leave the chain intact.
        if (frame.code === "records_fetch_failed" && recordsPending) {
          records = {};
          recordsAfter = null;
          recordsPending = false;
          recordsRefetch = false;
          liveRecordsReady = false;
          liveRecordsWorld = null;
          if (workingSetPlanButton) workingSetPlanButton.disabled = true;
        }
        setStatus(frame.message ?? "World request failed", "error");
        appendLine(log, `error: ${frame.message ?? "world request failed"}`);
        break;
      }
    }
  };

  const renderDocumentsList = () => {
    if (!documentsList) return;
    renderWorldDocuments(documentsList, documentsNames, requestDocument);
  };

  const requestDocument = (docName: string) => {
    if (socket?.readyState !== WebSocket.OPEN) {
      setStatus("Join the world before reading documents", "error");
      return;
    }
    documentPending = true;
    socket.send(JSON.stringify(documentFrame(capability.value.trim(), docName)));
  };

  const requestDocuments = () => {
    if (!sessionJoined || socket?.readyState !== WebSocket.OPEN) {
      setStatus("Join the world before reading documents", "error");
      return;
    }
    if (documentsPending) return;
    documentsNames = [];
    documentsAfter = null;
    documentsPages = 0;
    documentsPending = true;
    socket.send(
      JSON.stringify(documentsFrame(capability.value.trim(), { prefix: documentsPrefix?.value.trim() || null })),
    );
  };

  const requestRecords = () => {
    if (hostMode) {
      invalidateWorkingSetPlan("Join as a guest to check working-set readiness.");
      void refreshHostView();
      return;
    }
    if (!sessionJoined || socket?.readyState !== WebSocket.OPEN) {
      invalidateWorkingSetPlan("Join the world to refresh authorization and local availability.");
      setStatus("Join the world before reading records", "error");
      return;
    }
    // #1458: never overlap records fetches. Records pages carry no
    // fetch identity, so a first-page request sent mid-pagination lets
    // the stale chain's terminal page close the fresh fetch and render
    // as the result, while the fresh pages are then dropped by the
    // recordsPending guard. Coalesce instead: note that a refetch is
    // due and run it when the in-flight fetch completes.
    if (pendingWorkingSetRequest) workingSetRefetch = true;
    if (recordsPending) {
      invalidateWorkingSetPlan("Refreshing authorized records…", false);
      recordsRefetch = true;
      return;
    }
    invalidateWorkingSetPlan("Loading authorized records from the joined world…", false);
    liveRecordsWorld = selectedWorld();
    records = {};
    recordsAfter = null;
    recordsPending = true;
    // This session is joined, so it can also ask for records.
    socket.send(
      JSON.stringify({
        type: "records",
        capability: capability.value.trim(),
      }),
    );
  };

  const sendInputBytes = (bytes: Uint8Array) => {
    if (hostMode) {
      setStatus("Host view is read-only", "error");
      return false;
    }
    if (!sessionJoined || socket?.readyState !== WebSocket.OPEN) {
      setStatus("Join the world before sending game input", "error");
      return false;
    }
    const dataHex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
    socket.send(JSON.stringify({ type: "input", data_hex: dataHex }));
    return true;
  };

  view.addEventListener("keydown", (event: KeyboardEvent) => {
    // An IME owns interim keystrokes even when the browser reports a
    // printable key or Enter instead of a special Process/Dead key.
    if (event.isComposing) return;
    // The paste shortcut belongs to the browser, not the terminal encoder:
    // encoding Ctrl+V as the C0 byte 0x16 and preventing default would
    // cancel the paste event the listener below forwards as a paste frame,
    // so keyboard paste could never reach the program (#15170).
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "v") return;
    const bytes = encodeKey(event);
    if (!bytes) return;
    if (sendInputBytes(bytes)) event.preventDefault();
  });
  view.addEventListener("paste", (event: ClipboardEvent) => {
    if (hostMode) {
      event.preventDefault();
      return;
    }
    // An open transport alone is not an authorized guest session. Apply
    // the same gate as typed input before even reading clipboard text.
    if (!sessionJoined || socket?.readyState !== WebSocket.OPEN) {
      setStatus("Join the world before pasting", "error");
      event.preventDefault();
      return;
    }
    const text = event.clipboardData?.getData("text/plain");
    if (text === undefined || !text) return;
    if (new TextEncoder().encode(text).length > 4096) {
      setStatus("Paste is limited to 4096 UTF-8 bytes", "error");
      event.preventDefault();
      return;
    }
    socket.send(JSON.stringify({ type: "paste", text }));
    event.preventDefault();
  });

  // The resume unit: the token is worth sending only together with the
  // exact surface and revision it names. All three are retained across
  // reconnects and dropped together — a catch-up patch applies only to
  // that exact base, and the host honors the token only for the
  // viewport that produced the baseline.
  const hasResumableScreen = () => resumeToken !== null && renderedSurface !== null && renderedViewRevision !== null;
  const dropResumeUnit = () => {
    renderedSurface = null;
    renderedViewRevision = null;
    resumeToken = null;
  };
  const sendViewport = (force = false) => {
    if (hostMode || socket?.readyState !== WebSocket.OPEN) return;
    const style = getComputedStyle(view);
    const { width, height } = viewportCellsForPane({
      clientWidth: view.clientWidth,
      clientHeight: view.clientHeight,
      fontSize: Number.parseFloat(style.fontSize) || 16,
      paddingLeft: Number.parseFloat(style.paddingLeft) || 0,
      paddingRight: Number.parseFloat(style.paddingRight) || 0,
      paddingTop: Number.parseFloat(style.paddingTop) || 0,
      paddingBottom: Number.parseFloat(style.paddingBottom) || 0,
    });
    const sameAsLast = sentViewport?.width === width && sentViewport.height === height;
    // A same-size resize resets the host's retained screen baseline.
    // Keep it out of an unchanged reconnect so the resume token can
    // catch up against the retained surface instead.
    if (!force && sameAsLast) return;
    // A forced resync or a real viewport change invalidates the local
    // base too: the host answers with a full view at the new size.
    if (force || sentViewport !== null) dropResumeUnit();
    socket.send(JSON.stringify({ type: "resize", width, height }));
    sentViewport = { width, height };
  };
  const viewportObserver = new ResizeObserver(() => sendViewport());
  viewportObserver.observe(view);

  recordsRefresh.addEventListener("click", requestRecords);
  documentsRefresh?.addEventListener("click", requestDocuments);

  refreshHostView = async () => {
    invalidateWorkingSetPlan("Join as a guest to check working-set readiness.");
    if (!admin || !hostViewButton) return;
    const secret = admin.value.trim();
    if (!secret) {
      setStatus("Enter the world admin token to view as host", "error");
      return;
    }
    if (socket) {
      intentionalClose = true;
      const retired = socket;
      socket = null;
      retired.close();
    }
    const generation = ++hostViewGeneration;
    hostMode = true;
    chatForm.hidden = true;
    inputForm.hidden = true;
    view.tabIndex = -1;
    hostViewButton.disabled = true;
    setStatus("Loading read-only host view…");
    renderedSurface = null;
    renderedViewRevision = null;
    resumeToken = null;
    const world = selectedWorld();
    let after: string | null = null;
    let pages = 0;
    let recordsSequence: number | null = null;
    const allRecords: Record<string, unknown> = {};
    let firstPage = true;
    try {
      do {
        pages += 1;
        const params = new URLSearchParams();
        if (world) params.set("world", world);
        if (after) params.set("after", after);
        const response = await fetchWorldGet(fetch, `/api/world/host-view?${params}`, {
          headers: { "x-world-admin-token": secret },
          cache: "no-store",
        });
        if (!response.ok) {
          throw new Error(response.status === 401 ? "Host authorization denied" : "Host view unavailable");
        }
        if (generation !== hostViewGeneration || !hostMode) return;
        // Validate the page at the fetch boundary before any state is
        // touched (#7833): a wrong-shape 200 must fail closed with the
        // designed "Host view unavailable" error, never a raw TypeError
        // or bogus per-character records.
        const result = parseWorldHostViewPage(await response.json());
        if (recordsSequence !== null && recordsSequence !== result.records_sequence) {
          throw new Error("World records changed while paging; refresh the host view");
        }
        recordsSequence = result.records_sequence;
        for (const [k, v] of Object.entries(result.records)) {
          Object.defineProperty(allRecords, k, { value: v, writable: true, enumerable: true, configurable: true });
        }
        if (firstPage) {
          firstPage = false;
          cursor = result.snapshot?.current_sequence ?? 0;
          participants.replaceChildren();
          for (const participant of result.snapshot?.participants ?? []) {
            const tag = document.createElement("span");
            tag.className = "badge badge-outline mr-2";
            tag.textContent = participant.display_name;
            participants.append(tag);
          }
          renderedSurface = null;
          renderedViewRevision = null;
          resumeToken = null;
          if (result.surface && renderWorldSurface(view, result.surface)) {
            renderedSurface = result.surface;
          } else if (result.view) {
            view.textContent = result.view;
          } else if (!result.snapshot?.active_module_hash) {
            view.textContent = "No program is installed. Use Install or update program below.";
          } else {
            view.textContent = "The active program has no text view.";
          }
          renderGraphZoom();
          appendLine(log, `Viewing ${result.snapshot?.world_id ?? world ?? "default world"} as host (read-only)`);
        }
        after = advanceHostViewCursor({ previous: after, next: result.next_after, page: pages });
      } while (after !== null);
      recordsView.textContent = JSON.stringify(allRecords, null, 2);
      setStatus("Read-only host view", "good");
    } catch (error) {
      if (generation === hostViewGeneration && hostMode) {
        const message =
          error instanceof WorldRequestTimeoutError
            ? `Host view timed out after ${Math.round(error.timeoutMs / 1000)}s. Refresh to try again.`
            : error instanceof Error
              ? error.message
              : "Host view unavailable";
        setStatus(message, "error");
      }
    } finally {
      hostViewButton.disabled = false;
    }
  };
  hostViewButton?.addEventListener("click", () => void refreshHostView());

  const connect = async () => {
    sessionJoined = false;
    const generation = ++connectGeneration;
    const token = capability.value.trim();
    if (!token) {
      setStatus("Create or paste a guest capability first", "error");
      return;
    }
    const world = selectedWorld();
    pendingRelease = null;
    if (connectOnceButton) connectOnceButton.disabled = true;
    setStatus("Verifying the current world release…");
    let release: VerifiedWorldRelease;
    try {
      release = await resolveCurrentWorldRelease(world, token);
    } catch (error) {
      if (generation !== connectGeneration) return;
      pendingRelease = null;
      connectConsent = null;
      if (connectOnceButton) connectOnceButton.disabled = true;
      connectNotice.hidden = false;
      const title = element<HTMLElement>(connectNotice, "#world-connect-notice-title");
      if (title) title.textContent = "World release could not be verified";
      const summary = element<HTMLElement>(connectNotice, "[data-world-release-summary]");
      if (summary) {
        summary.textContent = error instanceof Error ? error.message : "Release unavailable: verification failed";
      }
      element<HTMLElement>(connectNotice, "#world-connect-notice-title")?.focus();
      setStatus(error instanceof Error ? error.message : "Release unavailable", "error");
      return;
    }
    if (generation !== connectGeneration) return;
    if (
      connectConsent?.token !== token ||
      connectConsent.world !== world ||
      connectConsent.moduleHash !== release.moduleHash ||
      connectConsent.releaseIdentity !== release.releaseIdentity ||
      connectConsent.publisher !== release.publisher
    ) {
      connectConsent = null;
      pendingRelease = release;
      if (connectOnceButton) connectOnceButton.disabled = false;
      connectNotice.hidden = false;
      const title = element<HTMLElement>(connectNotice, "#world-connect-notice-title");
      if (title) title.textContent = "Review this verified release";
      const summary = element<HTMLElement>(connectNotice, "[data-world-release-summary]");
      if (summary) {
        const classes = release.messageSet.length ? release.messageSet.join(", ") : "no disclosing capabilities";
        const acceptedPublisher = sessionStorage.getItem(acceptedPublisherKey(world));
        const publisherState =
          acceptedPublisher === release.publisher
            ? "This publisher key was accepted in this tab."
            : acceptedPublisher
              ? "The publisher key changed; accept the new key before connecting."
              : "This tab has not accepted this publisher key.";
        if (connectOnceButton) {
          connectOnceButton.textContent =
            acceptedPublisher === release.publisher ? "Connect once" : "Accept publisher and connect once";
        }
        summary.textContent = `${publisherState} Publisher key: ${release.publisher}. Verified release ${release.moduleHash.slice(0, 12)}…; message set: ${classes}`;
      }
      element<HTMLElement>(connectNotice, "#world-connect-notice-title")?.focus();
      setStatus("Review the verified release before connecting");
      return;
    }
    pendingRelease = null;
    connectNotice.hidden = true;
    intentionalClose = false;
    // #10927: joining a world other than the one the accumulated
    // snapshot belongs to restores that world's stored snapshot first
    // (which also seeds the resume cursor sent as `after` on open).
    if (offlineWorld !== selectedWorld()) restoreOfflineSnapshot(selectedWorld());
    if (notificationResyncPending) {
      notificationResyncPending = false;
      cursor = 0;
      dropResumeUnit();
      const url = new URL(location.href);
      url.searchParams.delete("client-notify");
      history.replaceState(null, "", url);
    }
    // A new connection owns no records fetch: one left pending by a
    // previous connection can never complete and must not coalesce
    // (block) this connection's first fetch.
    recordsPending = false;
    recordsRefetch = false;
    // A fetch on the previous socket cannot complete after this join.
    documentsPending = false;
    documentsPages = 0;
    documentPending = false;
    // The resume unit (surface, revision, token) deliberately survives
    // a reconnect: the join below offers the token, and the host
    // answers with a catch-up patch against exactly this surface — or
    // a full view when the token misses, which replaces the unit
    // wholesale. Clearing it here is what wasted the patch round-trip.
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    // #1461: every handler captures THIS connection's socket (`ws`) and
    // ignores events once it is no longer the current one. The handlers
    // used to read the shared mutable `socket`, so a retired socket's
    // async close event (dispatched after a rejoin had already replaced
    // it) scheduled a duplicate reconnect, and a stale socket's open
    // sent its join frame on the newer socket.
    const ws = new WebSocket(`${scheme}//${location.host}${worldSocketPath}`);
    ws.binaryType = "arraybuffer";
    socket = ws;
    setStatus("Connecting…");
    ws.addEventListener("open", () => {
      if (ws !== socket) return;
      noteWorldReconnectOpen(reconnectTelemetry);
      // #10927 slice 2: a restored offline cursor or disconnected socket
      // carries no proof of journal continuity, so request a fresh host
      // snapshot. Resume tokens are only offered on a continuous live page.
      const freshResnapshot = requiresFreshSnapshot;
      ws.send(
        JSON.stringify({
          type: "join",
          capability: token,
          expected_module_hash: release.moduleHash,
          expected_release_identity: release.releaseIdentity,
          after: freshResnapshot ? null : cursor || null,
          world: selectedWorld(),
          screen_patches: true,
          screen_msgpack: true,
          screen_compress: true,
          resume_token: !freshResnapshot && hasResumableScreen() ? resumeToken : undefined,
          device_input: {
            keys: 128,
            encoder: false,
            pointer: true,
            text_entry: "keyboard",
          },
        }),
      );
      // A fresh session needs its initial resize. A resumable
      // reconnect keeps the established viewport unless it changed.
      // Any request that forces a fresh snapshot resets the view base too.
      sendViewport(!hasResumableScreen() || requiresFreshSnapshot);
    });
    ws.addEventListener("message", (event) => {
      if (ws !== socket) return;
      if (event.data instanceof ArrayBuffer) receiveBinary(new Uint8Array(event.data));
      else receive(String(event.data));
    });
    ws.addEventListener("error", () => {
      if (ws !== socket) return;
      sessionJoined = false;
      invalidateWorkingSetPlan("Connection failed; join again to refresh working-set readiness.");
      renderSavedOfflineWorkingSet(selectedWorld());
      renderParticipants(offlineSnapshot?.participants ?? [], true);
      setStatus("World connection failed", "error");
    });
    ws.addEventListener("close", (event) => {
      if (ws !== socket) return;
      socket = null;
      sessionJoined = false;
      // This connection's records fetch, if any, can never complete.
      recordsPending = false;
      recordsRefetch = false;
      documentsPending = false;
      documentsPages = 0;
      documentPending = false;
      invalidateWorkingSetPlan("Disconnected. Join again to refresh authorization and local availability.");
      renderSavedOfflineWorkingSet(selectedWorld());
      renderParticipants(offlineSnapshot?.participants ?? [], true);
      if (intentionalClose) return;
      // The server may have restarted or rebuilt its journal while this
      // socket was down. Without a durable history identity, the next
      // connection must re-snapshot instead of replaying from this cursor.
      requiresFreshSnapshot = true;
      setStatus("Disconnected; retrying…", "error");
      const wait = recordWorldReconnect(reconnectTelemetry, {
        code: typeof event.code === "number" ? event.code : null,
        reason: typeof event.reason === "string" ? event.reason : "",
      });
      console.info(
        `[world] reconnect attempt ${reconnectTelemetry.attempts} in ${wait}ms ` +
          `(close code ${reconnectTelemetry.lastCloseCode ?? "unknown"}${reconnectTelemetry.lastCloseReason ? `: ${reconnectTelemetry.lastCloseReason}` : ""})`,
      );
      window.setTimeout(() => {
        if (!intentionalClose && socket === null && capability.value.trim()) void connect();
      }, wait);
    });
  };

  connectOnceButton?.addEventListener("click", () => {
    if (!pendingRelease) return;
    const world = selectedWorld();
    sessionStorage.setItem(acceptedPublisherKey(world), pendingRelease.publisher);
    connectConsent = {
      token: capability.value.trim(),
      world,
      moduleHash: pendingRelease.moduleHash,
      releaseIdentity: pendingRelease.releaseIdentity,
      publisher: pendingRelease.publisher,
    };
    void connect();
  });
  declineConnectButton?.addEventListener("click", () => {
    pendingRelease = null;
    connectConsent = null;
    if (connectOnceButton) connectOnceButton.disabled = true;
    connectNotice.hidden = true;
    setStatus("Not connected", "idle");
  });

  inviteButton?.addEventListener("click", async () => {
    if (!admin || !inviteButton) return;
    const secret = admin.value;
    if (!secret) {
      setStatus("Enter the world admin token to create an invite", "error");
      return;
    }
    inviteButton.disabled = true;
    try {
      const response = await fetchWorldRequest(fetch, "/api/world/invite", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-world-admin-token": secret,
        },
        body: JSON.stringify({ display_name: name.value || "guest", world: selectedWorld() }),
      });
      if (!response.ok) {
        throw new Error(response.status === 401 ? "Admin token refused" : `Invite failed (${response.status})`);
      }
      // Validate at the fetch boundary (#7833): a malformed 200 must
      // never reach showCapability, which persists the capability to
      // sessionStorage.
      const result = parseWorldInviteResponse(await response.json());
      showCapability(result.capability);
      admin.value = "";
      setStatus("Invite created. Copy it or join this browser.", "good");
      appendLine(log, `Invite created for ${result.display_name ?? (name.value || "guest")}`);
    } catch (error) {
      const message =
        error instanceof WorldRequestTimeoutError
          ? `Invite request timed out after ${Math.round(error.timeoutMs / 1000)}s. Check before retrying.`
          : error instanceof Error
            ? error.message
            : "Invite failed";
      setStatus(message, "error");
    } finally {
      inviteButton.disabled = false;
    }
  });

  installButton?.addEventListener("click", () => {
    if (!admin || !installButton || !moduleInput || !moduleSeed) return;
    const secret = admin.value;
    const file = moduleInput.files?.[0];
    if (!secret) {
      setStatus("Enter the world admin token to install a module", "error");
      return;
    }
    if (!file) {
      setStatus("Choose a compiled .wasm module first", "error");
      return;
    }
    if (file.size === 0 || file.size > 16 * 1024 * 1024) {
      setStatus("Wasm module must be between 1 byte and 16 MiB", "error");
      return;
    }
    const seed = parseWorldSeed(moduleSeed.value);
    if (seed === null) {
      setStatus("Seed must be a non-negative safe integer", "error");
      return;
    }
    installButton.disabled = true;
    setStatus(`Uploading ${file.name} (${file.size} bytes)…`);
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    const upload = new WebSocket(`${scheme}//${location.host}${worldSocketPath}`);
    let uploadStarted = false;
    upload.addEventListener("open", () => {
      upload.send(
        JSON.stringify({
          type: "install_begin",
          admin_token: secret,
          total_bytes: file.size,
          // The host computes the canonical Iroh BLAKE3 hash and returns it.
          module_hash: null,
          seed,
          world: selectedWorld(),
        }),
      );
    });
    upload.addEventListener("message", async (message) => {
      let parsed: unknown;
      try {
        parsed = JSON.parse(String(message.data)) as unknown;
      } catch {
        setStatus("Host returned an invalid upload response", "error");
        upload.close();
        return;
      }
      if (!isRecord(parsed) || typeof parsed.type !== "string") {
        setStatus("Host returned an invalid upload response", "error");
        upload.close();
        return;
      }
      const frame = parsed as WorldFrame;
      if (
        (frame.type === "error" && hasNonStringField(parsed, ["message"])) ||
        (frame.type === "module_installed" && hasNonStringField(parsed, ["module_hash"]))
      ) {
        setStatus("Host returned an invalid upload response", "error");
        upload.close();
        return;
      }
      if (frame.type === "error") {
        setStatus(frame.message ?? "Module install failed", "error");
        upload.close();
        return;
      }
      if (frame.type === "upload_ready" && !uploadStarted) {
        uploadStarted = true;
        const chunkBytes = frame.chunk_bytes;
        if (
          typeof chunkBytes !== "number" ||
          !Number.isInteger(chunkBytes) ||
          chunkBytes < 1 ||
          chunkBytes > 6 * 1024
        ) {
          setStatus("Host returned an invalid module chunk size", "error");
          upload.close();
          return;
        }
        try {
          for (let offset = 0; offset < file.size; offset += chunkBytes) {
            while (upload.bufferedAmount > 256 * 1024) {
              await new Promise((resolve) => setTimeout(resolve, 10));
            }
            if (upload.readyState !== WebSocket.OPEN) throw new Error("upload connection closed");
            const bytes = new Uint8Array(await file.slice(offset, offset + chunkBytes).arrayBuffer());
            const dataHex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
            upload.send(JSON.stringify({ type: "install_chunk", offset, data_hex: dataHex }));
          }
          upload.send(JSON.stringify({ type: "install_end" }));
          setStatus("Module received; host is validating and activating it…");
        } catch (error) {
          setStatus(error instanceof Error ? error.message : "Module upload failed", "error");
          upload.close();
        }
        return;
      }
      if (frame.type === "module_installed") {
        setStatus(`World program installed: ${frame.module_hash ?? "ok"}`, "good");
        appendLine(log, `program installed ${frame.module_hash ?? ""}`);
        admin.value = "";
        upload.close();
      }
    });
    upload.addEventListener("error", () => setStatus("Module upload connection failed", "error"));
    upload.addEventListener("close", () => {
      installButton.disabled = false;
    });
  });

  compileButton?.addEventListener("click", async () => {
    if (!admin || !compileButton || !sourceInput || !moduleSeed) return;
    const secret = admin.value;
    const selected = Array.from(sourceInput.files ?? []);
    if (!secret) {
      setStatus("Enter the world admin token to compile Roc sources", "error");
      return;
    }
    if (selected.length === 0) {
      setStatus("Choose a .roc source set with main.roc first", "error");
      return;
    }
    if (selected.length > 8) {
      setStatus("A compile request can contain at most 8 files", "error");
      return;
    }
    const ordered = [...selected].sort((a, b) =>
      a.name === "main.roc" ? -1 : b.name === "main.roc" ? 1 : a.name.localeCompare(b.name),
    );
    if (ordered[0]?.name !== "main.roc") {
      setStatus("Select main.roc; it must be the first compile file", "error");
      return;
    }
    const files: Array<{ name: string; content: string }> = [];
    let totalBytes = 0;
    const names = new Set<string>();
    for (const file of ordered) {
      if (!/^(?!\.)[A-Za-z0-9._-]{1,60}\.roc$/.test(file.name)) {
        setStatus(`${file.name} is not a safe .roc filename`, "error");
        return;
      }
      if (names.has(file.name)) {
        setStatus(`The source set contains more than one ${file.name}`, "error");
        return;
      }
      names.add(file.name);
      if (file.size > 128 * 1024) {
        setStatus(`${file.name} exceeds 128 KiB`, "error");
        return;
      }
      totalBytes += file.size;
      if (totalBytes > 256 * 1024) {
        setStatus("Roc sources exceed the 256 KiB total limit", "error");
        return;
      }
      files.push({ name: file.name, content: await file.text() });
    }
    const seed = parseWorldSeed(moduleSeed.value);
    if (seed === null) {
      setStatus("Seed must be a non-negative safe integer", "error");
      return;
    }
    compileButton.disabled = true;
    setStatus(`Reading ${files.length} Roc source file${files.length === 1 ? "" : "s"} (${totalBytes} bytes)…`);
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    const compiler = new WebSocket(`${scheme}//${location.host}${worldSocketPath}`);
    compiler.addEventListener("open", () => {
      setStatus("Sources sent; compiling and installing on the host…");
      compiler.send(
        JSON.stringify({
          type: "compile",
          admin_token: secret,
          files,
          seed,
          native: false,
          world: selectedWorld(),
        }),
      );
    });
    compiler.addEventListener("message", (message) => {
      let parsed: unknown;
      try {
        parsed = JSON.parse(String(message.data)) as unknown;
      } catch {
        setStatus("Host returned an invalid compile response", "error");
        compiler.close();
        return;
      }
      if (!isRecord(parsed) || typeof parsed.type !== "string") {
        setStatus("Host returned an invalid compile response", "error");
        compiler.close();
        return;
      }
      const frame = parsed as WorldFrame;
      if (
        (frame.type === "error" && hasNonStringField(parsed, ["message"])) ||
        (frame.type === "compiled" && hasNonStringField(parsed, ["module_hash", "diagnostics"]))
      ) {
        setStatus("Host returned an invalid compile response", "error");
        compiler.close();
        return;
      }
      if (frame.type === "error") {
        setStatus(frame.message ?? "Roc compilation failed", "error");
        appendLine(log, `compile error: ${frame.message ?? "Roc compilation failed"}`);
        compiler.close();
      } else if (frame.type === "compiled") {
        setStatus(`Roc program installed: ${frame.module_hash ?? "ok"}`, "good");
        appendLine(log, `Roc program installed ${frame.module_hash ?? ""}`);
        if (frame.diagnostics) appendLine(log, frame.diagnostics);
        admin.value = "";
        compiler.close();
      }
    });
    compiler.addEventListener("error", () => setStatus("Roc compile connection failed", "error"));
    compiler.addEventListener("close", () => {
      compileButton.disabled = false;
    });
  });

  // `freshChoice` is true for a button press: a new user initiated
  // connection asks for the capability notice again. A notification
  // resync (#10930) is a reconnect within the same live session, so it
  // reuses that session's one-time choice for the same capability and
  // world; connect() still holds at the notice when there is none.
  const rejoin = (freshChoice: boolean) => {
    sessionJoined = false;
    invalidateWorkingSetPlan("Joining a world is required to refresh working-set readiness.");
    hostViewGeneration += 1;
    hostMode = false;
    chatForm.hidden = false;
    inputForm.hidden = false;
    view.tabIndex = 0;
    if (socket) {
      // #1461: retire the old socket BEFORE closing it - clear the
      // current-socket reference first, so when its close event fires
      // (asynchronously, after this handler finishes) the identity
      // guard in connect() treats it as stale: no reconnect, no status
      // overwrite. The old code set `socket.onclose = null`, which was
      // a no-op (connect() registers with addEventListener, never
      // onclose), and reset intentionalClose in the same task, before
      // the async close event could ever observe it.
      intentionalClose = true;
      const retired = socket;
      socket = null;
      retired.close();
    }
    intentionalClose = false;
    // A button press is a new user initiated connection. The previous
    // one-time choice only covers its own live session and reconnects.
    if (freshChoice) connectConsent = null;
    void connect();
  };
  joinButton.addEventListener("click", () => rejoin(true));

  // #10930: the service worker forwards a notification click as a
  // hint-only message. Sequence numbers do not prove journal identity:
  // even a hint at the current head may follow a restore/rewrite. Always
  // discard the resume base and ask the host for a fresh snapshot; the
  // normal snapshot + records + view frames rebuild the projection and
  // rendered view. The notification carries no world data.
  navigator.serviceWorker?.addEventListener("message", (event: MessageEvent<unknown>) => {
    const hint = event.data;
    if (!isRecord(hint) || hint.type !== "client.notify") return;
    if (
      hint.head !== undefined &&
      hint.head !== null &&
      (!Number.isSafeInteger(hint.head) || (hint.head as number) < 0)
    ) {
      return;
    }
    cursor = 0;
    dropResumeUnit();
    notificationResyncPending = true;
    rejoin(false);
  });

  chatForm.addEventListener("submit", (event) => {
    event.preventDefault();
    if (hostMode) {
      setStatus("Host view is read-only", "error");
      return;
    }
    const text = chatInput.value.trim();
    if (!text) return;
    if (!sessionJoined || socket?.readyState !== WebSocket.OPEN) {
      setStatus("Join the world before chatting", "error");
      return;
    }
    socket.send(JSON.stringify({ type: "chat", text }));
    chatInput.value = "";
  });

  inputForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = gameInput.value.trim();
    if (!text) return;
    if (!sendInputBytes(new TextEncoder().encode(text))) return;
    gameInput.value = "";
  });

  copyButton.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(capability.value);
      setStatus("Capability copied", "good");
    } catch {
      capability.select();
      document.execCommand("copy");
      setStatus("Capability selected for copying", "good");
    }
  });

  // #10927: read the world offline from the snapshot store before
  // any connection exists; a stored capability auto-joins on top of
  // the restored state and resumes from the stored sequence.
  restoreOfflineSnapshot(selectedWorld());
  if (capability.value) void connect();
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", initWorld, { once: true });
} else {
  initWorld();
}
