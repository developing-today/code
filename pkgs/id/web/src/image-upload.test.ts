/**
 * Tests for image upload plugin helpers and constants.
 * Tests MIME validation, filename generation, extension mapping,
 * and ProseMirror plugin creation.
 */

import type { Slice } from "prosemirror-model";
import { EditorState, TextSelection } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { rawSchema, richSchema } from "./editor";
import {
  ALLOWED_IMAGE_TYPES,
  createImageUploadPlugin,
  generatePasteFilename,
  isImageFile,
  MAX_IMAGE_SIZE,
  mimeToExtension,
  uploadImageFile,
} from "./image-upload";

// ============================================================================
// Fake XMLHttpRequest transport
// ============================================================================

// The upload transport is XHR (fetch cannot report upload progress,
// #26191), so tests drive a fake XHR: instances record what was sent
// and settle only when the test says so.
class FakeXMLHttpRequest {
  static instances: FakeXMLHttpRequest[] = [];

  static reset(): void {
    FakeXMLHttpRequest.instances = [];
  }

  method = "";
  url = "";
  status = 0;
  responseText = "";
  sentBody: unknown = null;
  aborted = false;
  upload: { onprogress: ((event: ProgressEvent) => void) | null } = { onprogress: null };
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onabort: (() => void) | null = null;

  constructor() {
    FakeXMLHttpRequest.instances.push(this);
  }

  open(method: string, url: string): void {
    this.method = method;
    this.url = url;
  }

  send(body?: unknown): void {
    this.sentBody = body ?? null;
  }

  abort(): void {
    this.aborted = true;
    this.onabort?.();
  }

  // Test drivers ------------------------------------------------------------

  progress(loaded: number, total: number): void {
    this.upload.onprogress?.({ lengthComputable: true, loaded, total } as ProgressEvent);
  }

  respond(status: number, body: string): void {
    this.status = status;
    this.responseText = body;
    this.onload?.();
  }

  respondJson(payload: unknown): void {
    this.respond(200, JSON.stringify(payload));
  }

  failNetwork(): void {
    this.onerror?.();
  }

  fileName(): string {
    const file = (this.sentBody as FormData | null)?.get("file") as File | null;
    return file?.name ?? "";
  }
}

function installFakeXHR(): void {
  FakeXMLHttpRequest.reset();
  vi.stubGlobal("XMLHttpRequest", FakeXMLHttpRequest);
}

function xhrFor(fileName: string): FakeXMLHttpRequest {
  const xhr = FakeXMLHttpRequest.instances.find((instance) => instance.fileName() === fileName);
  if (!xhr) throw new Error(`no upload started for ${fileName}`);
  return xhr;
}

// ============================================================================
// Constants
// ============================================================================

describe("ALLOWED_IMAGE_TYPES", () => {
  it("is an array", () => {
    expect(Array.isArray(ALLOWED_IMAGE_TYPES)).toBe(true);
  });

  it("contains all 7 expected types", () => {
    expect(ALLOWED_IMAGE_TYPES).toContain("image/png");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/jpeg");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/gif");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/webp");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/svg+xml");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/bmp");
    expect(ALLOWED_IMAGE_TYPES).toContain("image/x-icon");
  });

  it("has exactly 7 types", () => {
    expect(ALLOWED_IMAGE_TYPES).toHaveLength(7);
  });
});

describe("MAX_IMAGE_SIZE", () => {
  it("equals 10 MB", () => {
    expect(MAX_IMAGE_SIZE).toBe(10 * 1024 * 1024);
  });

  it("is 10485760 bytes", () => {
    expect(MAX_IMAGE_SIZE).toBe(10_485_760);
  });
});

// ============================================================================
// isImageFile
// ============================================================================

