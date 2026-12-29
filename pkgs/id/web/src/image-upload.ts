/**
 * Image upload plugin for ProseMirror.
 *
 * Handles paste and drag-drop of images, uploading them to the server
 * via `/api/upload` and inserting `<img>` nodes into the document.
 *
 * Only active when the editor schema includes an `image` node
 * (rich/markdown/plain modes, not raw mode).
 */

import type { Schema } from "prosemirror-model";
import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet, type EditorView } from "prosemirror-view";
import { insertPoint } from "prosemirror-transform";
import { altTextFromFileName } from "./image-node-view";

// ============================================================================
// Constants
// ============================================================================

/** MIME types accepted for image upload. */
export const ALLOWED_IMAGE_TYPES: readonly string[] = [
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/svg+xml",
  "image/bmp",
  "image/x-icon",
] as const;

/** Maximum image file size in bytes (10 MB). */
export const MAX_IMAGE_SIZE = 10 * 1024 * 1024;

// ============================================================================
// Helpers
// ============================================================================

/** Check if a File is an allowed image type. */
export function isImageFile(file: File): boolean {
  return ALLOWED_IMAGE_TYPES.includes(file.type);
}

/** Map a MIME type to a file extension. */
export function mimeToExtension(mime: string): string {
  const map: Record<string, string> = {
    "image/png": "png",
    "image/jpeg": "jpg",
    "image/gif": "gif",
    "image/webp": "webp",
    "image/svg+xml": "svg",
    "image/bmp": "bmp",
    "image/x-icon": "ico",
  };
  return Object.hasOwn(map, mime) ? map[mime] : "bin";
}

/**
 * The image files from a paste/drop that will actually be uploaded and
 * the allowed image files skipped for size. Handlers must run this
 * BEFORE claiming the event: when accepted is empty, the paste/drop is
 * not ours to claim, and default handling (including any other
 * clipboard content) must still run (#1321).
 */
function uploadableImages(files: FileList): { accepted: File[]; oversized: File[] } {
  const accepted: File[] = [];
  const oversized: File[] = [];
  for (const file of Array.from(files).filter(isImageFile)) {
    if (file.size > MAX_IMAGE_SIZE) {
      console.warn(`[image-upload] File too large: ${file.name} (${file.size} bytes, max ${MAX_IMAGE_SIZE})`);
      oversized.push(file);
      continue;
    }
    accepted.push(file);
  }
  return { accepted, oversized };
}

const oversizedNotices = new WeakMap<EditorView, HTMLElement>();

/** Show a visible, politely announced notice for size-filtered siblings. */
function showOversizedNotice(view: EditorView, files: File[]): void {
  let notice = oversizedNotices.get(view);
  if (!notice) {
    notice = document.createElement("div");
    notice.className = "image-upload-notice";
    notice.setAttribute("role", "status");
    notice.setAttribute("aria-live", "polite");
    view.dom.insertAdjacentElement("afterend", notice);
    oversizedNotices.set(view, notice);
  }

  const names = files.map((file) => file.name).join(", ");
  notice.textContent = `Skipped oversized image${files.length === 1 ? "" : "s"} over the 10 MiB limit: ${names}.`;
}

/** Generate a filename for a pasted image (no original name). */
export function generatePasteFilename(mimeType: string): string {
  const ext = mimeToExtension(mimeType);
  return `paste-${Date.now()}.${ext}`;
}

// ============================================================================
// Upload API
// ============================================================================

/** Response from the `/api/upload` endpoint. */
export interface UploadResponse {
  hash: string;
  name: string;
  url: string;
}

/** Options for a single upload attempt (#26191). */
export interface UploadImageOptions {
  /**
   * Called with the fraction of the file body sent so far (0..1) whenever
   * the transport reports upload progress. Fractions are monotonic within
   * one attempt.
   */
  onProgress?: (fraction: number) => void;
  /**
   * Aborting rejects the upload with an `AbortError` and stops the
   * transfer; a cancelled upload is never inserted into the document.
   */
  signal?: AbortSignal;
}

/** True when an upload rejection is a caller-requested cancellation. */
export function isUploadAbort(err: unknown): boolean {
  return err instanceof Error && err.name === "AbortError";
}

function uploadAbortError(): Error {
  const err = new Error("Upload cancelled");
  err.name = "AbortError";
  return err;
}

/**
 * Upload an image file to the server.
 *
 * The transport is XMLHttpRequest, not fetch: fetch cannot report upload
 * progress, and progress + cancel are the point of this API (#26191).
 * The endpoint, form field, success payload validation and error message
 * shapes are unchanged from the fetch implementation.
 */
