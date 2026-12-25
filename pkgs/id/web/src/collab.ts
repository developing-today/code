/**
 * Collaborative editing connection using WebSockets.
 * Implements the client side of prosemirror-collab's authority model.
 *
 * Wire Protocol (MessagePack arrays):
 * - [0, version, doc, mode] - Init: server sends initial state and content mode
 * - [1, version, steps, clientID] - Steps: client sends changes
 * - [2, steps, clientIDs] - Update: server broadcasts changes
 * - [3, version] - Ack: server confirms steps applied
 * - [4, clientID, head, anchor, name?, idleSecs?] - Cursor position
 * - [5, error] - Error message
 * - [6, clientID] - Cursor removed (client disconnected)
 * - [7, hash, name] - NewVersion: document saved, new content hash
 *
 * Content Modes:
 * - "rich" - ProseMirror JSON files, full editor
 * - "markdown" - Markdown files, full editor (server converts)
 * - "plain" - Plain text files, full editor
 * - "raw" - Code/config files, minimal editor (no toolbar)
 * - "media" - Media files, displayed natively
 * - "binary" - Binary files, not editable
 *
 * The idleSecs field is only sent when the server sends existing cursors
 * to a newly connected client, indicating how long the cursor has been idle.
 *
 * Additionally, the server sends empty text messages periodically
 * (instead of WebSocket Ping frames) to trigger cursor decoration refresh.
 * Client responds with empty text as pong.
 *
 * Connection State Management:
 * - On WebSocket open: calls setConnectionState('connected')
 * - On WebSocket close: calls setConnectionState('disconnected')
 * - On Init message: calls onInitReceived() to start stale cursor cleanup
 *
 * See cursors.ts for cursor state management and reconnect behavior.
 */

import { Packr, Unpackr } from "msgpackr";
import { getVersion, receiveTransaction } from "prosemirror-collab";
import { Node } from "prosemirror-model";
import { Step } from "prosemirror-transform";
import { markCursorFresh, onInitReceived, removeCursor, setConnectionState, updateCursor } from "./cursors";
import { type ContentMode, type EditorInstance, getSchema, getSendableSteps, initEditor } from "./editor";
import { recordRecentlyOpened } from "./home";
import { closeImageBrowser } from "./image-browser";
import { MAX_STEPS_MESSAGE_BYTES, MAX_STEPS_PER_MESSAGE, stepWireSize } from "./collab-step-budget";

export { planStepBatch, type StepBatchPlan } from "./collab-step-budget";

export { MAX_STEPS_MESSAGE_BYTES, MAX_STEPS_PER_MESSAGE, stepWireSize } from "./collab-step-budget";

// Message type tags
const MSG = {
  INIT: 0,
  STEPS: 1,
  UPDATE: 2,
  ACK: 3,
  CURSOR: 4,
  ERROR: 5,
  CURSOR_REMOVE: 6,
  NEW_VERSION: 7,
  AUTH: 8,
  AUTH_OK: 9,
} as const;

/** The ContentMode values an INIT frame may name (#7859). The mode
 * field is shape-trusted wire data until validated here: adopting a
 * non-string or unknown mode verbatim corrupts the session, and a
 * falsy mode coerced to "raw" opens a rich doc in the raw schema as
 * an empty editor. */
export const CONTENT_MODES: readonly ContentMode[] = ["rich", "markdown", "plain", "raw", "media", "binary"];

export function isContentMode(value: unknown): value is ContentMode {
  return typeof value === "string" && (CONTENT_MODES as readonly string[]).includes(value);
}

function toArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy.buffer;
}

// MessagePack encoder/decoder configured for array format
const packr = new Packr({ useRecords: false, structuredClone: true });
const unpackr = new Unpackr({ useRecords: false, structuredClone: true });

/** The next batch of pending steps to send: at most MAX_STEPS_PER_MESSAGE
 * steps and at most MAX_STEPS_MESSAGE_BYTES of encoded steps, in order.
 * Remaining steps stay unconfirmed and are sent by later flushes.
 * Returns an empty batch when the FIRST pending step alone exceeds the
 * byte budget: such a step can never be sent within the server cap, and
 * splitting it into several wire steps would corrupt prosemirror-collab's
 * count-based confirmation (the server echoes applied steps and the
 * plugin confirms that many unconfirmed steps). Withholding it keeps the
 * edit in the local document instead of having the server reject the
 * message and the reconnect path re-initialize the editor from server
 * state, silently discarding the edit. */
export function stepBatch<T>(steps: readonly T[], sizeOf: (step: T) => number = () => 0): T[] {
  const batch: T[] = [];
  let bytes = 0;
  for (const step of steps) {
    if (batch.length >= MAX_STEPS_PER_MESSAGE) break;
    const size = sizeOf(step);
    if (batch.length > 0 && bytes + size > MAX_STEPS_MESSAGE_BYTES) break;
    if (batch.length === 0 && size > MAX_STEPS_MESSAGE_BYTES) break;
    batch.push(step);
    bytes += size;
  }
  return batch;
}

