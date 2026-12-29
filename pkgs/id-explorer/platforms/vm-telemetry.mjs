/**
 * Option 3: Guaranteed-Zero-Impact Opt-In Host Telemetry ABI (`id.vm-telemetry/v1`).
 *
 * Portable pure ESM (Node, Browser, Cloudflare Workers `workerd` — zero `node:*`,
 * zero `eval`, zero ambient clocks/randomness).
 *
 * Zero-impact contract:
 *   - Host imports (`env.id_telemetry_v1` on WASM-4 / MicroW8) are ONLY attached
 *     when a guest module explicitly declares them.
 *   - Uxn device port `0xF0..0xFF` remains denied by default unless explicitly
 *     enabled by cartridge/session opt-in.
 *   - Fantasy-console `"@IDTV1:"` parsing is strictly read-only over existing
 *     trace buffers and never mutates VM state or `getDiagnostics()`.
 */

export const TELEMETRY_SCHEMA = "id.vm-telemetry/v1";
export const MAX_TELEMETRY_EVENTS = 64;
export const MAX_TRACE_LINE_LENGTH = 256;
export const TELEMETRY_TRACE_PREFIX = "@IDTV1:";

export const TELEMETRY_KINDS = Object.freeze([
  "score",
  "level",
  "checkpoint",
  "finish",
  "match",
]);

const TELEMETRY_KIND_SET = new Set(TELEMETRY_KINDS);
const SAFE_INT_RE = /^[+-]?\d{1,16}$/;

/**
 * Decode numeric kind code (`0..4`) or string kind into a canonical kind string.
 * Returns `null` for unknown kinds.
 */
export function decodeTelemetryKind(kind) {
  if (typeof kind === "number") {
    if (!Number.isInteger(kind) || kind < 0 || kind >= TELEMETRY_KINDS.length) {
      return null;
    }
    return TELEMETRY_KINDS[kind];
  }
  if (typeof kind === "string") {
    const trimmed = kind.trim().toLowerCase();
    if (TELEMETRY_KIND_SET.has(trimmed)) {
      return trimmed;
    }
    if (SAFE_INT_RE.test(trimmed)) {
      const n = Number(trimmed);
      if (Number.isInteger(n) && n >= 0 && n < TELEMETRY_KINDS.length) {
        return TELEMETRY_KINDS[n];
      }
    }
  }
  return null;
}

/**
 * Decode a signed 64-bit integer split into `(valueLo, valueHi)` (32-bit lanes)
 * into a finite JS safe integer. Returns `null` if out of safe integer bounds.
 */
export function decodeTelemetryValue64(valueLo, valueHi = 0) {
  if (typeof valueLo !== "number" || !Number.isFinite(valueLo)) return null;
  if (typeof valueHi !== "number" || !Number.isFinite(valueHi)) return null;
  const hi = valueHi | 0;
  const lo = valueLo >>> 0;
  const combined = hi * 4294967296 + lo;
  if (!Number.isSafeInteger(combined)) return null;
  return combined;
}

function toSafeIntOrZero(v) {
  if (v === undefined || v === null) return 0;
  if (typeof v !== "number" || !Number.isSafeInteger(v)) return null;
  return Object.is(v, -0) ? 0 : v;
}

/**
 * Normalize and freeze a single canonical `id.vm-telemetry/v1` event record.
 * Returns `null` on invalid fields (fail-closed).
 */
export function normalizeTelemetryEvent(raw) {
  if (!raw || typeof raw !== "object") return null;
  const kind = decodeTelemetryKind(raw.kind);
  if (kind === null) return null;

  const frame = toSafeIntOrZero(raw.frame);
  if (frame === null || frame < 0) return null;

  const boardId = toSafeIntOrZero(raw.boardId);
  if (boardId === null || boardId < 0 || boardId > 0xffff) return null;

  if (typeof raw.value !== "number" || !Number.isSafeInteger(raw.value)) {
    return null;
  }

  const aux1 = toSafeIntOrZero(raw.aux1);
  const aux2 = toSafeIntOrZero(raw.aux2);
  const flags = toSafeIntOrZero(raw.flags);
  if (aux1 === null || aux2 === null || flags === null || flags < 0 || flags > 0xff) {
    return null;
  }

  return Object.freeze({
    frame,
    kind,
    boardId,
    value: Object.is(raw.value, -0) ? 0 : raw.value,
    aux1,
    aux2,
    flags,
  });
}

