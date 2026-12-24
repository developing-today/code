// Streaming bounded body reader for Worker/DO handlers.
// Rejects malformed Content-Length headers and cancels chunked streams
// immediately upon crossing maxBytes so memory cannot spike before parsing.
const utf8 = new TextDecoder("utf-8", { fatal: true });

export class BoundedBodyError extends Error {
  constructor(status, code, message) {
    super(message);
    this.name = "BoundedBodyError";
    this.status = status;
    this.code = code;
  }
}

export async function readBoundedText(request, maxBytes, { allowEmpty = false } = {}) {
  const declared = request.headers.get("content-length");
  if (declared !== null) {
    const trimmed = declared.trim();
    if (!/^\d+$/.test(trimmed)) {
      throw new BoundedBodyError(413, "invalid_content_length", "Invalid Content-Length.");
    }
    const len = Number(trimmed);
    if (!Number.isSafeInteger(len) || len > maxBytes || (!allowEmpty && len === 0)) {
      throw new BoundedBodyError(413, "body_too_large", "Request body exceeds allowed size.");
    }
  }
  if (!request.body || typeof request.body.getReader !== "function") {
    const raw = await request.text();
    const encoded = new TextEncoder().encode(raw);
    if (encoded.byteLength > maxBytes || (!allowEmpty && encoded.byteLength === 0)) {
      throw new BoundedBodyError(413, "body_too_large", "Request body exceeds allowed size.");
    }
    return raw;
  }
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > maxBytes) {
      await reader.cancel().catch(() => {});
      throw new BoundedBodyError(413, "body_too_large", "Request body exceeds allowed size.");
    }
    chunks.push(value);
  }
  if (!allowEmpty && total === 0) {
    throw new BoundedBodyError(413, "body_empty", "Request body is empty.");
  }
  const merged = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  try {
    return utf8.decode(merged);
  } catch {
    throw new BoundedBodyError(400, "invalid_utf8", "Request body must be valid UTF-8.");
  }
}

export async function readBoundedJson(request, maxBytes) {
  const text = await readBoundedText(request, maxBytes, { allowEmpty: false });
  try {
    return JSON.parse(text);
  } catch {
    throw new BoundedBodyError(400, "invalid_json", "Invalid JSON.");
  }
}