/**
 * Explicit conflict state for unmergeable divergence (#26263).
 *
 * Before this, a divergent reconnect silently overwrote the local
 * document: the Init handler destroyed the editor and re-initialized
 * it from server state, discarding every unconfirmed local step with
 * no trace. Now divergence freezes the local copy as a named conflict
 * draft, keeps both versions, and live sync stays frozen until the
 * user picks a resolution — only then may sync resume.
 */
export type CollabConflictResolution = "mine" | "theirs" | "manual";

export interface CollabConflictState {
  status: "conflict";
  docId: string;
  /** Name the frozen local copy is kept under. */
  draftName: string;
  localDoc: unknown;
  remoteDoc: unknown;
  localVersion: number;
  remoteVersion: number;
}

/** Deterministic conflict-draft name: `<file> (conflict v<remoteVersion>)`. */
export function conflictDraftName(name: string | undefined, docId: string, remoteVersion: number): string {
  return `${name ?? docId} (conflict v${remoteVersion})`;
}

export function createCollabConflict(args: {
  docId: string;
  name?: string;
  localDoc: unknown;
  remoteDoc: unknown;
  localVersion: number;
  remoteVersion: number;
}): CollabConflictState {
  return {
    status: "conflict",
    docId: args.docId,
    draftName: conflictDraftName(args.name, args.docId, args.remoteVersion),
    localDoc: args.localDoc,
    remoteDoc: args.remoteDoc,
    localVersion: args.localVersion,
    remoteVersion: args.remoteVersion,
  };
}

/**
 * Resolve a conflict. Returns the document that becomes the synced
 * state and `resumeSync: true` — sync may only resume after this.
 * "manual" requires the merged document the user produced.
 */
export function resolveCollabConflict(
  conflict: CollabConflictState,
  choice: CollabConflictResolution,
  manualDoc?: unknown,
): { status: "resolved"; doc: unknown; version: number; resumeSync: true } {
  switch (choice) {
    case "mine":
      return { status: "resolved", doc: conflict.localDoc, version: conflict.remoteVersion, resumeSync: true };
    case "theirs":
      return { status: "resolved", doc: conflict.remoteDoc, version: conflict.remoteVersion, resumeSync: true };
    case "manual":
      if (manualDoc === undefined) throw new Error("manual conflict resolution requires the merged document");
      return { status: "resolved", doc: manualDoc, version: conflict.remoteVersion, resumeSync: true };
  }
}

export interface CollabConnection {
  ws: WebSocket;
  docId: string;
  disconnect: () => void;
  editor: EditorInstance | null;
  mode: ContentMode | null;
  /** Non-null while a divergence is frozen awaiting resolution (#26263). */
  conflict: CollabConflictState | null;
  /** Resolve the frozen conflict; returns the synced document, or null when no conflict is open. */
  resolveConflict: (choice: CollabConflictResolution, manualDoc?: unknown) => unknown;
}

export type StatusCallback = (status: "connecting" | "connected" | "disconnected" | "error") => void;

/**
 * Initialize a collaborative editing connection.
 * This connects to the WebSocket first, receives the server version and document,
 * then initializes the ProseMirror editor with the server's state.
 *
 * @param wsUrl - WebSocket URL for the collab server
 * @param container - The DOM container for the editor
 * @param docId - Document identifier
 * @param filename - Optional filename for content mode detection
 * @param token - Optional identity token for client persistence
 * @param onTokenRefresh - Callback when server sends a refreshed token via AUTH_OK
 * @param onStatus - Callback for status changes
 * @param onEditorReady - Callback when editor is initialized
 * @returns The collab connection
 */
/**
 * Build the collab WebSocket URL for a document (#2830). The docId goes
 * into a single path segment, so it must be percent-encoded: a raw `/`
 * breaks the single-segment route, a raw `#`/`?` truncates the URL
 * (losing the query string), and a raw `%20` in a name is decoded by
 * the server into a *different* file. The axum route percent-decodes
 * the segment, so encoding here round-trips to the exact filename.
 */
export function buildCollabWsUrl(wsProtocol: string, host: string, docId: string): string {
  return `${wsProtocol}//${host}/ws/collab/${encodeURIComponent(docId)}`;
}