/**
 * Bounded event collector suitable for WASM host ABI imports (`wasm4`, `microw8`).
 */
export function createTelemetryCollector({ maxEvents = MAX_TELEMETRY_EVENTS } = {}) {
  const cap = Number.isInteger(maxEvents) && maxEvents >= 0
    ? Math.min(maxEvents, MAX_TELEMETRY_EVENTS)
    : MAX_TELEMETRY_EVENTS;
  const events = [];

  function push(raw) {
    if (events.length >= cap) return false;
    const ev = normalizeTelemetryEvent(raw);
    if (!ev) return false;
    events.push(ev);
    return true;
  }

  function pushAbiCall(frame, kindCode, boardId, valueLo, valueHi = 0, aux1 = 0, aux2 = 0, flags = 0) {
    if (events.length >= cap) return false;
    const kind = decodeTelemetryKind(kindCode | 0);
    if (kind === null) return false;
    const value = decodeTelemetryValue64(valueLo | 0, valueHi | 0);
    if (value === null) return false;
    return push({
      frame: Math.max(0, frame | 0),
      kind,
      boardId: (boardId >>> 0) & 0xffff,
      value,
      aux1: aux1 | 0,
      aux2: aux2 | 0,
      flags: (flags >>> 0) & 0xff,
    });
  }

  function list() {
    return Object.freeze(events.slice());
  }

  function clear() {
    events.length = 0;
  }

  return Object.freeze({
    push,
    pushAbiCall,
    list,
    clear,
  });
}

function parseStrictIntToken(token) {
  const trimmed = token.trim();
  if (!SAFE_INT_RE.test(trimmed)) return null;
  const n = Number(trimmed);
  if (!Number.isSafeInteger(n)) return null;
  return n;
}

/**
 * Strictly parse a single read-only `"@IDTV1:"` trace line:
 *   `@IDTV1:<kind>,<boardId>,<value>[,<aux1>[,<aux2>[,<flags>[,<frame>]]]]`
 * Zero regex backtracking, strictly bounded length <= 256, fail-closed.
 */
export function parseTelemetryTraceLine(line, defaultFrame = 0) {
  if (typeof line !== "string") return null;
  if (line.length === 0 || line.length > MAX_TRACE_LINE_LENGTH) return null;
  if (!line.startsWith(TELEMETRY_TRACE_PREFIX)) return null;

  const body = line.slice(TELEMETRY_TRACE_PREFIX.length);
  if (body.length === 0) return null;

  const parts = body.split(",");
  if (parts.length < 3 || parts.length > 7) return null;

  const kind = decodeTelemetryKind(parts[0]);
  if (kind === null) return null;

  const boardId = parseStrictIntToken(parts[1]);
  const value = parseStrictIntToken(parts[2]);
  if (boardId === null || value === null) return null;

  const aux1 = parts.length >= 4 && parts[3].trim() !== "" ? parseStrictIntToken(parts[3]) : 0;
  const aux2 = parts.length >= 5 && parts[4].trim() !== "" ? parseStrictIntToken(parts[4]) : 0;
  const flags = parts.length >= 6 && parts[5].trim() !== "" ? parseStrictIntToken(parts[5]) : 0;
  const frame = parts.length >= 7 && parts[6].trim() !== ""
    ? parseStrictIntToken(parts[6])
    : (Number.isInteger(defaultFrame) && defaultFrame >= 0 ? defaultFrame : 0);

  if (aux1 === null || aux2 === null || flags === null || frame === null) return null;

  return normalizeTelemetryEvent({
    frame,
    kind,
    boardId,
    value,
    aux1,
    aux2,
    flags,
  });
}