describe("isImageFile", () => {
  it("accepts image/png", () => {
    expect(isImageFile(new File([""], "test.png", { type: "image/png" }))).toBe(true);
  });

  it("accepts image/jpeg", () => {
    expect(isImageFile(new File([""], "test.jpg", { type: "image/jpeg" }))).toBe(true);
  });

  it("accepts image/gif", () => {
    expect(isImageFile(new File([""], "test.gif", { type: "image/gif" }))).toBe(true);
  });

  it("accepts image/webp", () => {
    expect(isImageFile(new File([""], "test.webp", { type: "image/webp" }))).toBe(true);
  });

  it("accepts image/svg+xml", () => {
    expect(isImageFile(new File([""], "test.svg", { type: "image/svg+xml" }))).toBe(true);
  });

  it("accepts image/bmp", () => {
    expect(isImageFile(new File([""], "test.bmp", { type: "image/bmp" }))).toBe(true);
  });

  it("accepts image/x-icon", () => {
    expect(isImageFile(new File([""], "test.ico", { type: "image/x-icon" }))).toBe(true);
  });

  it("rejects text/plain", () => {
    expect(isImageFile(new File([""], "test.txt", { type: "text/plain" }))).toBe(false);
  });

  it("rejects application/pdf", () => {
    expect(isImageFile(new File([""], "test.pdf", { type: "application/pdf" }))).toBe(false);
  });

  it("rejects empty type", () => {
    expect(isImageFile(new File([""], "test", { type: "" }))).toBe(false);
  });

  it("rejects application/json", () => {
    expect(isImageFile(new File([""], "test.json", { type: "application/json" }))).toBe(false);
  });
});

// ============================================================================
// mimeToExtension
// ============================================================================

describe("mimeToExtension", () => {
  it("maps image/png to png", () => {
    expect(mimeToExtension("image/png")).toBe("png");
  });

  it("maps image/jpeg to jpg", () => {
    expect(mimeToExtension("image/jpeg")).toBe("jpg");
  });

  it("maps image/gif to gif", () => {
    expect(mimeToExtension("image/gif")).toBe("gif");
  });

  it("maps image/webp to webp", () => {
    expect(mimeToExtension("image/webp")).toBe("webp");
  });

  it("maps image/svg+xml to svg", () => {
    expect(mimeToExtension("image/svg+xml")).toBe("svg");
  });

  it("maps image/bmp to bmp", () => {
    expect(mimeToExtension("image/bmp")).toBe("bmp");
  });

  it("maps image/x-icon to ico", () => {
    expect(mimeToExtension("image/x-icon")).toBe("ico");
  });

  it("returns bin for unknown MIME", () => {
    expect(mimeToExtension("application/octet-stream")).toBe("bin");
  });

  it("returns bin for empty string", () => {
    expect(mimeToExtension("")).toBe("bin");
  });

  it("returns bin for prototype-named MIME types", () => {
    expect(mimeToExtension("constructor")).toBe("bin");
    expect(mimeToExtension("toString")).toBe("bin");
    expect(mimeToExtension("__proto__")).toBe("bin");
  });
});

// ============================================================================
// generatePasteFilename
// ============================================================================

describe("generatePasteFilename", () => {
  it("includes timestamp digits", () => {
    const name = generatePasteFilename("image/png");
    expect(name).toMatch(/^paste-\d+\.png$/);
  });

  it("uses correct extension for jpeg", () => {
    const name = generatePasteFilename("image/jpeg");
    expect(name).toMatch(/^paste-\d+\.jpg$/);
  });

  it("uses correct extension for gif", () => {
    const name = generatePasteFilename("image/gif");
    expect(name).toMatch(/^paste-\d+\.gif$/);
  });

  it("uses correct extension for svg", () => {
    const name = generatePasteFilename("image/svg+xml");
    expect(name).toMatch(/^paste-\d+\.svg$/);
  });

  it("uses bin for unknown MIME", () => {
    const name = generatePasteFilename("application/octet-stream");
    expect(name).toMatch(/^paste-\d+\.bin$/);
  });

  it("format matches paste-{digits}.{ext}", () => {
    const name = generatePasteFilename("image/webp");
    expect(name).toMatch(/^paste-\d{13,}\.webp$/);
  });
});

// ============================================================================
// createImageUploadPlugin
// ============================================================================