export async function uploadImageFile(file: File, options: UploadImageOptions = {}): Promise<UploadResponse> {
  const { onProgress, signal } = options;
  if (signal?.aborted) throw uploadAbortError();

  const formData = new FormData();
  formData.append("file", file);

  return new Promise<UploadResponse>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    let settled = false;
    const settle = (fn: () => void) => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      fn();
    };
    const onAbort = () => {
      xhr.abort();
    };

    xhr.open("POST", "/api/upload");
    if (onProgress) {
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable && event.total > 0) {
          onProgress(Math.min(1, Math.max(0, event.loaded / event.total)));
        }
      };
    }
    xhr.onload = () => {
      settle(() => {
        if (xhr.status >= 200 && xhr.status < 300) {
          try {
            resolve(parseUploadResponse(JSON.parse(xhr.responseText)));
          } catch (err) {
            reject(err instanceof Error ? err : new Error(String(err)));
          }
        } else {
          reject(new Error(`Upload failed (${xhr.status}): ${xhr.responseText}`));
        }
      });
    };
    xhr.onerror = () => {
      settle(() => reject(new Error("Network error")));
    };
    xhr.onabort = () => {
      settle(() => reject(uploadAbortError()));
    };
    signal?.addEventListener("abort", onAbort);
    xhr.send(formData);
  });
}

/**
 * Validate an `/api/upload` payload at the transport boundary (#7823).
 *
 * The server contract is three required strings (hash, name, url). A
 * wrong-shape 200 (deploy skew, a future contract change) must fail
 * closed through the upload-failure path: without this check the bare
 * cast resolved malformed values and the caller inserted an image
 * node with an undefined/wrong-typed src, or dereferenced null and
 * misreported the failure as an insertion failure.
 */
export function parseUploadResponse(payload: unknown): UploadResponse {
  if (typeof payload !== "object" || payload === null || Array.isArray(payload)) {
    throw new Error("Upload failed: malformed /api/upload response (expected an object)");
  }
  const { hash, name, url } = payload as Record<string, unknown>;
  if (typeof hash !== "string" || typeof name !== "string" || typeof url !== "string") {
    throw new Error("Upload failed: malformed /api/upload response (hash, name and url must be strings)");
  }
  return { hash, name, url };
}

// ============================================================================
// Placeholder Decorations
// ============================================================================

const imageUploadKey = new PluginKey<DecorationSet>("imageUpload");
const uploadLifetimes = new WeakMap<EditorView, UploadLifetime>();

interface PlaceholderAction {
  type: "add" | "remove";
  id: string;
  pos?: number;
}

interface UploadLifetime {
  active: boolean;
}

/**
 * Live upload sessions by placeholder id (#26191). A session owns the
 * current attempt's AbortController and the placeholder widget element
 * (once ProseMirror has created it), so the widget's Cancel/Retry
 * controls and the progress callback can reach the attempt in flight.
 * Sessions are deleted when the upload is inserted, cancelled or
 * dismissed; a failed session stays until retry or dismissal.
 */
interface UploadSession {
  view: EditorView;
  file: File;
  fileName: string;
  insertPos: number;
  lifetime: UploadLifetime | undefined;
  controller: AbortController | null;
  element: HTMLElement | null;
  attempt: number;
}

const uploadSessions = new Map<string, UploadSession>();

function sessionElementPart<T extends HTMLElement>(session: UploadSession, selector: string): T | null {
  return session.element?.querySelector<T>(selector) ?? null;
}

/** Reflect one attempt's progress in the placeholder widget. */
function showUploadProgress(session: UploadSession, fraction: number): void {
  const bar = sessionElementPart<HTMLElement>(session, ".image-upload-progress-bar");
  if (bar) bar.style.width = `${Math.round(fraction * 100)}%`;
  const label = sessionElementPart<HTMLElement>(session, ".image-upload-progress-label");
  if (label) label.textContent = `${Math.round(fraction * 100)}%`;
}

/** Switch the placeholder widget to its failed state with Retry/Remove. */
function showUploadFailed(session: UploadSession): void {
  if (!session.element) return;
  session.element.classList.add("image-upload-placeholder-failed");
  const progress = sessionElementPart<HTMLElement>(session, ".image-upload-progress");
  if (progress) progress.style.display = "none";
  const label = sessionElementPart<HTMLElement>(session, ".image-upload-progress-label");
  if (label) label.textContent = "Upload failed";
  const cancel = sessionElementPart<HTMLButtonElement>(session, ".image-upload-cancel");
  if (cancel) cancel.style.display = "none";
  const retry = sessionElementPart<HTMLButtonElement>(session, ".image-upload-retry");
  if (retry) retry.style.display = "";
  const remove = sessionElementPart<HTMLButtonElement>(session, ".image-upload-remove");
  if (remove) remove.style.display = "";
}