/**
 * Extract canonical telemetry events from an array of trace strings (or `{ text, frame }` entries).
 * Strictly read-only, capped at `maxEvents`.
 */
export function extractTraceTelemetryEvents(
  traceEntries,
  { defaultFrame = 0, maxEvents = MAX_TELEMETRY_EVENTS } = {},
) {
  if (!Array.isArray(traceEntries) || traceEntries.length === 0) {
    return Object.freeze([]);
  }
  const cap = Number.isInteger(maxEvents) && maxEvents >= 0
    ? Math.min(maxEvents, MAX_TELEMETRY_EVENTS)
    : MAX_TELEMETRY_EVENTS;
  const out = [];
  for (let i = 0; i < traceEntries.length && out.length < cap; i++) {
    const entry = traceEntries[i];
    let text = null;
    let frame = defaultFrame;
    if (typeof entry === "string") {
      text = entry;
    } else if (entry && typeof entry === "object") {
      if (typeof entry.text === "string") text = entry.text;
      else if (typeof entry.message === "string") text = entry.message;
      if (Number.isInteger(entry.frame) && entry.frame >= 0) frame = entry.frame;
      else if (Number.isInteger(entry.frameCount) && entry.frameCount >= 0) frame = entry.frameCount;
    }
    if (typeof text !== "string") continue;
    const ev = parseTelemetryTraceLine(text, frame);
    if (ev) out.push(ev);
  }
  return Object.freeze(out);
}

/**
 * Collect canonical `id.vm-telemetry/v1` events from any adapter without mutating VM state.
 * Combines native opt-in ABI events (`adapter.getTelemetryEvents()`) and, when `includeTrace`
 * is true, read-only `"@IDTV1:"` lines from `adapter.getTraceEntries()`.
 */
export function collectAdapterTelemetryEvents(
  adapter,
  { defaultFrame = 0, includeTrace = true, maxEvents = MAX_TELEMETRY_EVENTS } = {},
) {
  if (!adapter || typeof adapter !== "object") {
    return Object.freeze([]);
  }
  const cap = Number.isInteger(maxEvents) && maxEvents >= 0
    ? Math.min(maxEvents, MAX_TELEMETRY_EVENTS)
    : MAX_TELEMETRY_EVENTS;
  const out = [];

  let effectiveFrame = Number.isInteger(defaultFrame) && defaultFrame >= 0 ? defaultFrame : 0;
  if (effectiveFrame === 0 && typeof adapter.getDiagnostics === "function") {
    try {
      const diag = adapter.getDiagnostics();
      if (diag && Number.isInteger(diag.frameCount) && diag.frameCount >= 0) {
        effectiveFrame = diag.frameCount;
      }
    } catch {
      // ignore read-only diagnostic probe failure
    }
  }

  if (typeof adapter.getTelemetryEvents === "function") {
    try {
      const nativeEvents = adapter.getTelemetryEvents();
      if (Array.isArray(nativeEvents)) {
        for (let i = 0; i < nativeEvents.length && out.length < cap; i++) {
          const ev = normalizeTelemetryEvent(nativeEvents[i]);
          if (ev) out.push(ev);
        }
      }
    } catch {
      // fail-closed
    }
  }

  if (includeTrace && out.length < cap && typeof adapter.getTraceEntries === "function") {
    try {
      const trace = adapter.getTraceEntries();
      const parsed = extractTraceTelemetryEvents(trace, {
        defaultFrame: effectiveFrame,
        maxEvents: cap - out.length,
      });
      for (let i = 0; i < parsed.length && out.length < cap; i++) {
        out.push(parsed[i]);
      }
    } catch {
      // fail-closed
    }
  }

  return Object.freeze(out);
}