describe("createImageUploadPlugin", () => {
  it("returns Plugin when schema has image node (richSchema)", () => {
    const plugin = createImageUploadPlugin(richSchema);
    expect(plugin).not.toBeNull();
  });

  it("returns null when schema lacks image node (rawSchema)", () => {
    const plugin = createImageUploadPlugin(rawSchema);
    expect(plugin).toBeNull();
  });

  it("plugin has props with handlePaste", () => {
    const plugin = createImageUploadPlugin(richSchema);
    expect(plugin).not.toBeNull();
    expect(plugin!.props.handlePaste).toBeDefined();
    expect(typeof plugin!.props.handlePaste).toBe("function");
  });

  it("plugin has props with handleDrop", () => {
    const plugin = createImageUploadPlugin(richSchema);
    expect(plugin).not.toBeNull();
    expect(plugin!.props.handleDrop).toBeDefined();
    expect(typeof plugin!.props.handleDrop).toBe("function");
  });

  it("plugin has decorations prop", () => {
    const plugin = createImageUploadPlugin(richSchema);
    expect(plugin).not.toBeNull();
    expect(plugin!.props.decorations).toBeDefined();
    expect(typeof plugin!.props.decorations).toBe("function");
  });
});

// ============================================================================
// uploadImageFile
// ============================================================================

describe("uploadImageFile", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    installFakeXHR();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("sends FormData with file to /api/upload", async () => {
    const file = new File(["fake image data"], "photo.png", { type: "image/png" });
    const promise = uploadImageFile(file);

    expect(FakeXMLHttpRequest.instances).toHaveLength(1);
    const xhr = FakeXMLHttpRequest.instances[0];
    expect(xhr.method).toBe("POST");
    expect(xhr.url).toBe("/api/upload");
    expect(xhr.sentBody).toBeInstanceOf(FormData);
    expect((xhr.sentBody as FormData).get("file")).toBe(file);

    xhr.respondJson({ hash: "abc123", name: "photo.png", url: "/blob/abc123?filename=photo.png" });
    const result = await promise;
    expect(result.hash).toBe("abc123");
    expect(result.name).toBe("photo.png");
    expect(result.url).toBe("/blob/abc123?filename=photo.png");
  });

  it("throws on non-ok response", async () => {
    const file = new File(["not an image"], "test.txt", { type: "text/plain" });
    const promise = uploadImageFile(file);
    FakeXMLHttpRequest.instances[0].respond(400, "Invalid file type");
    await expect(promise).rejects.toThrow("Upload failed (400): Invalid file type");
  });

  it("throws on network error", async () => {
    const file = new File(["data"], "photo.png", { type: "image/png" });
    const promise = uploadImageFile(file);
    FakeXMLHttpRequest.instances[0].failNetwork();
    await expect(promise).rejects.toThrow("Network error");
  });

  // Progress/cancel (#26191): the reason the transport is XHR at all.
  it("reports upload progress fractions in order", async () => {
    const seen: number[] = [];
    const file = new File(["fake image data"], "photo.png", { type: "image/png" });
    const promise = uploadImageFile(file, { onProgress: (fraction) => seen.push(fraction) });
    const xhr = FakeXMLHttpRequest.instances[0];
    xhr.progress(25, 100);
    xhr.progress(50, 100);
    xhr.progress(100, 100);
    xhr.respondJson({ hash: "abc123", name: "photo.png", url: "/blob/abc123" });
    await promise;
    expect(seen).toEqual([0.25, 0.5, 1]);
  });

  it("rejects with AbortError and aborts the transfer when the signal aborts", async () => {
    const controller = new AbortController();
    const file = new File(["data"], "photo.png", { type: "image/png" });
    const promise = uploadImageFile(file, { signal: controller.signal });
    controller.abort();
    await expect(promise).rejects.toMatchObject({ name: "AbortError" });
    expect(FakeXMLHttpRequest.instances[0].aborted).toBe(true);
  });

  it("rejects before sending when the signal is already aborted", async () => {
    const controller = new AbortController();
    controller.abort();
    const file = new File(["data"], "photo.png", { type: "image/png" });
    await expect(uploadImageFile(file, { signal: controller.signal })).rejects.toMatchObject({
      name: "AbortError",
    });
    expect(FakeXMLHttpRequest.instances).toHaveLength(0);
  });

  // Regression (#7823): a wrong-shape 200 must reject at the transport
  // boundary so the caller takes the upload-failure path; pre-fix these
  // payloads resolved and inserted an image node with src undefined
  // (or made the caller deref null and report "Insertion failed").
  it.each([
    ["null body", null],
    ["string body", "abc"],
    ["array body", []],
    ["empty object", {}],
    ["missing url", { hash: "abc123", name: "photo.png" }],
    ["missing hash", { name: "photo.png", url: "/blob/abc123" }],
    ["missing name", { hash: "abc123", url: "/blob/abc123" }],
    ["non-string url", { hash: "abc123", name: "photo.png", url: 123 }],
    ["non-string hash", { hash: 42, name: "photo.png", url: "/blob/abc123" }],
  ])("rejects a malformed /api/upload payload: %s", async (_label, payload) => {
    const file = new File(["fake image data"], "photo.png", { type: "image/png" });
    const promise = uploadImageFile(file);
    FakeXMLHttpRequest.instances[0].respondJson(payload);
    await expect(promise).rejects.toThrow("Upload failed: malformed /api/upload response");
  });
});