/**
 * Create the placeholder widget for one upload. The widget carries the
 * live progress bar and the Cancel control; on failure it switches to
 * the failed state (see showUploadFailed) offering Retry with the same
 * file or Remove (#26191).
 */
function createPlaceholderWidget(id: string): HTMLElement {
  const el = document.createElement("span");
  el.className = "image-upload-placeholder";
  el.dataset.uploadId = id;

  const progress = document.createElement("span");
  progress.className = "image-upload-progress";
  const bar = document.createElement("span");
  bar.className = "image-upload-progress-bar";
  progress.appendChild(bar);
  el.appendChild(progress);

  const label = document.createElement("span");
  label.className = "image-upload-progress-label";
  label.textContent = "0%";
  el.appendChild(label);

  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "image-upload-cancel";
  cancel.textContent = "Cancel";
  cancel.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    uploadSessions.get(id)?.controller?.abort();
  });
  el.appendChild(cancel);

  const retry = document.createElement("button");
  retry.type = "button";
  retry.className = "image-upload-retry";
  retry.textContent = "Retry";
  retry.style.display = "none";
  retry.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    const session = uploadSessions.get(id);
    if (session) retryUpload(session, id);
  });
  el.appendChild(retry);

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "image-upload-remove";
  remove.textContent = "Remove";
  remove.style.display = "none";
  remove.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    const session = uploadSessions.get(id);
    if (session) dismissFailedUpload(session, id);
  });
  el.appendChild(remove);

  const session = uploadSessions.get(id);
  if (session) session.element = el;
  return el;
}

/** Remove a placeholder decoration without inserting anything. */
function removePlaceholder(session: UploadSession, id: string): void {
  if (session.lifetime && !session.lifetime.active) return;
  const tr = session.view.state.tr;
  tr.setMeta(imageUploadKey, { type: "remove", id } satisfies PlaceholderAction);
  if (session.lifetime && !session.lifetime.active) return;
  session.view.dispatch(tr);
}

/** Dismiss a failed upload: drop the session and its placeholder. */
function dismissFailedUpload(session: UploadSession, id: string): void {
  uploadSessions.delete(id);
  removePlaceholder(session, id);
}

// ============================================================================
// ProseMirror Plugin
// ============================================================================

/**
 * Create the image upload plugin for a schema.
 * Returns `null` if the schema has no `image` node (e.g., raw mode).
 */
export function createImageUploadPlugin(schema: Schema): Plugin | null {
  if (!schema.nodes.image) {
    return null;
  }

  return new Plugin<DecorationSet>({
    key: imageUploadKey,

    view(view) {
      // A plugin instance can be shared by multiple EditorViews, so upload
      // lifetime belongs to each individual view rather than the plugin.
      const lifetime: UploadLifetime = { active: true };
      uploadLifetimes.set(view, lifetime);
      return {
        destroy() {
          lifetime.active = false;
          oversizedNotices.get(view)?.remove();
          oversizedNotices.delete(view);
        },
      };
    },

    state: {
      init(): DecorationSet {
        return DecorationSet.empty;
      },
      apply(tr, set): DecorationSet {
        // Map decorations through document changes
        let mapped = set.map(tr.mapping, tr.doc);

        const action = tr.getMeta(imageUploadKey) as PlaceholderAction | undefined;
        if (action) {
          if (action.type === "add" && action.pos != null) {
            const widget = Decoration.widget(action.pos, () => createPlaceholderWidget(action.id), {
              key: `placeholder-${action.id}`,
              id: action.id,
            });
            mapped = mapped.add(tr.doc, [widget]);
          } else if (action.type === "remove") {
            const found = mapped.find(undefined, undefined, (spec) => spec.id === action.id);
            if (found.length > 0) {
              mapped = mapped.remove(found);
            }
          }
        }

        return mapped;
      },
    },

    props: {
      decorations(state) {
        return imageUploadKey.getState(state);
      },

      handlePaste(view: EditorView, event: ClipboardEvent): boolean {
        const files = event.clipboardData?.files;
        if (!files || files.length === 0) return false;

        const { accepted, oversized } = uploadableImages(files);
        if (accepted.length === 0) return false;

        if (oversized.length > 0) showOversizedNotice(view, oversized);

        event.preventDefault();

        startImageUploadBatch(view, accepted, view.state.selection.from, uploadLifetimes.get(view));

        return true;
      },

      handleDrop(view: EditorView, event: DragEvent): boolean {
        const dataTransfer = event.dataTransfer;
        const files = dataTransfer?.files;
        if (!files || files.length === 0) return false;

        // Text and HTML drops may contain editor content alongside files.
        // Leave those to ProseMirror so claiming an image never discards
        // their non-image payload.
        const hasTextPayload = Array.from(dataTransfer.types).some(
          (type) => type === "text/plain" || type === "text/html",
        );
        if (hasTextPayload) return false;

        const { accepted, oversized } = uploadableImages(files);
        if (accepted.length === 0) {
          // An oversized image-only drop has no useful editor payload. Stop
          // the browser from opening the file while keeping paste behavior
          // unchanged and leaving drops with other file types unclaimed.
          if (oversized.length === files.length) {
            event.preventDefault();
            return true;
          }
          return false;
        }

        if (oversized.length > 0) showOversizedNotice(view, oversized);

        event.preventDefault();

        // Get drop position from coordinates
        const coords = { left: event.clientX, top: event.clientY };
        const pos = view.posAtCoords(coords);
        const insertPos = pos ? pos.pos : view.state.selection.from;

        startImageUploadBatch(view, accepted, insertPos, uploadLifetimes.get(view));

        return true;
      },
    },
  });
}