export function initCollab(
  wsUrl: string,
  container: HTMLElement,
  docId: string,
  filename?: string,
  token?: string | null,
  onTokenRefresh?: (token: string) => void,
  onStatus?: StatusCallback,
  onEditorReady?: (editor: EditorInstance) => void,
  onNewVersion?: (hash: string, name: string) => void,
  onConflict?: (conflict: CollabConflictState) => void,
): CollabConnection {
  // Build query parameters for the WebSocket URL (no token — sent as first message)
  const params = new URLSearchParams();
  if (filename) params.set("filename", filename);
  const queryStr = params.toString();
  const finalWsUrl = queryStr ? `${wsUrl}?${queryStr}` : wsUrl;

  // Single mutable source of truth for the identity token (#1463). The
  // AUTH_OK handler overwrites this when the server refreshes the token,
  // and every (re)connect sends this value. Sending the init-time `token`
  // parameter instead would re-send the original token on every reconnect,
  // so the refresh would never reach the socket that needs it.
  let currentToken: string | null = token ?? null;

  let reconnectAttempts = 0;
  // Consecutive Update frames whose well-shaped steps failed to apply,
  // counted across reconnects (#1618). A successful Init resets
  // reconnectAttempts, so a step the server stored but this client
  // cannot apply would otherwise loop forever: Init, catch-up fails,
  // reconnect, Init again. Only a successful apply resets this count.
  let applyFailureStreak = 0;
  const MAX_APPLY_FAILURES = 3;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  const sendQueue: Uint8Array[] = [];
  let connected = false;
  let editorInstance: EditorInstance | null = null;
  let documentMode: ContentMode | null = null;
  // Mutable reference to the current WebSocket — updated on reconnect
  let currentWs: WebSocket | null = null;
  // Flag to track client-initiated disconnects. Calling ws.close(1000) doesn't
  // guarantee onclose fires with code 1000 — the close handshake can fail/timeout,
  // causing the browser to fire onclose with code 1006 instead. This flag ensures
  // we don't spuriously reconnect after an intentional disconnect.
  let intentionalClose = false;
  // App-level connection timeout — if the WS doesn't reach OPEN within this
  // many ms, we close it and schedule reconnect directly.
  // Browsers default to ~20s TCP timeout which is far too slow for UX.
  let connectTimer: ReturnType<typeof setTimeout> | null = null;
  const CONNECT_TIMEOUT_MS = 2000;

  // Track our clientID (set when editor initializes)
  let myClientID: number | null = null;

  // A Steps batch has been sent and its confirmation — the broadcast
  // Update echoing the steps back — has not been applied yet. While a
  // batch is in flight, prosemirror-collab's sendableSteps keeps
  // returning it (it reports every unconfirmed step), so sending on
  // the next editor:change would submit the same steps at the same
  // base version a second time: the server accepts the first copy and
  // rejects the resend with "Version mismatch", and the error path
  // tears the session down for a resync, discarding unconfirmed edits
  // and churning the save flow (#15146). The Update handler flushes
  // the next batch when the in-flight one confirms, so waiting loses
  // nothing. Cleared on Update, on Init (fresh session), and on the
  // resync error path.
  let stepsInFlight = false;

  // Explicit conflict state (#26263): non-null while a divergent
  // reconnect is frozen awaiting a pick-mine / pick-theirs /
  // merge-manually resolution. While set, handleEditorChange sends
  // nothing (sync is frozen) but the editor stays alive, so no local
  // keystroke is lost; the Init that diverged is kept here so a
  // "theirs"/"manual" resolution can adopt it.
  let conflictState: CollabConflictState | null = null;
  let conflictMode: ContentMode = "raw";

  const updateStatus = (status: "connecting" | "connected" | "disconnected" | "error"): void => {
    if (onStatus) onStatus(status);
  };

  // The server caps WebSocket messages at MAX_FRAME_BYTES (1 MiB;
  // pkgs/id/src/frames.rs, applied as max_message_size in
  // pkgs/id/src/web/collab.rs) and exceeding it closes the socket.
  // On reconnect the INIT handler rebuilds the editor from server
  // state, so one oversized STEPS message (e.g. a >1 MiB paste)
  // would silently discard every unconfirmed local edit. Never send
  // an over-cap message: dropping it keeps the socket — and the
  // local document — alive, and the error status says why sync is
  // stuck. Splitting oversized step batches is tracked separately.
  const MAX_MESSAGE_BYTES = 1024 * 1024;

  // Encode and send a message (always uses currentWs)
  const send = (msgType: number, ...fields: unknown[]): void => {
    const data = packr.pack([msgType, ...fields]);
    if (data.byteLength > MAX_MESSAGE_BYTES) {
      console.error(
        `[collab] not sending oversized message (type ${msgType}, ${data.byteLength} bytes > ${MAX_MESSAGE_BYTES} cap); local changes are preserved but cannot sync until they are smaller`,
      );
      updateStatus("error");
      return;
    }
    if (connected && currentWs && currentWs.readyState === WebSocket.OPEN) {
      currentWs.send(toArrayBuffer(data));
    } else {
      sendQueue.push(data);
    }
  };

  const flushQueue = (): void => {
    while (sendQueue.length > 0 && currentWs && currentWs.readyState === WebSocket.OPEN) {
      const data = sendQueue.shift();
      if (data && currentWs) {
        currentWs.send(toArrayBuffer(data));
      }
    }
  };

  const scheduleReconnect = (): void => {
    if (reconnectAttempts >= 10) {
      console.error("[collab] Max reconnection attempts reached");
      updateStatus("error");
      return;
    }

    // Exponential backoff with jitter: base * 2^attempt + random jitter
    // Fast initial retries (250ms) for localhost/LAN; caps at 5s for WAN.
    // Combined with 2s connect timeout: worst-case cycle ≈ 2.25–7s per attempt.
    const baseDelay = Math.min(250 * 2 ** reconnectAttempts, 5000);
    const jitter = Math.random() * Math.min(250, baseDelay * 0.2);
    const delay = baseDelay + jitter;
    reconnectAttempts++;

    console.log(`[collab] Reconnecting in ${Math.round(delay)}ms (attempt ${reconnectAttempts}/10)`);
    updateStatus("connecting");
    reconnectTimer = setTimeout(() => {
      const newWs = new WebSocket(finalWsUrl);
      newWs.binaryType = "arraybuffer";
      // Update the mutable reference so send()/disconnect() use the new socket
      currentWs = newWs;
      setupWebSocket(newWs);
    }, delay);
  };

  // Send cursor position to server: [4, clientID, head, anchor, name?, idleSecs?]
  // Note: client never sends idleSecs, only server sends it on initial load
  // Name is always null from client — the server fills it in from the identity
  // store before broadcasting to other clients.
  const sendCursor = (head: number, anchor: number): void => {
    if (myClientID === null) return;
    send(MSG.CURSOR, myClientID, head, anchor, null);
  };

  // Listen for editor changes and send steps: [1, version, steps, clientID]
  const handleEditorChange = (): void => {
    if (!editorInstance) return;
    if (conflictState) {
      // Sync is frozen until the conflict is resolved (#26263). The
      // edit stays in the local document (and in the frozen draft).
      conflictState = { ...conflictState, localDoc: editorInstance.view.state.doc.toJSON() };
      return;
    }
    if (stepsInFlight) {
      // The pending steps are already with the server; the Update
      // handler re-invokes this once they confirm (#15146).
      return;
    }

    console.log("[collab] handleEditorChange triggered");
    const sendable = getSendableSteps(editorInstance.view);
    console.log("[collab] sendable:", sendable);
    if (sendable) {
      const batch = stepBatch(sendable.steps, stepWireSize);
      if (batch.length === 0) {
        // The head pending step alone exceeds the wire budget (e.g. a
        // >1 MiB paste represented as a single replace step). Do not send
        // it: the server would refuse the message and the reconnect path
        // would discard the edit. It stays in the local document,
        // unconfirmed; surface the wedge instead of losing content.
        console.error(
          "[collab] Pending step exceeds the",
          MAX_STEPS_MESSAGE_BYTES,
          "byte message budget and cannot be synced; edit kept locally only.",
        );
        // The console line alone leaves the wedge invisible in the UI: sync
        // has silently stopped for this document while the local document
        // keeps the edit. Surface it through the status callback too.
        updateStatus("error");
        return;
      }
      console.log("[collab] Sending", batch.length, "of", sendable.steps.length, "steps, version:", sendable.version);
      stepsInFlight = true;
      send(MSG.STEPS, sendable.version, batch, sendable.clientID);
    }
  };

  const handleMessage = (data: ArrayBuffer): void => {
    let frame: unknown;
    try {
      frame = unpackr.unpack(new Uint8Array(data));
    } catch (err) {
      console.error("[collab] Failed to decode MessagePack message:", err);
      return;
    }
    if (!Array.isArray(frame)) {
      console.error("[collab] Dropping malformed MessagePack frame: expected an array");
      return;
    }
    const msg = frame as unknown[];
    const msgType = msg[0];
    if (typeof msgType !== "number" || !Number.isInteger(msgType)) {
      console.error("[collab] Dropping malformed MessagePack frame: invalid message type");
      return;
    }
    console.log("[collab] handleMessage msgType:", msgType);

    switch (msgType) {
      case MSG.INIT: {
        // [0, version, doc, mode]
        const version = msg[1];
        const doc = msg[2];
        const docRecord =
          doc !== null && typeof doc === "object" && !Array.isArray(doc) ? (doc as Record<string, unknown>) : null;
        if (typeof version !== "number" || !Number.isSafeInteger(version) || version < 0) {
          console.error("[collab] Dropping malformed Init message: invalid version");
          return;
        }
        if (
          !docRecord ||
          docRecord.type !== "doc" ||
          (docRecord.content !== undefined && !Array.isArray(docRecord.content))
        ) {
          console.error("[collab] Dropping malformed Init message: invalid document");
          return;
        }
        // #7859: the mode field is validated like version/doc above -
        // an absent mode keeps the "raw" default, but a present mode
        // that is not a known ContentMode drops the frame instead of
        // being adopted verbatim or coerced.
        const rawMode = msg[3];
        if (rawMode !== undefined && !isContentMode(rawMode)) {
          console.error("[collab] Dropping malformed Init message: invalid mode");
          return;
        }
        const mode: ContentMode = rawMode ?? "raw";
        // Validate the doc content entries against the mode schema (#7884):
        // the top-level checks above cannot see a bad entry (unknown node or
        // mark type, non-string text, non-object entry), and initEditor would
        // silently replace the whole document with an empty one when
        // Node.fromJSON throws on it. A doc the schema cannot parse is
        // rejected here, at the frame boundary, instead.
        try {
          Node.fromJSON(getSchema(mode), docRecord);
        } catch (err) {
          console.error(
            "[collab] Dropping malformed Init message: document does not parse against the mode schema:",
            err,
          );
          return;
        }
        documentMode = mode;
        // Fresh session state: nothing from the previous editor can
        // still be awaiting confirmation (#15146).
        stepsInFlight = false;
        console.log("[collab] Received Init, version:", version, "mode:", mode);

        if (!editorInstance) {
          // First connection — initialize the editor from scratch
          console.log("[collab] Initializing editor with server version:", version, "mode:", mode);
          editorInstance = initEditor(container, docRecord, version, mode, sendCursor, filename);
          myClientID = editorInstance.clientID;
          // #26264: a validated Init is a real document open; feed the
          // home recents list (reconnects do not re-record).
          if (filename) recordRecentlyOpened(filename);
          console.log("[collab] Our clientID:", myClientID);

          // Set up event listener for editor changes
          container.addEventListener("editor:change", handleEditorChange);

          // Notify that editor is ready
          if (onEditorReady) {
            onEditorReady(editorInstance);
          }
        } else if (
          (() => {
            // Divergence check (#26263): unconfirmed local steps plus a
            // server document that differs from the local one is an
            // unmergeable divergence — prosemirror-collab cannot rebase
            // across a fresh Init. Freeze instead of overwriting.
            const pending = getSendableSteps(editorInstance.view);
            if (!pending) return false;
            const localDoc: unknown = editorInstance.view.state.doc.toJSON();
            if (JSON.stringify(localDoc) === JSON.stringify(docRecord)) return false;
            conflictState = createCollabConflict({
              docId,
              name: filename,
              localDoc,
              remoteDoc: docRecord,
              localVersion: getVersion(editorInstance.view.state),
              remoteVersion: version,
            });
            conflictMode = mode;
            stepsInFlight = false;
            console.error(
              `[collab] Divergent reconnect: local copy frozen as "${conflictState.draftName}"; resolve the conflict to resume sync`,
            );
            updateStatus("error");
            if (onConflict) onConflict(conflictState);
            return true;
          })()
        ) {
          // Conflict frozen: the local editor (and every unconfirmed
          // keystroke in it) stays exactly as it was; sync resumes
          // only via resolveConflict.
        } else {
          // Reconnect — destroy old editor and re-initialize with fresh server state.
          // The server sends a full Init with potentially different version/doc after
          // reconnect, so the ProseMirror collab plugin must be re-created to avoid
          // version mismatch errors.
          console.log("[collab] Reconnect: re-initializing editor, server version:", version);
          container.removeEventListener("editor:change", handleEditorChange);
          // The view is about to be destroyed; the image browser overlay
          // would outlive it on document.body (#1381).
          closeImageBrowser();
          editorInstance.view.destroy();

          editorInstance = initEditor(container, docRecord, version, mode, sendCursor, filename);
          myClientID = editorInstance.clientID;
          console.log("[collab] Reconnect: new clientID:", myClientID);

          container.addEventListener("editor:change", handleEditorChange);

          // Re-notify that editor is ready (re-enables save button etc.)
          if (onEditorReady) {
            onEditorReady(editorInstance);
          }
        }

        // Start reconnect cleanup timer (will remove stale cursors after 1s)
        // Must be called after editor is initialized
        onInitReceived(editorInstance.view);
        // A WebSocket opening is not enough to prove the collaboration
        // session recovered: the server may accept and immediately drop it
        // before sending Init. Reset only after the protocol is initialized.
        reconnectAttempts = 0;
        break;
      }

      case MSG.UPDATE: {
        // [2, steps, clientIDs]
        if (!editorInstance) {
          console.warn("[collab] Received update before editor initialized");
          break;
        }

        const steps = msg[1];
        const clientIDs = msg[2];

        // #7873: the frame is shape-checked at the boundary, like Init
        // (#2824). A malformed Update is dropped with the session
        // intact - it must not reach the step-apply path, whose catch
        // treats any throw as desync and tears the session down.
        if (!Array.isArray(steps) || !Array.isArray(clientIDs) || steps.length !== clientIDs.length) {
          console.error("[collab] Dropping malformed Update message: steps/clientIDs shape mismatch");
          break;
        }

        if (steps.length > 0) {
          console.log("[collab] Received update with", steps.length, "steps, clientIDs:", clientIDs);

          // Parse every step before applying any: a step that fails
          // Step.fromJSON is a shape error in the frame, so the whole
          // frame is dropped. Only a failure applying well-shaped
          // steps (below) is a genuine desync.
          const editorSchema = editorInstance.view.state.schema;
          let parsedSteps: Step[];
          try {
            parsedSteps = steps.map((s) => Step.fromJSON(editorSchema, s));
          } catch (err) {
            console.error("[collab] Dropping malformed Update message: unparseable step:", err);
            break;
          }

          try {
            // Pass ALL steps to receiveTransaction - it will:
            // 1. Recognize and confirm our own steps (matching our clientID)
            // 2. Apply remote steps from other clients
            // 3. Rebase any unconfirmed local steps over remote steps
            const tr = receiveTransaction(editorInstance.view.state, parsedSteps, clientIDs);
            editorInstance.view.dispatch(tr);
            // Whatever this Update confirmed, the in-flight batch's
            // steps are now part of the confirmed history (or were
            // rebased over remote steps): a new batch may go out.
            stepsInFlight = false;
            console.log("[collab] Applied transaction, new version:", getVersion(editorInstance.view.state));
            applyFailureStreak = 0;
            // If this update confirmed one of our batches and more steps are
            // still pending (an oversized transaction chunked by stepBatch),
            // send the next batch now - no new editor:change event fires for
            // a confirmation, so without this the remainder would stall
            // until the next local edit.
            handleEditorChange();
          } catch (err) {
            // Step application failed — editor state is desynchronized.
            // Trigger reconnect to get fresh Init + catch-up from server,
            // unless the same failure keeps coming back after fresh Inits
            // (#1618): then retrying cannot help, so stop and say so.
            applyFailureStreak++;
            stepsInFlight = false;
            connected = false;
            intentionalClose = true;
            if (currentWs) {
              currentWs.close(4001, "Step apply failure");
            }
            if (applyFailureStreak >= MAX_APPLY_FAILURES) {
              console.error(
                `[collab] Failed to apply steps ${applyFailureStreak} times in a row; not reconnecting:`,
                err,
              );
              updateStatus("error");
              break;
            }
            console.error("[collab] Failed to apply steps, reconnecting:", err);
            scheduleReconnect();
          }
        }
        break;
      }

      case MSG.CURSOR: {
        // [4, clientID, head, anchor, name?, idleSecs?]
        if (!editorInstance) break;

        const clientID = msg[1];
        const head = msg[2];
        const anchor = msg[3];
        const rawName = msg[4];
        const rawIdleSecs = msg[5];

        // #7873: validate at the boundary, like Init (#2824). An
        // unchecked Cursor frame was stored verbatim as a phantom
        // cursor whose non-numeric positions fed NaN into the
        // decoration/coords code. clientID is string | number in
        // the cursor state; head/anchor must be finite numbers;
        // name, when present, must be a string or null; idleSecs is
        // only meaningful as a finite number and is ignored otherwise.
        if (
          (typeof clientID !== "string" && typeof clientID !== "number") ||
          typeof head !== "number" ||
          !Number.isFinite(head) ||
          typeof anchor !== "number" ||
          !Number.isFinite(anchor) ||
          (rawName !== undefined && rawName !== null && typeof rawName !== "string")
        ) {
          console.error("[collab] Dropping malformed Cursor message: invalid cursor fields");
          break;
        }
        const name = rawName as string | null | undefined;
        const idleSecs = typeof rawIdleSecs === "number" && Number.isFinite(rawIdleSecs) ? rawIdleSecs : undefined;

        // Mark cursor as fresh for reconnect cleanup (including own cursor)
        markCursorFresh(editorInstance.view, clientID);

        // Note: We no longer filter out own cursor here - the cursor plugin
        // handles displaying own cursor with a distinct style (no tooltip)

        console.log(
          "[collab] Cursor update from",
          clientID,
          "at",
          head,
          idleSecs ? `(idle ${idleSecs}s)` : "",
          clientID === myClientID ? "(own)" : "",
        );
        updateCursor(editorInstance.view, clientID, head, anchor, name ?? undefined, idleSecs ?? undefined);
        break;
      }

      case MSG.ACK: {
        // [3, version]
        const version = msg[1] as number;
        console.log("[collab] Steps acknowledged, new version:", version);
        break;
      }

      case MSG.ERROR: {
        // [5, error]
        const error = msg[1] as string;
        console.error("[collab] Server error:", error);

        // Version mismatch and desync errors are recoverable via reconnect —
        // the server will send a fresh Init with the correct state
        if (typeof error === "string" && (error.includes("Version mismatch") || error.includes("desynchronized"))) {
          console.log("[collab] Recoverable error — scheduling reconnect to resync:", error);
          stepsInFlight = false;
          connected = false;
          intentionalClose = true;
          if (currentWs) {
            currentWs.close(4000, "Resync");
          }
          scheduleReconnect();
        } else {
          // The batch this error answers will never confirm; release
          // the in-flight latch so the next edit can resubmit the
          // still-unconfirmed steps instead of wedging sync (#15146).
          stepsInFlight = false;
          updateStatus("error");
        }
        break;
      }

      case MSG.CURSOR_REMOVE: {
        // [6, clientID]
        if (!editorInstance) break;

        const clientID = msg[1];

        // #7873: same boundary validation as Cursor - the clientID
        // keys the cursor map, so a non-string/number value can only
        // be a malformed frame.
        if (typeof clientID !== "string" && typeof clientID !== "number") {
          console.error("[collab] Dropping malformed CursorRemove message: invalid clientID");
          break;
        }

        // Don't remove our own cursor on disconnect notification
        if (clientID === myClientID) break;

        console.log("[collab] Cursor removed for client", clientID);
        removeCursor(editorInstance.view, clientID);
        break;
      }

      case MSG.NEW_VERSION: {
        // [7, hash, name] — document was saved, new content hash available
        const hash = msg[1];
        const name = msg[2];
        // #7854: validate at the boundary, like INIT (#2824) and
        // Cursor (#7873). A non-string hash flowed unchecked into
        // onNewVersion, whose callback writes it into dataset.hash —
        // an object became the literal "[object Object]" the next
        // save posts as the document hash.
        if (typeof hash !== "string" || typeof name !== "string") {
          console.error("[collab] Dropping malformed NewVersion message: hash and name must be strings");
          break;
        }
        console.log("[collab] NewVersion: hash=%s, name=%s", hash, name);
        if (onNewVersion) {
          onNewVersion(hash, name);
        }
        break;
      }

      case MSG.AUTH_OK: {
        // [9, client_id, name, token?] — server confirmed our identity
        const authClientId = msg[1] as string;
        const authName = msg[2] as string | null;
        const refreshedToken = msg[3] as string | null | undefined;
        console.log("[collab] Auth OK: client_id=%s, name=%s", authClientId, authName);
        // #7854: validate at the boundary, like INIT (#2824). A
        // refreshed token is adopted only when it is a non-empty
        // string: any other truthy value (a number, an object) was
        // adopted verbatim, persisted by the caller's saveIdentity
        // via String(value) — "[object Object]" over the valid
        // stored token — and re-sent on every reconnect. A malformed
        // refresh is logged and dropped, leaving the current token
        // and the stored identity untouched.
        if (
          refreshedToken !== undefined &&
          refreshedToken !== null &&
          (typeof refreshedToken !== "string" || refreshedToken === "")
        ) {
          console.error("[collab] Dropping malformed AuthOk message: refreshed token must be a non-empty string");
          break;
        }
        // Save the refreshed token so long-lived WS sessions stay fresh.
        // Write it back to currentToken first: reconnects authenticate with
        // currentToken, so the refreshed value must live here, not only in
        // the caller's onTokenRefresh callback (#1463).
        if (refreshedToken) {
          currentToken = refreshedToken;
          if (onTokenRefresh) {
            onTokenRefresh(refreshedToken);
          }
        }
        break;
      }

      default:
        console.warn("[collab] Unknown message type:", msgType);
    }
  };

  const setupWebSocket = (socket: WebSocket): void => {
    // Start a connection timeout — if the WS doesn't reach OPEN within
    // CONNECT_TIMEOUT_MS, abandon it and schedule reconnect directly.
    // Without this, browsers can hang in CONNECTING state for ~20s (Firefox)
    // waiting for their internal TCP timeout, which is terrible for UX.
    //
    // IMPORTANT: We detach all event handlers and schedule reconnect directly
    // instead of relying on onclose, because:
    // 1. socket.close() with no args uses code 1000, and our onclose handler
    //    skips reconnect for code 1000 (treats it as intentional/clean close)
    // 2. Firefox may not fire onclose at all when closing a CONNECTING socket
    if (connectTimer) clearTimeout(connectTimer);
    connectTimer = setTimeout(() => {
      connectTimer = null;
      if (socket.readyState === WebSocket.CONNECTING) {
        console.warn(`[collab] Connection timeout after ${CONNECT_TIMEOUT_MS}ms, aborting`);
        // Detach all handlers so if onopen/onclose eventually fire on the
        // dead socket, they don't interfere with the new connection
        socket.onopen = null;
        socket.onclose = null;
        socket.onerror = null;
        socket.onmessage = null;
        try {
          socket.close();
        } catch (_) {
          /* ignore — may throw if already garbage collected */
        }
        // Update state directly — don't rely on onclose
        connected = false;
        currentWs = null;
        if (editorInstance) {
          setConnectionState(editorInstance.view, "disconnected");
        }
        updateStatus("disconnected");
        scheduleReconnect();
      }
    }, CONNECT_TIMEOUT_MS);

    socket.onopen = (): void => {
      // Connection succeeded — cancel the timeout
      if (connectTimer) {
        clearTimeout(connectTimer);
        connectTimer = null;
      }
      console.log("[collab] Connected to", wsUrl);
      connected = true;
      updateStatus("connected");
      if (editorInstance) {
        setConnectionState(editorInstance.view, "connected");
      }
      // Send AUTH as the very first message (before flushing queued messages).
      // The server waits for this before sending INIT. Token is kept out of
      // the URL to avoid leaking in logs/Referer headers over HTTPS.
      if (currentToken) {
        const authData = packr.pack([MSG.AUTH, currentToken]);
        socket.send(toArrayBuffer(authData));
        console.log("[collab] Sent AUTH message");
      }
      flushQueue();
    };

    socket.onclose = (event): void => {
      // Clean up any pending connection timeout
      if (connectTimer) {
        clearTimeout(connectTimer);
        connectTimer = null;
      }
      console.log("[collab] Disconnected:", event.code, event.reason);
      const wasConnected = connected;
      connected = false;
      // Only reconnect if this was NOT an intentional disconnect.
      // We check both the intentionalClose flag AND event.code because:
      // - intentionalClose: covers client-initiated disconnect() calls where the
      //   close handshake may fail/timeout, causing the browser to fire onclose
      //   with code 1006 instead of the requested 1000
      // - event.code === 1000 AND wasConnected: covers server-initiated clean
      //   closes when we had a working session. We MUST still reconnect if the
      //   connection dropped before we were fully connected (e.g., immediately
      //   after WS handshake but before Init message was processed), because
      //   that indicates a transient failure, not an intentional close.
      const wasIntentional = intentionalClose;
      intentionalClose = false;
      if (!wasIntentional && !(event.code === 1000 && wasConnected)) {
        // Update cursor state if editor was already initialized
        if (editorInstance) {
          setConnectionState(editorInstance.view, "disconnected");
        }
        updateStatus("disconnected");
        // Always schedule reconnect — even if editorInstance is null (WS closed
        // before Init message arrived). Without this, the client would be stuck
        // forever with no editor and no reconnect if the first connection drops.
        scheduleReconnect();
      }
    };

    socket.onerror = (error): void => {
      console.error("[collab] WebSocket error:", error);
      updateStatus("error");
    };

    socket.onmessage = (event): void => {
      // Ignore messages if we're not connected (e.g., during close)
      if (!connected) return;

      if (event.data instanceof ArrayBuffer) {
        handleMessage(event.data);
      } else if (typeof event.data === "string") {
        // Empty text message from server = ping that triggers JS
        // (WebSocket Ping frames don't trigger onmessage)
        // Refresh cursor decorations and respond with pong
        if (event.data === "" && editorInstance) {
          // Dispatch empty transaction to refresh cursor decorations
          editorInstance.view.dispatch(editorInstance.view.state.tr);
          // Send pong (empty text)
          socket.send("");
        }
      }
    };
  };

  // Set up the initial WebSocket
  const initialWs = new WebSocket(finalWsUrl);
  initialWs.binaryType = "arraybuffer";
  currentWs = initialWs;
  setupWebSocket(initialWs);

  const disconnect = (): void => {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
    }
    if (connectTimer) {
      clearTimeout(connectTimer);
      connectTimer = null;
    }
    container.removeEventListener("editor:change", handleEditorChange);
    // Note: We intentionally don't call setConnectionState here because
    // the view will be destroyed immediately after this function returns.
    // Set intentionalClose BEFORE close() so the onclose handler knows not to reconnect
    // (the browser may fire onclose with code 1006 if the close handshake fails/times out)
    intentionalClose = true;
    if (currentWs) {
      currentWs.close(1000, "Client disconnected");
    }
    currentWs = null;
    updateStatus("disconnected");
  };

  /**
   * Resolve a frozen conflict (#26263). "mine" keeps the local editor
   * exactly as it is and unfreezes sync; "theirs"/"manual" adopt the
   * chosen document by re-initializing the editor at the remote
   * version. Returns the document that becomes the synced state, or
   * null when no conflict is open.
   */
  const resolveConflict = (choice: CollabConflictResolution, manualDoc?: unknown): unknown => {
    if (!conflictState || !editorInstance) return null;
    const resolved = resolveCollabConflict(conflictState, choice, manualDoc);
    const remoteVersion = conflictState.remoteVersion;
    conflictState = null;
    if (choice !== "mine") {
      container.removeEventListener("editor:change", handleEditorChange);
      closeImageBrowser();
      editorInstance.view.destroy();
      editorInstance = initEditor(
        container,
        resolved.doc as Record<string, unknown>,
        remoteVersion,
        conflictMode,
        sendCursor,
        filename,
      );
      myClientID = editorInstance.clientID;
      documentMode = conflictMode;
      container.addEventListener("editor:change", handleEditorChange);
      if (onEditorReady) onEditorReady(editorInstance);
    }
    updateStatus("connected");
    return resolved.doc;
  };

  return {
    get ws() {
      return currentWs as WebSocket;
    },
    docId,
    disconnect,
    resolveConflict,
    get editor() {
      return editorInstance;
    },
    get mode() {
      return documentMode;
    },
    get conflict() {
      return conflictState;
    },
  };
}