// ============================================================================
// handlePaste / handleDrop size filtering (#1321)
// ============================================================================

// Oracle: mixed image input uploads accepted files and names skipped oversized
// siblings; oversized-only paste stays unclaimed, while an oversized-only drop
// is handled without uploading so the browser cannot navigate to the file.
describe("handlePaste/handleDrop oversized filtering", () => {
  const plugin = createImageUploadPlugin(richSchema);
  if (!plugin) throw new Error("rich schema must have an image node");
  const handlePaste = plugin.props.handlePaste;
  const handleDrop = plugin.props.handleDrop;
  if (!handlePaste || !handleDrop) throw new Error("plugin must define paste/drop handlers");

  function oversizedFile(name = "big.png"): File {
    const file = new File(["x"], name, { type: "image/png" });
    Object.defineProperty(file, "size", { value: MAX_IMAGE_SIZE + 1 });
    return file;
  }

  function stubView() {
    const tr = { setMeta: vi.fn().mockReturnThis() };
    const container = document.createElement("div");
    const dom = document.createElement("div");
    container.appendChild(dom);
    document.body.appendChild(container);
    return {
      container,
      dom,
      state: { tr, selection: { from: 0 } },
      dispatch: vi.fn(),
      posAtCoords: vi.fn().mockReturnValue(null),
    };
  }

  function pasteEvent(files: File[]) {
    return { clipboardData: { files }, preventDefault: vi.fn() };
  }

  function dropEvent(files: File[], types = ["Files"]) {
    return { dataTransfer: { files, types }, preventDefault: vi.fn(), clientX: 10, clientY: 20 };
  }

  beforeEach(() => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    // Uploads never settle, so dispatch counts stay at the synchronous
    // placeholder insert for accepted files.
    installFakeXHR();
  });

  afterEach(() => {
    document.body.replaceChildren();
    vi.unstubAllGlobals();
  });

  it("oversized-only paste is not claimed: returns false, no preventDefault, no dispatch", () => {
    const view = stubView();
    const event = pasteEvent([oversizedFile()]);
    const result = handlePaste.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as ClipboardEvent,
      undefined as unknown as Slice,
    );
    expect(result).toBe(false);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(view.dispatch).not.toHaveBeenCalled();
    expect(view.container.querySelector("[role='status']")).toBeNull();
  });

  it("oversized-only image drop is handled to prevent native file navigation without upload", () => {
    const view = stubView();
    const event = dropEvent([oversizedFile()]);
    const result = handleDrop.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as DragEvent,
      undefined as unknown as Slice,
      false,
    );
    expect(result).toBe(true);
    expect(event.preventDefault).toHaveBeenCalledOnce();
    expect(view.dispatch).not.toHaveBeenCalled();
    expect(view.posAtCoords).not.toHaveBeenCalled();
    expect(view.container.querySelector("[role='status']")).toBeNull();
    expect(FakeXMLHttpRequest.instances).toHaveLength(0);
  });

  it("non-image file drops remain unclaimed", () => {
    const view = stubView();
    const event = dropEvent([new File(["text"], "notes.txt", { type: "text/plain" })]);
    const result = handleDrop.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as DragEvent,
      undefined as unknown as Slice,
      false,
    );
    expect(result).toBe(false);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(view.dispatch).not.toHaveBeenCalled();
  });

  it.each(["text/plain", "text/html"])("drops with %s payload remain unclaimed", (type) => {
    const view = stubView();
    const event = dropEvent([oversizedFile()], ["Files", type]);
    const result = handleDrop.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as DragEvent,
      undefined as unknown as Slice,
      false,
    );
    expect(result).toBe(false);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(view.dispatch).not.toHaveBeenCalled();
  });

  it("drops with no image files remain unclaimed", () => {
    const view = stubView();
    const event = dropEvent([]);
    const result = handleDrop.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as DragEvent,
      undefined as unknown as Slice,
      false,
    );
    expect(result).toBe(false);
    expect(event.preventDefault).not.toHaveBeenCalled();
    expect(view.dispatch).not.toHaveBeenCalled();
  });

  it("mixed paste announces every oversized file and uploads only valid files", () => {
    const view = stubView();
    const event = pasteEvent([
      oversizedFile("too-big.png"),
      new File(["ok"], "ok.png", { type: "image/png" }),
      oversizedFile("also-too-big.png"),
    ]);
    const result = handlePaste.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as ClipboardEvent,
      undefined as unknown as Slice,
    );
    expect(result).toBe(true);
    expect(event.preventDefault).toHaveBeenCalledOnce();
    // One synchronous placeholder dispatch, for the one accepted file.
    expect(view.dispatch).toHaveBeenCalledTimes(1);
    const notice = view.container.querySelector<HTMLElement>("[role='status']");
    expect(notice?.getAttribute("aria-live")).toBe("polite");
    expect(notice?.textContent).toContain("too-big.png");
    expect(notice?.textContent).toContain("also-too-big.png");
    expect(notice?.textContent).toContain("10 MiB");
  });

  it("mixed drop announces skipped oversized files and uploads valid files", () => {
    const view = stubView();
    const event = dropEvent([new File(["ok"], "ok.png", { type: "image/png" }), oversizedFile()]);
    const result = handleDrop.call(
      plugin,
      view as unknown as EditorView,
      event as unknown as DragEvent,
      undefined as unknown as Slice,
      false,
    );
    expect(result).toBe(true);
    expect(event.preventDefault).toHaveBeenCalledOnce();
    expect(view.dispatch).toHaveBeenCalledTimes(1);
    const notice = view.container.querySelector<HTMLElement>("[role='status']");
    expect(notice?.getAttribute("aria-live")).toBe("polite");
    expect(notice?.textContent).toContain("big.png");
    expect(notice?.textContent).toContain("10 MiB");
  });
});