/**
 * Start one paste/drop batch: every upload starts immediately (they run
 * concurrently), but the document insertions are chained in file order
 * (#1323). Each upload's insertion step waits for every earlier file in
 * the batch to reach its own insertion step, so images land in
 * clipboard/file-list order no matter which upload finishes first. A
 * failed upload resolves its step without inserting, so the survivors
 * keep their relative order.
 */
function startImageUploadBatch(
  view: EditorView,
  files: File[],
  insertPos: number,
  lifetime: UploadLifetime | undefined,
): void {
  let insertionGate: Promise<void> = Promise.resolve();
  for (const file of files) {
    insertionGate = handleImageUpload(view, file, insertPos, insertionGate, lifetime);
  }
}

/**
 * Handle uploading a single image file and inserting it into the
 * document. The placeholder is added and the upload is started
 * synchronously; the returned promise resolves once this file's
 * insertion step has run. The step waits for `insertionGate` (the
 * previous batch member's step) before touching the document, which is
 * what pins the batch's document order to the file order (#1323).
 */
function handleImageUpload(
  view: EditorView,
  file: File,
  insertPos: number,
  insertionGate: Promise<void>,
  lifetime: UploadLifetime | undefined,
): Promise<void> {
  const id = `upload-${Math.random().toString(36).slice(2, 10)}`;

  const session: UploadSession = {
    view,
    file,
    fileName: file.name || generatePasteFilename(file.type),
    insertPos,
    lifetime,
    controller: null,
    element: null,
    attempt: 0,
  };
  uploadSessions.set(id, session);

  // Add placeholder decoration
  const tr = view.state.tr;
  tr.setMeta(imageUploadKey, { type: "add", id, pos: insertPos } satisfies PlaceholderAction);
  view.dispatch(tr);

  const uploaded = runUploadAttempt(session);

  return (async () => {
    const outcome = await uploaded;
    // Insert strictly after every earlier batch member's step (#1323).
    await insertionGate;
    settleUploadOutcome(session, id, outcome);
  })();
}

/**
 * Run one upload attempt for a session, reporting progress into the
 * placeholder widget. The returned promise never rejects: the outcome
 * distinguishes success, failure and caller cancellation.
 */
function runUploadAttempt(
  session: UploadSession,
): Promise<{ ok: true; result: UploadResponse } | { ok: false; result: null; cancelled: boolean }> {
  const controller = new AbortController();
  session.controller = controller;
  session.attempt += 1;
  return uploadImageFile(session.file, {
    signal: controller.signal,
    onProgress: (fraction) => {
      if (session.controller === controller) showUploadProgress(session, fraction);
    },
  }).then(
    (result) => ({ ok: true as const, result }),
    (err: unknown) => {
      const cancelled = isUploadAbort(err);
      if (!cancelled) {
        console.warn(`[image-upload] Upload failed for ${session.fileName}:`, err);
      }
      return { ok: false as const, result: null, cancelled };
    },
  );
}

/**
 * Settle one finished attempt: insert on success,
 * drop the placeholder on cancellation, and switch the placeholder to
 * its failed state (Retry/Remove) on failure. Insertion failures keep
 * the pre-#26191 behaviour: warn distinctly and remove the placeholder.
 */
function settleUploadOutcome(
  session: UploadSession,
  id: string,
  outcome: { ok: boolean; result: UploadResponse | null; cancelled?: boolean },
): void {
  const { view, lifetime } = session;

  // The upload may outlive closeEditor() and EditorView.destroy(). In
  // that case its placeholder disappeared with the view, so do no more
  // editor work.
  if (lifetime && !lifetime.active) {
    uploadSessions.delete(id);
    return;
  }

  if (outcome.ok && outcome.result) {
    if (insertUploadedImage(session, id, outcome.result)) {
      uploadSessions.delete(id);
      return;
    }
    // Insertion failed: remove only the placeholder (session dropped).
    uploadSessions.delete(id);
    removePlaceholder(session, id);
    return;
  }

  if (outcome.cancelled) {
    // Cancel stops the upload without inserting a broken image node
    // and without offering retry: the user asked for it to go away.
    uploadSessions.delete(id);
    removePlaceholder(session, id);
    return;
  }

  // Upload failed: keep the placeholder as the retry surface (#26191).
  // A repeated failure on the retry path simply re-renders this state.
  showUploadFailed(session);
}

/**
 * Insert a successfully uploaded image at its placeholder position.
 * Returns false when the insertion itself failed (the caller then
 * removes the placeholder); teardown races are not failures.
 */
function insertUploadedImage(session: UploadSession, id: string, result: UploadResponse): boolean {
  const { view, lifetime } = session;
  try {
    // Find where to insert (placeholder position may have shifted).
    // The placeholder may be gone (its range was deleted while the
    // upload was in flight); then fall back to the captured insert
    // position, clamped into the current document range — the doc
    // may have shrunk past it, and inserting there would throw and
    // silently lose a successfully uploaded image (#1379).
    const decos = imageUploadKey.getState(view.state);
    const found = decos?.find(undefined, undefined, (spec) => spec.id === id);
    const wanted = found && found.length > 0 ? found[0].from : session.insertPos;
    const clamped = Math.max(0, Math.min(wanted, view.state.doc.content.size));
    const pos = insertPoint(view.state.doc, clamped, view.state.schema.nodes.image) ?? clamped;

    // Insert the image and remove the placeholder in one step.
    const insertTr = view.state.tr;
    insertTr.setMeta(imageUploadKey, { type: "remove", id } satisfies PlaceholderAction);
    const imageNode = view.state.schema.nodes.image.create({
      src: result.url,
      // #26259: humanized file-name alt, never the raw file name.
      alt: altTextFromFileName(result.name || session.fileName),
    });
    insertTr.insert(pos, imageNode);
    if (lifetime && !lifetime.active) return true;
    view.dispatch(insertTr);
    return true;
  } catch (err) {
    // A dispatch that races with teardown is not an insertion failure
    // worth reporting; the destroyed view no longer owns this upload.
    if (lifetime && !lifetime.active) return true;
    // Distinct from an upload failure: the upload succeeded, the
    // document insert failed. Never surface this as "Upload
    // failed" and never let it escape as an unhandled rejection
    // (#1379).
    console.warn(`[image-upload] Insertion failed for ${session.fileName}:`, err);
    return false;
  }
}

/**
 * Retry a failed upload with the same file (#26191). The placeholder is
 * still in the document, so a successful retry inserts there; the batch
 * insertion gate no longer applies (the batch settled when the first
 * attempt failed).
 */
function retryUpload(session: UploadSession, id: string): void {
  if (session.lifetime && !session.lifetime.active) return;
  // Restore the widget's uploading state.
  if (session.element) {
    session.element.classList.remove("image-upload-placeholder-failed");
    const progress = sessionElementPart<HTMLElement>(session, ".image-upload-progress");
    if (progress) progress.style.display = "";
    const cancel = sessionElementPart<HTMLButtonElement>(session, ".image-upload-cancel");
    if (cancel) cancel.style.display = "";
    const retry = sessionElementPart<HTMLButtonElement>(session, ".image-upload-retry");
    if (retry) retry.style.display = "none";
    const remove = sessionElementPart<HTMLButtonElement>(session, ".image-upload-remove");
    if (remove) remove.style.display = "none";
    showUploadProgress(session, 0);
  }
  void runUploadAttempt(session).then((outcome) => {
    settleUploadOutcome(session, id, outcome);
  });
}