// ============================================================================
// handlePaste batch ordering (#1323)
// ============================================================================

describe("handlePaste batch ordering (#1323)", () => {
  const plugin = createImageUploadPlugin(richSchema);
  if (!plugin) throw new Error("rich schema must have an image node");
  const handlePaste = plugin.props.handlePaste;
  if (!handlePaste) throw new Error("plugin must define a paste handler");

  let view: EditorView | null = null;
  let container: HTMLElement | null = null;

  function createView(): EditorView {
    container = document.createElement("div");
    document.body.appendChild(container);
    const doc = richSchema.node("doc", null, [richSchema.node("paragraph")]);
    const state = EditorState.create({ schema: richSchema, doc, plugins: [plugin!] });
    view = new EditorView(container, { state });
    return view;
  }

  function imageAlts(v: EditorView): string[] {
    const alts: string[] = [];
    v.state.doc.descendants((node) => {
      if (node.type.name === "image") alts.push(String(node.attrs.alt));
      return true;
    });
    return alts;
  }

  function paste(v: EditorView, files: File[]): void {
    const event = { clipboardData: { files }, preventDefault: vi.fn() };
    const result = handlePaste!.call(plugin!, v, event as unknown as ClipboardEvent, undefined as unknown as Slice);
    expect(result).toBe(true);
  }

  function okPayload(name: string): { hash: string; name: string; url: string } {
    return { hash: name, name, url: `/blob/${name}` };
  }

  beforeEach(() => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    installFakeXHR();
  });

  afterEach(() => {
    view?.destroy();
    view = null;
    container?.remove();
    container = null;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("inserts a pasted batch in clipboard order when uploads finish out of order", async () => {
    const v = createView();
    paste(v, [
      new File(["a"], "first.png", { type: "image/png" }),
      new File(["b"], "second.png", { type: "image/png" }),
    ]);
    expect(FakeXMLHttpRequest.instances).toHaveLength(2);

    // The second upload completes first; nothing may be inserted yet,
    // because first.png's slot comes first in the batch.
    xhrFor("second.png").respondJson(okPayload("second.png"));
    await new Promise((r) => setTimeout(r, 20));
    expect(imageAlts(v)).toEqual([]);

    xhrFor("first.png").respondJson(okPayload("first.png"));
    await vi.waitFor(() => {
      expect(imageAlts(v)).toEqual(["first.png", "second.png"]);
    });
  });

  it("a failed upload mid-batch keeps only its placeholder; survivors keep order", async () => {
    const v = createView();
    paste(v, [
      new File(["a"], "one.png", { type: "image/png" }),
      new File(["b"], "bad.png", { type: "image/png" }),
      new File(["c"], "three.png", { type: "image/png" }),
    ]);
    expect(FakeXMLHttpRequest.instances).toHaveLength(3);

    // Complete in reverse order, with the middle upload failing.
    xhrFor("three.png").respondJson(okPayload("three.png"));
    xhrFor("bad.png").failNetwork();
    await new Promise((r) => setTimeout(r, 20));
    expect(imageAlts(v)).toEqual([]);

    xhrFor("one.png").respondJson(okPayload("one.png"));
    await vi.waitFor(() => {
      expect(imageAlts(v)).toEqual(["one.png", "three.png"]);
    });
    // The failed upload's placeholder stays as the retry surface (#26191).
    const failed = container!.querySelector(".image-upload-placeholder-failed");
    expect(failed).not.toBeNull();
  });

  it("does not dispatch or warn when a successful upload completes after view destruction", async () => {
    const v = createView();
    const dispatchSpy = vi.spyOn(v, "dispatch");
    paste(v, [new File(["a"], "after-destroy.png", { type: "image/png" })]);
    expect(FakeXMLHttpRequest.instances).toHaveLength(1);

    v.destroy();
    view = null;
    xhrFor("after-destroy.png").respondJson(okPayload("after-destroy.png"));
    await new Promise((resolve) => setTimeout(resolve, 20));

    // Only the synchronous placeholder insertion may dispatch. A successful
    // upload settling after destroy must not try insertion or cleanup.
    expect(dispatchSpy).toHaveBeenCalledTimes(1);
    expect(console.warn).not.toHaveBeenCalled();
  });

  it("does not dispatch placeholder cleanup when a failed upload completes after view destruction", async () => {
    const v = createView();
    const dispatchSpy = vi.spyOn(v, "dispatch");
    const warnSpy = vi.mocked(console.warn);
    paste(v, [new File(["a"], "failed-after-destroy.png", { type: "image/png" })]);
    expect(FakeXMLHttpRequest.instances).toHaveLength(1);

    v.destroy();
    view = null;
    xhrFor("failed-after-destroy.png").failNetwork();
    await new Promise((resolve) => setTimeout(resolve, 20));

    // The upload failure is real and may be logged, but dead-view cleanup
    // must be skipped. Vitest also fails the test if the async chain rejects
    // unhandled while settling.
    expect(dispatchSpy).toHaveBeenCalledTimes(1);
    expect(warnSpy).toHaveBeenCalledTimes(1);
    expect(warnSpy).toHaveBeenCalledWith(
      expect.stringContaining("Upload failed for failed-after-destroy.png"),
      expect.any(Error),
    );
  });
});

// ============================================================================
// Upload completing after the document shrank (#1379)
// ============================================================================

describe("upload completing after the document shrank (#1379)", () => {
  const plugin = createImageUploadPlugin(richSchema);
  if (!plugin) throw new Error("rich schema must have an image node");
  const handlePaste = plugin.props.handlePaste;
  if (!handlePaste) throw new Error("plugin must define a paste handler");

  it("inserts at a clamped in-range position instead of throwing and losing the image", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    // A paragraph long enough to paste at position 25.
    const longDoc = richSchema.node("doc", null, [
      richSchema.node("paragraph", null, [richSchema.text("abcdefghijklmnopqrstuvwxyz0123456789")]),
    ]);
    const state = EditorState.create({
      schema: richSchema,
      doc: longDoc,
      plugins: [plugin!],
      selection: TextSelection.create(longDoc, 25),
    });
    const view = new EditorView(container, { state });

    installFakeXHR();
    const warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});

    try {
      const event = {
        clipboardData: { files: [new File(["x"], "shrunk.png", { type: "image/png" })] },
        preventDefault: vi.fn(),
      };
      const claimed = handlePaste!.call(
        plugin,
        view,
        event as unknown as ClipboardEvent,
        undefined as unknown as Slice,
      );
      expect(claimed).toBe(true);

      // The document is replaced with a single character while the
      // upload is in flight: the captured insert position (25) is now
      // out of range and the placeholder decoration is deleted with
      // the replaced range.
      const smallDoc = richSchema.node("doc", null, [richSchema.node("paragraph", null, [richSchema.text("x")])]);
      view.dispatch(view.state.tr.replaceWith(0, view.state.doc.content.size, smallDoc.content));

      xhrFor("shrunk.png").respondJson({ hash: "shrunk", name: "shrunk.png", url: "/blob/shrunk.png" });

      const alts: string[] = [];
      await vi.waitFor(() => {
        alts.length = 0;
        view.state.doc.descendants((node) => {
          if (node.type.name === "image") alts.push(String(node.attrs.alt));
          return true;
        });
        expect(alts).toEqual(["shrunk.png"]);
      });
      // Neither an upload failure nor an insertion failure was logged:
      // the upload succeeded and the image landed.
      expect(warnSpy).not.toHaveBeenCalled();
    } finally {
      view.destroy();
      container.remove();
      vi.restoreAllMocks();
      vi.unstubAllGlobals();
    }
  });
});

// ============================================================================
// Progress, cancel and retry (#26191)
// ============================================================================

// Oracle: the acceptance of #26191 — an upload shows live progress,
// cancel stops it without inserting a broken image node, and retry with
// the same file succeeds after a simulated failure.
describe("upload progress, cancel and retry (#26191)", () => {
  const plugin = createImageUploadPlugin(richSchema);
  if (!plugin) throw new Error("rich schema must have an image node");
  const handlePaste = plugin.props.handlePaste;
  if (!handlePaste) throw new Error("plugin must define a paste handler");

  let view: EditorView | null = null;
  let container: HTMLElement | null = null;

  function createView(): EditorView {
    container = document.createElement("div");
    document.body.appendChild(container);
    const doc = richSchema.node("doc", null, [richSchema.node("paragraph")]);
    const state = EditorState.create({ schema: richSchema, doc, plugins: [plugin!] });
    view = new EditorView(container, { state });
    return view;
  }

  function imageAlts(v: EditorView): string[] {
    const alts: string[] = [];
    v.state.doc.descendants((node) => {
      if (node.type.name === "image") alts.push(String(node.attrs.alt));
      return true;
    });
    return alts;
  }

  function paste(v: EditorView, files: File[]): void {
    const event = { clipboardData: { files }, preventDefault: vi.fn() };
    const result = handlePaste!.call(plugin!, v, event as unknown as ClipboardEvent, undefined as unknown as Slice);
    expect(result).toBe(true);
  }

  function placeholder(): HTMLElement | null {
    return container!.querySelector(".image-upload-placeholder");
  }

  beforeEach(() => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    installFakeXHR();
  });

  afterEach(() => {
    view?.destroy();
    view = null;
    container?.remove();
    container = null;
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("shows live progress in the placeholder while uploading", async () => {
    const v = createView();
    paste(v, [new File(["data"], "progress.png", { type: "image/png" })]);
    const xhr = xhrFor("progress.png");

    xhr.progress(1, 4);
    const el = placeholder();
    expect(el).not.toBeNull();
    expect(el!.querySelector(".image-upload-progress-label")?.textContent).toBe("25%");
    const bar = el!.querySelector<HTMLElement>(".image-upload-progress-bar");
    expect(bar?.style.width).toBe("25%");

    xhr.progress(4, 4);
    expect(el!.querySelector(".image-upload-progress-label")?.textContent).toBe("100%");

    xhr.respondJson({ hash: "progress", name: "progress.png", url: "/blob/progress.png" });
    await vi.waitFor(() => {
      expect(imageAlts(v)).toEqual(["progress.png"]);
    });
    expect(placeholder()).toBeNull();
  });

  it("cancel stops the upload without inserting an image and without a failure warning", async () => {
    const v = createView();
    paste(v, [new File(["data"], "cancel.png", { type: "image/png" })]);
    const xhr = xhrFor("cancel.png");

    const cancelButton = placeholder()?.querySelector<HTMLButtonElement>(".image-upload-cancel");
    expect(cancelButton).not.toBeNull();
    cancelButton!.click();

    expect(xhr.aborted).toBe(true);
    await vi.waitFor(() => {
      expect(placeholder()).toBeNull();
    });
    expect(imageAlts(v)).toEqual([]);
    expect(console.warn).not.toHaveBeenCalled();
  });

  it("retry with the same file succeeds after a simulated failure", async () => {
    const v = createView();
    paste(v, [new File(["data"], "retry.png", { type: "image/png" })]);
    xhrFor("retry.png").failNetwork();

    // The failure leaves a retry surface instead of silently dropping
    // the upload, and inserts nothing.
    await vi.waitFor(() => {
      expect(placeholder()?.classList.contains("image-upload-placeholder-failed")).toBe(true);
    });
    expect(imageAlts(v)).toEqual([]);
    expect(console.warn).toHaveBeenCalledTimes(1);

    placeholder()!.querySelector<HTMLButtonElement>(".image-upload-retry")!.click();
    expect(FakeXMLHttpRequest.instances).toHaveLength(2);
    const second = FakeXMLHttpRequest.instances[1];
    expect(second.fileName()).toBe("retry.png");
    second.respondJson({ hash: "retry", name: "retry.png", url: "/blob/retry.png" });

    await vi.waitFor(() => {
      expect(imageAlts(v)).toEqual(["retry.png"]);
    });
    expect(placeholder()).toBeNull();
  });

  it("remove dismisses a failed upload without inserting", async () => {
    const v = createView();
    paste(v, [new File(["data"], "dismiss.png", { type: "image/png" })]);
    xhrFor("dismiss.png").failNetwork();

    await vi.waitFor(() => {
      expect(placeholder()?.classList.contains("image-upload-placeholder-failed")).toBe(true);
    });
    placeholder()!.querySelector<HTMLButtonElement>(".image-upload-remove")!.click();
    expect(placeholder()).toBeNull();
    expect(imageAlts(v)).toEqual([]);
    expect(FakeXMLHttpRequest.instances).toHaveLength(1);
  });
});
