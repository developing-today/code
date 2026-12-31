/**
 * Live Debugger & Memory Inspector Panel (/try/system/debugger-panel.mjs).
 *
 * Pure ES module with zero DOM globals required at import time.
 * Uses `createElement` + `textContent` exclusively (zero `innerHTML`).
 *
 * Privacy & Telemetry Boundary:
 * - Strictly local UI inspection only.
 * - NEVER calls `buildDiagnosticSnapshot`, `sanitizeTelemetry`, `fetch`, or
 *   `navigator.sendBeacon`, and NEVER serializes ROM/RAM bytes or register
 *   dumps into telemetry.
 */

const DEFAULT_PAGE_SIZE = 256;
const MAX_PAGE_SIZE = 4096;
const SEARCH_CHUNK_SIZE = 4096;
const DEFAULT_THROTTLE_MS = 100;

/**
 * Format an unsigned integer as 0x-prefixed uppercase hex.
 */
export function formatHexAddress(value, minDigits = 4) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    return "—";
  }
  const intVal = Math.trunc(value);
  return `0x${intVal.toString(16).toUpperCase().padStart(minDigits, "0")}`;
}

/**
 * Parse a user address string (`0x100`, `$100`, or decimal `256`) or number,
 * clamping safely to `[0, Math.max(0, maxOffset)]`.
 */
export function parseAddressInput(raw, maxOffset = 0xffffffff) {
  const limit =
    typeof maxOffset === "number" && Number.isFinite(maxOffset) && maxOffset >= 0
      ? Math.trunc(maxOffset)
      : 0xffffffff;

  let parsed = NaN;
  if (typeof raw === "number") {
    if (!Number.isFinite(raw) || raw < 0 || !Number.isInteger(raw)) {
      return { ok: false, reason: "Address must be a non-negative integer." };
    }
    parsed = raw;
  } else if (typeof raw === "string") {
    const trimmed = raw.trim();
    if (!trimmed) {
      return { ok: false, reason: "Enter a hex (0x200, $200) or decimal address." };
    }
    if (/^0[xX][0-9a-fA-F]+$/.test(trimmed)) {
      parsed = Number.parseInt(trimmed.slice(2), 16);
    } else if (/^\$[0-9a-fA-F]+$/.test(trimmed)) {
      parsed = Number.parseInt(trimmed.slice(1), 16);
    } else if (/^[0-9]+$/.test(trimmed)) {
      parsed = Number.parseInt(trimmed, 10);
    } else {
      return { ok: false, reason: `Invalid address '${trimmed}'. Use 0xHEX, $HEX, or decimal.` };
    }
  } else {
    return { ok: false, reason: "Invalid address input." };
  }

  if (!Number.isSafeInteger(parsed) || parsed < 0) {
    return { ok: false, reason: "Address out of safe integer range." };
  }

  const address = Math.min(parsed, limit);
  return { ok: true, address, clamped: address !== parsed };
}

/**
 * Parse a single byte value (`0xFF`, `$FF`, 2-hex-digit `FF`, or decimal `0..255`).
 */
export function parseByteInput(raw) {
  let parsed = NaN;
  if (typeof raw === "number") {
    if (!Number.isInteger(raw) || raw < 0 || raw > 255) {
      return { ok: false, reason: "Byte value must be an integer between 0 and 255." };
    }
    return { ok: true, byte: raw };
  }
  if (typeof raw !== "string") {
    return { ok: false, reason: "Invalid byte value." };
  }
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: false, reason: "Enter a byte value (e.g. 0x2A or 42)." };
  }
  if (/^0[xX][0-9a-fA-F]{1,2}$/.test(trimmed)) {
    parsed = Number.parseInt(trimmed.slice(2), 16);
  } else if (/^\$[0-9a-fA-F]{1,2}$/.test(trimmed)) {
    parsed = Number.parseInt(trimmed.slice(1), 16);
  } else if (/^[0-9]{1,3}$/.test(trimmed)) {
    parsed = Number.parseInt(trimmed, 10);
  } else if (/^[0-9a-fA-F]{2}$/.test(trimmed)) {
    parsed = Number.parseInt(trimmed, 16);
  } else {
    return { ok: false, reason: `Invalid byte '${trimmed}'. Use 0x00..0xFF or 0..255.` };
  }
  if (!Number.isInteger(parsed) || parsed < 0 || parsed > 255) {
    return { ok: false, reason: `Byte value out of range (0..255): '${trimmed}'.` };
  }
  return { ok: true, byte: parsed };
}

/**
 * Write a single byte to an adapter if it exposes `writeMemory`, `poke`, or `setMemory`.
 * Never throws; returns `{ ok: false, readOnly: true, reason }` on read-only adapters.
 */
export function pokeAdapterMemory(adapter, rawAddr, rawByte, memorySize = 0xffffffff) {
  const maxOff = memorySize > 0 ? memorySize - 1 : 0xffffffff;
  const addrRes = parseAddressInput(rawAddr, maxOff);
  if (!addrRes.ok) {
    return { ok: false, readOnly: false, reason: addrRes.reason };
  }
  if (addrRes.clamped) {
    return {
      ok: false,
      readOnly: false,
      reason: `Address out of bounds (max ${formatHexAddress(maxOff)}).`,
    };
  }
  const byteRes = parseByteInput(rawByte);
  if (!byteRes.ok) {
    return { ok: false, readOnly: false, reason: byteRes.reason };
  }
  if (!adapter || typeof adapter !== "object") {
    return { ok: false, readOnly: true, reason: "No active adapter loaded." };
  }
  const writeFn =
    typeof adapter.writeMemory === "function"
      ? (a, b) => adapter.writeMemory(a, b)
      : typeof adapter.poke === "function"
        ? (a, b) => adapter.poke(a, b)
        : typeof adapter.setMemory === "function"
          ? (a, b) => adapter.setMemory(a, b)
          : null;
  if (!writeFn) {
    return {
      ok: false,
      readOnly: true,
      reason: "Active adapter memory is read-only (no writeMemory/poke hook).",
    };
  }
  try {
    const res = writeFn(addrRes.address, byteRes.byte);
    if (res === false) {
      return {
        ok: false,
        readOnly: true,
        reason: "Memory write rejected by adapter (read-only or invalid address).",
      };
    }
    if (res && res.ok === false) {
      return {
        ok: false,
        readOnly: Boolean(res.readOnly),
        reason: res.reason || res.code || "Memory write rejected by adapter.",
      };
    }
    return { ok: true, address: addrRes.address, byte: byteRes.byte };
  } catch (err) {
    return {
      ok: false,
      readOnly: false,
      reason: err instanceof Error ? err.message : "Memory write failed.",
    };
  }
}

/**
 * Format a byte buffer into 16-byte-per-row hex + printable ASCII lines.
 * Non-printable bytes (< 0x20 or > 0x7E) render as `.`.
 */
export function formatHexDump(bytes, baseOffset = 0, bytesPerRow = 16) {
  if (!bytes || typeof bytes.length !== "number" || bytes.length === 0) {
    return [];
  }
  const width = Math.max(1, Math.min(64, Math.trunc(bytesPerRow) || 16));
  const base =
    typeof baseOffset === "number" && Number.isFinite(baseOffset) && baseOffset >= 0
      ? Math.trunc(baseOffset)
      : 0;
  const maxAddr = base + bytes.length;
  const addrDigits = maxAddr > 0xffff ? (maxAddr > 0xffffff ? 8 : 6) : 4;

  const lines = [];
  for (let i = 0; i < bytes.length; i += width) {
    const rowOffset = base + i;
    const addressHex = rowOffset.toString(16).toUpperCase().padStart(addrDigits, "0");
    const hexParts = [];
    let ascii = "";
    for (let col = 0; col < width; col += 1) {
      const idx = i + col;
      if (idx < bytes.length) {
        const b = bytes[idx] & 0xff;
        hexParts.push(b.toString(16).toUpperCase().padStart(2, "0"));
        ascii += b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : ".";
      } else {
        hexParts.push("  ");
        ascii += " ";
      }
    }
    const hexCols = hexParts.join(" ");
    lines.push({
      offset: rowOffset,
      addressHex,
      hexCols,
      ascii,
      line: `${addressHex}: ${hexCols}  |${ascii}|`,
    });
  }
  return lines;
}

/**
 * Parse a memory search query as hex byte sequence (e.g. "A9 01", "0xA9 0x01",
 * "0xA901") or fallback to UTF-8/ASCII bytes.
 */
export function parseSearchPattern(query) {
  if (typeof query !== "string") {
    return { ok: false, reason: "Search query must be a string." };
  }
  const trimmed = query.trim();
  if (!trimmed) {
    return { ok: false, reason: "Enter hex bytes (e.g. A9 01) or ASCII text to search." };
  }

  // Single 0x- or $-prefixed even-length hex string (e.g. 0xA901 or $DEADBEEF)
  if (/^(?:0[xX]|\$)(?:[0-9a-fA-F]{2})+$/.test(trimmed)) {
    const hex = trimmed.startsWith("$") ? trimmed.slice(1) : trimmed.slice(2);
    const out = new Uint8Array(hex.length / 2);
    for (let i = 0; i < out.length; i += 1) {
      out[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
    }
    return { ok: true, mode: "hex", bytes: out };
  }

  // Whitespace-separated 2-hex-digit tokens (e.g. "A9 01 FF" or "0xA9 0x01")
  const tokens = trimmed.split(/\s+/);
  const hexTokenRe = /^(?:0[xX]|\$)?[0-9a-fA-F]{2}$/;
  const hasHexPrefix = tokens.some((t) => /^(?:0[xX]|\$)/.test(t));
  const looksLikeHexPairList =
    tokens.length > 0 &&
    tokens.every((t) => hexTokenRe.test(t)) &&
    (tokens.length >= 2 || hasHexPrefix || /[0-9]/.test(tokens[0]));

  if (looksLikeHexPairList) {
    const out = new Uint8Array(tokens.length);
    for (let i = 0; i < tokens.length; i += 1) {
      const clean = tokens[i].replace(/^(?:0[xX]|\$)/, "");
      out[i] = Number.parseInt(clean, 16);
    }
    return { ok: true, mode: "hex", bytes: out };
  }

  // Fallback: UTF-8 / ASCII text search
  const encoder = new TextEncoder();
  const bytes = encoder.encode(trimmed);
  if (bytes.length === 0) {
    return { ok: false, reason: "Empty search pattern." };
  }
  return { ok: true, mode: "ascii", bytes };
}

/**
 * Search `[0, memorySize)` in bounded overlapping chunks using `readMemory(offset, len)`.
 * Returns `{ ok, mode, matches, truncated, reason? }`.
 */
export function searchMemoryBytes(readMemory, memorySize, query, maxResults = 32) {
  const parsed = parseSearchPattern(query);
  if (!parsed.ok) {
    return { ok: false, mode: null, matches: [], truncated: false, reason: parsed.reason };
  }

  const total =
    typeof memorySize === "number" && Number.isFinite(memorySize) && memorySize > 0
      ? Math.trunc(memorySize)
      : 0;
  const cap = Math.max(1, Math.min(256, Math.trunc(maxResults) || 32));
  if (typeof readMemory !== "function" || total === 0) {
    return { ok: true, mode: parsed.mode, matches: [], truncated: false };
  }

  const needle = parsed.bytes;
  if (needle.length > total) {
    return { ok: true, mode: parsed.mode, matches: [], truncated: false };
  }

  const matches = [];
  let truncated = false;
  const overlap = needle.length - 1;
  const step = Math.max(1, SEARCH_CHUNK_SIZE - overlap);

  for (let chunkStart = 0; chunkStart < total; chunkStart += step) {
    const reqLen = Math.min(SEARCH_CHUNK_SIZE, total - chunkStart);
    let chunk = null;
    try {
      chunk = readMemory(chunkStart, reqLen);
    } catch {
      break;
    }
    if (!chunk || typeof chunk.length !== "number" || chunk.length < needle.length) {
      if (chunkStart + reqLen >= total) break;
      continue;
    }

    const lastCandidate = chunk.length - needle.length;
    for (let i = 0; i <= lastCandidate; i += 1) {
      let matched = true;
      for (let j = 0; j < needle.length; j += 1) {
        if ((chunk[i + j] & 0xff) !== needle[j]) {
          matched = false;
          break;
        }
      }
      if (matched) {
        const absOffset = chunkStart + i;
        if (matches.length === 0 || matches[matches.length - 1] < absOffset) {
          if (matches.length >= cap) {
            truncated = true;
            return { ok: true, mode: parsed.mode, matches, truncated };
          }
          matches.push(absOffset);
        }
      }
    }
    if (chunkStart + reqLen >= total) break;
  }

  return { ok: true, mode: parsed.mode, matches, truncated };
}

/**
 * Simple PC breakpoint store supporting add/remove/toggle/has/list/clear.
 */
export function createBreakpointStore() {
  const entries = new Map();

  function normalize(addr) {
    if (typeof addr !== "number" || !Number.isSafeInteger(addr) || addr < 0) {
      return null;
    }
    return addr;
  }

  return {
    add(addr) {
      const n = normalize(addr);
      if (n === null) return { ok: false, reason: "Invalid breakpoint address." };
      entries.set(n, { address: n, enabled: true });
      return { ok: true, address: n };
    },
    remove(addr) {
      const n = normalize(addr);
      if (n === null) return false;
      return entries.delete(n);
    },
    toggle(addr) {
      const n = normalize(addr);
      if (n === null) return null;
      const item = entries.get(n);
      if (!item) return null;
      item.enabled = !item.enabled;
      return item.enabled;
    },
    has(addr) {
      const n = normalize(addr);
      if (n === null) return false;
      const item = entries.get(n);
      return Boolean(item && item.enabled);
    },
    hasEntry(addr) {
      const n = normalize(addr);
      if (n === null) return false;
      return entries.has(n);
    },
    clear() {
      entries.clear();
    },
    list() {
      const out = [];
      for (const item of entries.values()) {
        if (item.enabled) out.push(item.address);
      }
      out.sort((a, b) => a - b);
      return out;
    },
    entries() {
      return Array.from(entries.values())
        .map((e) => ({ address: e.address, enabled: e.enabled }))
        .sort((a, b) => a.address - b.address);
    },
  };
}

/**
 * Safely inspect an adapter using the optional Live Debug Contract
 * (`getDebugState`, `readMemory`, `getVramSnapshot`) plus `getFrame`.
 * Never throws if any method is missing or returns malformed data.
 */
export function readAdapterDebugSnapshot(adapter, { offset = 0, length = DEFAULT_PAGE_SIZE } = {}) {
  let debugState = null;
  if (adapter && typeof adapter.getDebugState === "function") {
    try {
      const raw = adapter.getDebugState();
      if (raw && typeof raw === "object") {
        debugState = raw;
      }
    } catch {
      debugState = null;
    }
  }

  const memorySize =
    debugState && Number.isInteger(debugState.memorySize) && debugState.memorySize >= 0
      ? debugState.memorySize
      : 0;
  const pageLen = Math.max(1, Math.min(MAX_PAGE_SIZE, Math.trunc(length) || DEFAULT_PAGE_SIZE));
  const rawOffset =
    typeof offset === "number" && Number.isFinite(offset) && offset >= 0 ? Math.trunc(offset) : 0;
  const safeOffset = memorySize > 0 ? Math.min(rawOffset, Math.max(0, memorySize - 1)) : 0;

  let memoryBytes = null;
  if (adapter && typeof adapter.readMemory === "function") {
    try {
      const readLen = memorySize > 0 ? Math.min(pageLen, Math.max(0, memorySize - safeOffset)) : pageLen;
      const rawMem = readLen > 0 ? adapter.readMemory(safeOffset, readLen) : new Uint8Array(0);
      if (rawMem instanceof Uint8Array) {
        memoryBytes = rawMem;
      } else if (ArrayBuffer.isView(rawMem)) {
        memoryBytes = new Uint8Array(rawMem.buffer, rawMem.byteOffset, rawMem.byteLength);
      }
    } catch {
      memoryBytes = null;
    }
  }

  let vram = null;
  if (adapter && typeof adapter.getVramSnapshot === "function") {
    try {
      const rawVram = adapter.getVramSnapshot();
      if (rawVram && typeof rawVram === "object") {
        vram = {
          width: Number.isInteger(rawVram.width) ? rawVram.width : null,
          height: Number.isInteger(rawVram.height) ? rawVram.height : null,
          pixelBytes: rawVram.pixels && typeof rawVram.pixels.byteLength === "number"
            ? rawVram.pixels.byteLength
            : null,
          paletteSize: Array.isArray(rawVram.palette) ? rawVram.palette.length : null,
          vramSize:
            Number.isInteger(debugState?.vramSize) && debugState.vramSize >= 0
              ? debugState.vramSize
              : null,
          source: "vram-snapshot",
        };
      }
    } catch {
      vram = null;
    }
  }

  if (!vram && adapter && typeof adapter.getFrame === "function") {
    try {
      const frame = adapter.getFrame();
      if (frame && typeof frame === "object" && (frame.width || frame.height)) {
        vram = {
          width: Number.isInteger(frame.width) ? frame.width : null,
          height: Number.isInteger(frame.height) ? frame.height : null,
          pixelBytes: frame.rgba && typeof frame.rgba.byteLength === "number"
            ? frame.rgba.byteLength
            : null,
          paletteSize: null,
          vramSize:
            Number.isInteger(debugState?.vramSize) && debugState.vramSize >= 0
              ? debugState.vramSize
              : null,
          format: typeof frame.format === "string" ? frame.format : "rgba",
          source: "framebuffer",
        };
      }
    } catch {
      vram = null;
    }
  }

  return {
    supported: Boolean(debugState || memoryBytes),
    debugState,
    memoryBytes,
    memoryOffset: safeOffset,
    memorySize,
    vram,
  };
}

/**
 * Stateful debugger controller usable in both browser (`system.mjs`) and Node tests.
 */
export function createDebuggerController({
  open = false,
  pageSize = DEFAULT_PAGE_SIZE,
  throttleMs = DEFAULT_THROTTLE_MS,
} = {}) {
  const breakpoints = createBreakpointStore();
  const state = {
    open: Boolean(open),
    memOffset: 0,
    pageSize: Math.max(16, Math.min(MAX_PAGE_SIZE, Math.trunc(pageSize) || DEFAULT_PAGE_SIZE)),
    throttleMs: Math.max(16, Math.trunc(throttleMs) || DEFAULT_THROTTLE_MS),
    lastHitBp: null,
    lastRefreshMs: 0,
    searchQuery: "",
    searchMode: null,
    searchResults: [],
    searchTruncated: false,
    searchError: null,
    jumpError: null,
    bpError: null,
    pokeStatus: null,
    pokeError: null,
  };

  return {
    breakpoints,
    get state() {
      return state;
    },
    setOpen(flag) {
      state.open = Boolean(flag);
      return state.open;
    },
    toggleOpen() {
      state.open = !state.open;
      return state.open;
    },
    resetForSystem() {
      state.memOffset = 0;
      state.lastHitBp = null;
      state.searchResults = [];
      state.searchTruncated = false;
      state.searchError = null;
      state.jumpError = null;
      state.bpError = null;
      state.pokeStatus = null;
      state.pokeError = null;
    },
    clearHit() {
      state.lastHitBp = null;
    },
    shouldRefreshNow(nowMs, force = false) {
      if (force) {
        state.lastRefreshMs = nowMs;
        return true;
      }
      if (!state.open) return false;
      if (nowMs - state.lastRefreshMs < state.throttleMs) {
        return false;
      }
      state.lastRefreshMs = nowMs;
      return true;
    },
    jumpTo(rawInput, memorySize = 0xffffffff) {
      const maxOff = memorySize > 0 ? memorySize - 1 : 0;
      const res = parseAddressInput(rawInput, maxOff);
      if (!res.ok) {
        state.jumpError = res.reason;
        return res;
      }
      state.jumpError = null;
      state.memOffset = res.address;
      return res;
    },
    prevPage() {
      state.jumpError = null;
      state.memOffset = Math.max(0, state.memOffset - state.pageSize);
      return state.memOffset;
    },
    nextPage(memorySize = 0) {
      state.jumpError = null;
      if (memorySize <= state.pageSize) {
        state.memOffset = 0;
        return 0;
      }
      const maxStart = Math.max(0, memorySize - state.pageSize);
      state.memOffset = Math.min(maxStart, state.memOffset + state.pageSize);
      return state.memOffset;
    },
    addBreakpoint(rawInput) {
      const res = parseAddressInput(rawInput, 0xffffffff);
      if (!res.ok) {
        state.bpError = res.reason;
        return res;
      }
      state.bpError = null;
      return breakpoints.add(res.address);
    },
    removeBreakpoint(addr) {
      if (state.lastHitBp === addr) state.lastHitBp = null;
      return breakpoints.remove(addr);
    },
    toggleBreakpoint(addr) {
      return breakpoints.toggle(addr);
    },
    clearBreakpoints() {
      state.lastHitBp = null;
      state.bpError = null;
      breakpoints.clear();
    },
    search(adapter, query) {
      state.searchQuery = typeof query === "string" ? query : "";
      const snap = readAdapterDebugSnapshot(adapter, { offset: 0, length: 1 });
      if (!adapter || typeof adapter.readMemory !== "function" || snap.memorySize === 0) {
        state.searchResults = [];
        state.searchTruncated = false;
        state.searchMode = null;
        state.searchError = "Memory inspection unavailable for active adapter.";
        return { ok: false, matches: [], reason: state.searchError };
      }
      const res = searchMemoryBytes(
        (off, len) => adapter.readMemory(off, len),
        snap.memorySize,
        state.searchQuery,
      );
      if (!res.ok) {
        state.searchError = res.reason;
        state.searchResults = [];
        state.searchTruncated = false;
        state.searchMode = null;
        return res;
      }
      state.searchError = null;
      state.searchMode = res.mode;
      state.searchResults = res.matches;
      state.searchTruncated = res.truncated;
      if (res.matches.length > 0) {
        state.memOffset = res.matches[0];
      }
      return res;
    },
    checkBreakpointHit(adapter) {
      if (breakpoints.list().length === 0) {
        return { hit: false, pc: null };
      }
      if (!adapter || typeof adapter.getDebugState !== "function") {
        return { hit: false, pc: null };
      }
      let dbg = null;
      try {
        dbg = adapter.getDebugState();
      } catch {
        return { hit: false, pc: null };
      }
      const pc = dbg && Number.isInteger(dbg.pc) ? dbg.pc : null;
      if (pc !== null && breakpoints.has(pc)) {
        state.lastHitBp = pc;
        return { hit: true, pc };
      }
      return { hit: false, pc };
    },
    poke(adapter, rawAddr, rawByte) {
      const snap = readAdapterDebugSnapshot(adapter, { offset: 0, length: 1 });
      const res = pokeAdapterMemory(
        adapter,
        rawAddr,
        rawByte,
        snap.memorySize > 0 ? snap.memorySize : 0xffffffff,
      );
      if (!res.ok) {
        state.pokeError = res.reason;
        state.pokeStatus = null;
        return res;
      }
      state.pokeError = null;
      state.pokeStatus = `Wrote 0x${res.byte.toString(16).toUpperCase().padStart(2, "0")} to ${formatHexAddress(res.address)}`;
      if (
        res.address < state.memOffset ||
        res.address >= state.memOffset + state.pageSize
      ) {
        state.memOffset = res.address;
      }
      return res;
    },
    getViewModel(adapter, { running = false, systemName = "", stepMode = "frame" } = {}) {
      const snapshot = readAdapterDebugSnapshot(adapter, {
        offset: state.memOffset,
        length: state.pageSize,
      });
      return {
        open: state.open,
        running: Boolean(running),
        systemName,
        stepMode: typeof stepMode === "string" ? stepMode : "frame",
        supported: snapshot.supported,
        debugState: snapshot.debugState,
        memoryBytes: snapshot.memoryBytes,
        memoryOffset: snapshot.memoryOffset,
        memorySize: snapshot.memorySize,
        pageSize: state.pageSize,
        vram: snapshot.vram,
        breakpoints: breakpoints.entries(),
        lastHitBp: state.lastHitBp,
        searchQuery: state.searchQuery,
        searchMode: state.searchMode,
        searchResults: state.searchResults,
        searchTruncated: state.searchTruncated,
        searchError: state.searchError,
        jumpError: state.jumpError,
        bpError: state.bpError,
        pokeStatus: state.pokeStatus,
        pokeError: state.pokeError,
      };
    },
  };
}

function formatFlagEntryValue(v) {
  if (typeof v === "boolean") return v ? "1" : "0";
  if (typeof v === "number" && Number.isFinite(v)) {
    return String(v);
  }
  if (v === null || v === undefined) return "—";
  if (typeof v === "object") {
    if (Array.isArray(v)) {
      return v.length === 0 ? "[]" : `[${v.map(formatFlagEntryValue).join(",")}]`;
    }
    const entries = Object.entries(v);
    if (entries.length === 0) return "—";
    return entries.map(([k, val]) => `${k}=${formatFlagEntryValue(val)}`).join(" ");
  }
  return String(v);
}

/**
 * Format CPU flags (plain object map, number, string, or empty) into a
 * human-readable string, never returning `"[object Object]"`.
 */
export function formatFlagsValue(flags) {
  if (flags === null || flags === undefined) return "—";
  if (typeof flags === "object") {
    if (Array.isArray(flags)) {
      return flags.length === 0 ? "—" : flags.map(formatFlagEntryValue).join(" ");
    }
    const entries = Object.entries(flags);
    if (entries.length === 0) return "—";
    return entries.map(([k, v]) => `${k}=${formatFlagEntryValue(v)}`).join(" ");
  }
  return formatRegValue(flags);
}

function formatRegValue(val) {
  if (typeof val === "number" && Number.isFinite(val)) {
    if (Number.isInteger(val) && val >= 0) {
      const digits = val > 0xffff ? 8 : val > 0xff ? 4 : 2;
      return `0x${val.toString(16).toUpperCase().padStart(digits, "0")}`;
    }
    return String(val);
  }
  if (typeof val === "boolean") return val ? "1" : "0";
  if (val === null || val === undefined) return "—";
  if (typeof val === "object") return formatFlagsValue(val);
  return String(val);
}

/**
 * Render the Live Debugger & Memory Inspector DOM tree using ONLY
 * `doc.createElement` and `textContent` (zero `innerHTML`).
 */
export function renderDebuggerDom(viewModel, doc, handlers = {}) {
  const vm = viewModel || {};
  const details = doc.createElement("details");
  details.className = "debugger-drawer";
  details.setAttribute("data-debugger-panel", "true");
  if (vm.open) {
    details.open = true;
    details.setAttribute("open", "");
  }
  details.addEventListener("toggle", () => {
    if (typeof handlers.onToggleOpen === "function") {
      handlers.onToggleOpen(Boolean(details.open));
    }
  });

  const summary = doc.createElement("summary");
  summary.className = "dbg-summary";
  const summaryTitle = doc.createElement("span");
  summaryTitle.textContent = "Live Debugger & Memory Inspector";
  summary.appendChild(summaryTitle);

  const badge = doc.createElement("span");
  badge.className = "dbg-state-badge";
  if (vm.lastHitBp !== null && vm.lastHitBp !== undefined) {
    badge.setAttribute("data-dbg-state", "breakpoint");
    badge.textContent = `BP ${formatHexAddress(vm.lastHitBp)}`;
  } else if (vm.running) {
    badge.setAttribute("data-dbg-state", "running");
    badge.textContent = "Running (live)";
  } else {
    badge.setAttribute("data-dbg-state", "paused");
    badge.textContent = "Paused";
  }
  summary.appendChild(badge);
  details.appendChild(summary);

  const body = doc.createElement("div");
  body.className = "dbg-body";

  // 1. Execution toolbar (usable concurrently while playing or stepping)
  const execBar = doc.createElement("div");
  execBar.className = "dbg-exec-bar";
  execBar.setAttribute("role", "toolbar");
  execBar.setAttribute("aria-label", "Debugger execution controls");

  const runBtn = doc.createElement("button");
  runBtn.type = "button";
  runBtn.className = "dbg-btn";
  runBtn.setAttribute("data-dbg-action", "run");
  runBtn.textContent = vm.running ? "Running" : "Resume";
  runBtn.addEventListener("click", () => handlers.onRun?.());
  execBar.appendChild(runBtn);

  const pauseBtn = doc.createElement("button");
  pauseBtn.type = "button";
  pauseBtn.className = "dbg-btn";
  pauseBtn.setAttribute("data-dbg-action", "pause");
  pauseBtn.textContent = "Pause";
  pauseBtn.addEventListener("click", () => handlers.onPause?.());
  execBar.appendChild(pauseBtn);

  const stepFrameBtn = doc.createElement("button");
  stepFrameBtn.type = "button";
  stepFrameBtn.className = "dbg-btn";
  stepFrameBtn.setAttribute("data-dbg-action", "step");
  stepFrameBtn.textContent = "Step Frame";
  stepFrameBtn.title = "Step 1 frame (F10)";
  stepFrameBtn.addEventListener("click", () => {
    if (typeof handlers.onStepFrame === "function") handlers.onStepFrame();
    else handlers.onStep?.();
  });
  execBar.appendChild(stepFrameBtn);

  const stepInstrBtn = doc.createElement("button");
  stepInstrBtn.type = "button";
  stepInstrBtn.className = "dbg-btn";
  stepInstrBtn.setAttribute("data-dbg-action", "step-instr");
  stepInstrBtn.textContent = "Step Instr";
  const canStepInstr = vm.stepMode === "instruction";
  stepInstrBtn.disabled = !canStepInstr;
  stepInstrBtn.title = canStepInstr
    ? "Step 1 CPU instruction (F11)"
    : "Instruction stepping is only supported on instruction-mode VMs";
  stepInstrBtn.addEventListener("click", () => handlers.onStepInstr?.());
  execBar.appendChild(stepInstrBtn);

  body.appendChild(execBar);

  if (!vm.supported) {
    const emptyNote = doc.createElement("p");
    emptyNote.className = "dbg-note";
    emptyNote.textContent =
      "Live debug state is not exposed by this adapter yet (play/step controls still active).";
    body.appendChild(emptyNote);
    details.appendChild(body);
    return details;
  }

  // 2. CPU Registers & State
  const regSection = doc.createElement("section");
  regSection.className = "dbg-section";
  const regHeading = doc.createElement("h3");
  regHeading.textContent = "CPU Registers & State";
  regSection.appendChild(regHeading);

  const dl = doc.createElement("dl");
  dl.className = "dbg-registers";
  const dbg = vm.debugState || {};
  const coreFields = [
    ["PC", dbg.pc !== undefined ? formatHexAddress(dbg.pc) : "—"],
    ["SP", dbg.sp !== undefined ? formatHexAddress(dbg.sp) : "—"],
    ["Flags", dbg.flags !== undefined ? formatFlagsValue(dbg.flags) : "—"],
    ["Cycles", Number.isInteger(dbg.cycleCount) ? String(dbg.cycleCount) : "—"],
    ["Frames", Number.isInteger(dbg.frameCount) ? String(dbg.frameCount) : "—"],
  ];
  for (const [k, v] of coreFields) {
    const item = doc.createElement("div");
    item.className = "dbg-reg-item";
    const dt = doc.createElement("dt");
    dt.textContent = k;
    const dd = doc.createElement("dd");
    dd.textContent = v;
    item.appendChild(dt);
    item.appendChild(dd);
    dl.appendChild(item);
  }
  if (dbg.registers && typeof dbg.registers === "object") {
    for (const [regName, regVal] of Object.entries(dbg.registers)) {
      const item = doc.createElement("div");
      item.className = "dbg-reg-item";
      const dt = doc.createElement("dt");
      dt.textContent = regName;
      const dd = doc.createElement("dd");
      dd.textContent = formatRegValue(regVal);
      item.appendChild(dt);
      item.appendChild(dd);
      dl.appendChild(item);
    }
  }
  regSection.appendChild(dl);
  body.appendChild(regSection);

  // 3. PC Breakpoints
  const bpSection = doc.createElement("section");
  bpSection.className = "dbg-section";
  const bpHeading = doc.createElement("h3");
  bpHeading.textContent = "PC Breakpoints";
  bpSection.appendChild(bpHeading);

  const bpRow = doc.createElement("div");
  bpRow.className = "dbg-input-row";
  const bpInput = doc.createElement("input");
  bpInput.type = "text";
  bpInput.className = "dbg-input";
  bpInput.placeholder = "0x0200";
  bpInput.setAttribute("aria-label", "Breakpoint PC address");
  bpRow.appendChild(bpInput);

  const bpAddBtn = doc.createElement("button");
  bpAddBtn.type = "button";
  bpAddBtn.className = "dbg-btn";
  bpAddBtn.textContent = "Add BP";
  bpAddBtn.addEventListener("click", () => {
    handlers.onAddBreakpoint?.(bpInput.value);
  });
  bpRow.appendChild(bpAddBtn);

  const bpClearBtn = doc.createElement("button");
  bpClearBtn.type = "button";
  bpClearBtn.className = "dbg-btn";
  bpClearBtn.textContent = "Clear";
  bpClearBtn.addEventListener("click", () => handlers.onClearBreakpoints?.());
  bpRow.appendChild(bpClearBtn);
  bpSection.appendChild(bpRow);

  if (vm.bpError) {
    const errEl = doc.createElement("p");
    errEl.className = "dbg-error";
    errEl.textContent = vm.bpError;
    bpSection.appendChild(errEl);
  }

  const bpList = doc.createElement("ul");
  bpList.className = "dbg-bp-list";
  const bps = Array.isArray(vm.breakpoints) ? vm.breakpoints : [];
  if (bps.length === 0) {
    const emptyLi = doc.createElement("li");
    emptyLi.className = "dbg-muted";
    emptyLi.textContent = "No breakpoints set.";
    bpList.appendChild(emptyLi);
  } else {
    for (const bp of bps) {
      const li = doc.createElement("li");
      li.className = "dbg-bp-item";
      if (vm.lastHitBp === bp.address) {
        li.setAttribute("data-hit", "true");
      }
      const toggleBtn = doc.createElement("button");
      toggleBtn.type = "button";
      toggleBtn.className = "dbg-bp-toggle";
      toggleBtn.setAttribute("aria-pressed", String(Boolean(bp.enabled)));
      toggleBtn.textContent = `${bp.enabled ? "●" : "○"} ${formatHexAddress(bp.address)}`;
      toggleBtn.addEventListener("click", () => handlers.onToggleBreakpoint?.(bp.address));
      li.appendChild(toggleBtn);

      const rmBtn = doc.createElement("button");
      rmBtn.type = "button";
      rmBtn.className = "dbg-bp-remove";
      rmBtn.setAttribute("aria-label", `Remove breakpoint ${formatHexAddress(bp.address)}`);
      rmBtn.textContent = "×";
      rmBtn.addEventListener("click", () => handlers.onRemoveBreakpoint?.(bp.address));
      li.appendChild(rmBtn);

      bpList.appendChild(li);
    }
  }
  bpSection.appendChild(bpList);
  body.appendChild(bpSection);

  // 4. Memory Inspector (Region selector, Address Jump, Search, 16-byte Hex+ASCII Dump)
  const memSection = doc.createElement("section");
  memSection.className = "dbg-section";
  const memHeading = doc.createElement("h3");
  memHeading.textContent = `Memory Inspector (${vm.memorySize || 0} bytes)`;
  memSection.appendChild(memHeading);

  if (Array.isArray(dbg.regions) && dbg.regions.length > 0) {
    const regionBar = doc.createElement("div");
    regionBar.className = "dbg-regions";
    for (const reg of dbg.regions) {
      if (!reg || typeof reg.name !== "string") continue;
      const rBtn = doc.createElement("button");
      rBtn.type = "button";
      rBtn.className = "dbg-region-btn";
      rBtn.textContent = `${reg.name} (${formatHexAddress(reg.offset || 0)})`;
      rBtn.addEventListener("click", () => handlers.onJumpAddress?.(reg.offset || 0));
      regionBar.appendChild(rBtn);
    }
    memSection.appendChild(regionBar);
  }

  const jumpRow = doc.createElement("div");
  jumpRow.className = "dbg-input-row";
  const jumpInput = doc.createElement("input");
  jumpInput.type = "text";
  jumpInput.className = "dbg-input";
  jumpInput.placeholder = "Jump (0x0000)";
  jumpInput.value = formatHexAddress(vm.memoryOffset || 0);
  jumpInput.setAttribute("aria-label", "Jump to memory address");
  jumpRow.appendChild(jumpInput);

  const jumpBtn = doc.createElement("button");
  jumpBtn.type = "button";
  jumpBtn.className = "dbg-btn";
  jumpBtn.textContent = "Jump";
  jumpBtn.addEventListener("click", () => handlers.onJumpAddress?.(jumpInput.value));
  jumpRow.appendChild(jumpBtn);

  const prevBtn = doc.createElement("button");
  prevBtn.type = "button";
  prevBtn.className = "dbg-btn";
  prevBtn.textContent = "Prev";
  prevBtn.addEventListener("click", () => handlers.onPrevPage?.());
  jumpRow.appendChild(prevBtn);

  const nextBtn = doc.createElement("button");
  nextBtn.type = "button";
  nextBtn.className = "dbg-btn";
  nextBtn.textContent = "Next";
  nextBtn.addEventListener("click", () => handlers.onNextPage?.());
  jumpRow.appendChild(nextBtn);
  memSection.appendChild(jumpRow);

  if (vm.jumpError) {
    const errEl = doc.createElement("p");
    errEl.className = "dbg-error";
    errEl.textContent = vm.jumpError;
    memSection.appendChild(errEl);
  }

  const searchRow = doc.createElement("div");
  searchRow.className = "dbg-input-row";
  const searchInput = doc.createElement("input");
  searchInput.type = "search";
  searchInput.className = "dbg-input";
  searchInput.placeholder = "Search hex (A9 01) or ASCII…";
  searchInput.value = vm.searchQuery || "";
  searchInput.setAttribute("aria-label", "Search memory bytes");
  searchRow.appendChild(searchInput);

  const findBtn = doc.createElement("button");
  findBtn.type = "button";
  findBtn.className = "dbg-btn";
  findBtn.textContent = "Find";
  findBtn.addEventListener("click", () => handlers.onSearchMemory?.(searchInput.value));
  searchRow.appendChild(findBtn);
  memSection.appendChild(searchRow);

  if (vm.searchError) {
    const errEl = doc.createElement("p");
    errEl.className = "dbg-error";
    errEl.textContent = vm.searchError;
    memSection.appendChild(errEl);
  } else if (Array.isArray(vm.searchResults) && vm.searchQuery) {
    const matchWrap = doc.createElement("div");
    matchWrap.className = "dbg-search-matches";
    if (vm.searchResults.length === 0) {
      const none = doc.createElement("span");
      none.className = "dbg-muted";
      none.textContent = `No matches (${vm.searchMode || "bytes"}).`;
      matchWrap.appendChild(none);
    } else {
      const count = doc.createElement("span");
      count.className = "dbg-muted";
      count.textContent = `${vm.searchResults.length}${vm.searchTruncated ? "+" : ""} matches (${vm.searchMode}): `;
      matchWrap.appendChild(count);
      for (const offset of vm.searchResults.slice(0, 12)) {
        const pill = doc.createElement("button");
        pill.type = "button";
        pill.className = "dbg-match-pill";
        pill.textContent = formatHexAddress(offset);
        pill.addEventListener("click", () => handlers.onJumpAddress?.(offset));
        matchWrap.appendChild(pill);
      }
    }
    memSection.appendChild(matchWrap);
  }

  const pokeRow = doc.createElement("div");
  pokeRow.className = "dbg-input-row";
  const pokeAddrInput = doc.createElement("input");
  pokeAddrInput.type = "text";
  pokeAddrInput.className = "dbg-input";
  pokeAddrInput.placeholder = "Poke addr (0x0000)";
  pokeAddrInput.setAttribute("aria-label", "Memory poke address");
  pokeRow.appendChild(pokeAddrInput);

  const pokeValInput = doc.createElement("input");
  pokeValInput.type = "text";
  pokeValInput.className = "dbg-input";
  pokeValInput.placeholder = "Byte (0xFF)";
  pokeValInput.setAttribute("aria-label", "Memory poke byte value");
  pokeRow.appendChild(pokeValInput);

  const pokeBtn = doc.createElement("button");
  pokeBtn.type = "button";
  pokeBtn.className = "dbg-btn";
  pokeBtn.setAttribute("data-dbg-action", "poke");
  pokeBtn.textContent = "Write";
  pokeBtn.addEventListener("click", () => {
    handlers.onPokeMemory?.(pokeAddrInput.value, pokeValInput.value);
  });
  pokeRow.appendChild(pokeBtn);
  memSection.appendChild(pokeRow);

  if (vm.pokeError) {
    const errEl = doc.createElement("p");
    errEl.className = "dbg-error";
    errEl.textContent = vm.pokeError;
    memSection.appendChild(errEl);
  } else if (vm.pokeStatus) {
    const okEl = doc.createElement("p");
    okEl.className = "dbg-muted";
    okEl.textContent = vm.pokeStatus;
    memSection.appendChild(okEl);
  }

  const hexPre = doc.createElement("pre");
  hexPre.className = "dbg-hex-view";
  hexPre.setAttribute("aria-label", "Hexadecimal and ASCII memory dump");
  const dumpLines = formatHexDump(vm.memoryBytes, vm.memoryOffset || 0, 16);
  hexPre.textContent =
    dumpLines.length > 0
      ? dumpLines.map((l) => l.line).join("\n")
      : "(No readable memory bytes at this offset.)";
  memSection.appendChild(hexPre);
  body.appendChild(memSection);

  // 5. VRAM / Framebuffer Status
  const vramSection = doc.createElement("section");
  vramSection.className = "dbg-section";
  const vramHeading = doc.createElement("h3");
  vramHeading.textContent = "VRAM / Framebuffer Status";
  vramSection.appendChild(vramHeading);

  const vramText = doc.createElement("p");
  vramText.className = "dbg-vram-status";
  vramText.textContent = formatVramSummary(vm.vram);
  vramSection.appendChild(vramText);
  body.appendChild(vramSection);

  details.appendChild(body);
  return details;
}

function formatVramSummary(vram) {
  if (!vram) return "No framebuffer / VRAM snapshot reported.";
  const parts = [];
  if (vram.width && vram.height) parts.push(`${vram.width}×${vram.height}`);
  if (vram.format) parts.push(vram.format);
  if (Number.isInteger(vram.vramSize)) parts.push(`VRAM ${vram.vramSize} B`);
  if (Number.isInteger(vram.pixelBytes)) parts.push(`FB ${vram.pixelBytes} B`);
  if (Number.isInteger(vram.paletteSize)) parts.push(`Palette ${vram.paletteSize} colors`);
  return parts.length > 0 ? parts.join(" · ") : "Framebuffer active";
}

function buildRegisterPairs(dbg) {
  const safe = dbg || {};
  const pairs = [
    ["PC", safe.pc !== undefined ? formatHexAddress(safe.pc) : "—"],
    ["SP", safe.sp !== undefined ? formatHexAddress(safe.sp) : "—"],
    ["Flags", safe.flags !== undefined ? formatFlagsValue(safe.flags) : "—"],
    ["Cycles", Number.isInteger(safe.cycleCount) ? String(safe.cycleCount) : "—"],
    ["Frames", Number.isInteger(safe.frameCount) ? String(safe.frameCount) : "—"],
  ];
  if (safe.registers && typeof safe.registers === "object") {
    for (const [regName, regVal] of Object.entries(safe.registers)) {
      pairs.push([regName, formatRegValue(regVal)]);
    }
  }
  return pairs;
}

/**
 * Patch-in-place Live Debugger DOM view.
 *
 * Builds the debugger `<details>` tree ONCE per mount and updates registers,
 * status badge, hex dump, breakpoints, and VRAM text in-place without calling
 * `mount.replaceChildren(...)` on live ticks. Buttons preserve exact DOM node
 * identity & focus, and the hex dump `<pre>` preserves `scrollTop`.
 */
export function createDebuggerPanelView(mount, doc, handlers = {}) {
  const currentHandlers = { ...handlers };
  let mounted = false;
  let lastRegSig = "";
  let lastBpSig = null;
  let lastRegionSig = null;
  let lastSearchSig = null;
  let lastMemoryOffset = null;

  /** @type {Map<string, HTMLElement>} */
  const regValueNodes = new Map();

  const details = doc.createElement("details");
  details.className = "debugger-drawer";
  details.setAttribute("data-debugger-panel", "true");
  details.addEventListener("toggle", () => {
    currentHandlers.onToggleOpen?.(Boolean(details.open));
  });

  const summary = doc.createElement("summary");
  summary.className = "dbg-summary";
  const summaryTitle = doc.createElement("span");
  summaryTitle.textContent = "Live Debugger & Memory Inspector";
  summary.appendChild(summaryTitle);

  const badge = doc.createElement("span");
  badge.className = "dbg-state-badge";
  summary.appendChild(badge);
  details.appendChild(summary);

  const body = doc.createElement("div");
  body.className = "dbg-body";

  // 1. Execution toolbar
  const execBar = doc.createElement("div");
  execBar.className = "dbg-exec-bar";
  execBar.setAttribute("role", "toolbar");
  execBar.setAttribute("aria-label", "Debugger execution controls");

  const runBtn = doc.createElement("button");
  runBtn.type = "button";
  runBtn.className = "dbg-btn";
  runBtn.setAttribute("data-dbg-action", "run");
  runBtn.textContent = "Resume";
  runBtn.addEventListener("click", () => currentHandlers.onRun?.());
  execBar.appendChild(runBtn);

  const pauseBtn = doc.createElement("button");
  pauseBtn.type = "button";
  pauseBtn.className = "dbg-btn";
  pauseBtn.setAttribute("data-dbg-action", "pause");
  pauseBtn.textContent = "Pause";
  pauseBtn.addEventListener("click", () => currentHandlers.onPause?.());
  execBar.appendChild(pauseBtn);

  const stepFrameBtn = doc.createElement("button");
  stepFrameBtn.type = "button";
  stepFrameBtn.className = "dbg-btn";
  stepFrameBtn.setAttribute("data-dbg-action", "step");
  stepFrameBtn.textContent = "Step Frame";
  stepFrameBtn.title = "Step 1 frame (F10)";
  stepFrameBtn.addEventListener("click", () => {
    if (typeof currentHandlers.onStepFrame === "function") currentHandlers.onStepFrame();
    else currentHandlers.onStep?.();
  });
  execBar.appendChild(stepFrameBtn);

  const stepInstrBtn = doc.createElement("button");
  stepInstrBtn.type = "button";
  stepInstrBtn.className = "dbg-btn";
  stepInstrBtn.setAttribute("data-dbg-action", "step-instr");
  stepInstrBtn.textContent = "Step Instr";
  stepInstrBtn.addEventListener("click", () => currentHandlers.onStepInstr?.());
  execBar.appendChild(stepInstrBtn);

  body.appendChild(execBar);

  const emptyNote = doc.createElement("p");
  emptyNote.className = "dbg-note";
  emptyNote.textContent =
    "Live debug state is not exposed by this adapter yet (play/step controls still active).";
  body.appendChild(emptyNote);

  const supportedWrap = doc.createElement("div");
  supportedWrap.className = "dbg-body";

  // 2. CPU Registers & State
  const regSection = doc.createElement("section");
  regSection.className = "dbg-section";
  const regHeading = doc.createElement("h3");
  regHeading.textContent = "CPU Registers & State";
  regSection.appendChild(regHeading);
  const regDl = doc.createElement("dl");
  regDl.className = "dbg-registers";
  regSection.appendChild(regDl);
  supportedWrap.appendChild(regSection);

  // 3. PC Breakpoints
  const bpSection = doc.createElement("section");
  bpSection.className = "dbg-section";
  const bpHeading = doc.createElement("h3");
  bpHeading.textContent = "PC Breakpoints";
  bpSection.appendChild(bpHeading);

  const bpRow = doc.createElement("div");
  bpRow.className = "dbg-input-row";
  const bpInput = doc.createElement("input");
  bpInput.type = "text";
  bpInput.className = "dbg-input";
  bpInput.placeholder = "0x0200";
  bpInput.setAttribute("aria-label", "Breakpoint PC address");
  bpRow.appendChild(bpInput);

  const bpAddBtn = doc.createElement("button");
  bpAddBtn.type = "button";
  bpAddBtn.className = "dbg-btn";
  bpAddBtn.setAttribute("data-dbg-action", "add-bp");
  bpAddBtn.textContent = "Add BP";
  bpAddBtn.addEventListener("click", () => currentHandlers.onAddBreakpoint?.(bpInput.value));
  bpRow.appendChild(bpAddBtn);

  const bpClearBtn = doc.createElement("button");
  bpClearBtn.type = "button";
  bpClearBtn.className = "dbg-btn";
  bpClearBtn.setAttribute("data-dbg-action", "clear-bp");
  bpClearBtn.textContent = "Clear";
  bpClearBtn.addEventListener("click", () => currentHandlers.onClearBreakpoints?.());
  bpRow.appendChild(bpClearBtn);
  bpSection.appendChild(bpRow);

  const bpErrorEl = doc.createElement("p");
  bpErrorEl.className = "dbg-error";
  bpErrorEl.hidden = true;
  bpSection.appendChild(bpErrorEl);

  const bpList = doc.createElement("ul");
  bpList.className = "dbg-bp-list";
  bpSection.appendChild(bpList);
  supportedWrap.appendChild(bpSection);

  // 4. Memory Inspector
  const memSection = doc.createElement("section");
  memSection.className = "dbg-section";
  const memHeading = doc.createElement("h3");
  memSection.appendChild(memHeading);

  const regionBar = doc.createElement("div");
  regionBar.className = "dbg-regions";
  regionBar.hidden = true;
  memSection.appendChild(regionBar);

  const jumpRow = doc.createElement("div");
  jumpRow.className = "dbg-input-row";
  const jumpInput = doc.createElement("input");
  jumpInput.type = "text";
  jumpInput.className = "dbg-input";
  jumpInput.placeholder = "Jump (0x0000)";
  jumpInput.setAttribute("aria-label", "Jump to memory address");
  jumpRow.appendChild(jumpInput);

  const jumpBtn = doc.createElement("button");
  jumpBtn.type = "button";
  jumpBtn.className = "dbg-btn";
  jumpBtn.textContent = "Jump";
  jumpBtn.addEventListener("click", () => currentHandlers.onJumpAddress?.(jumpInput.value));
  jumpRow.appendChild(jumpBtn);

  const prevBtn = doc.createElement("button");
  prevBtn.type = "button";
  prevBtn.className = "dbg-btn";
  prevBtn.textContent = "Prev";
  prevBtn.addEventListener("click", () => currentHandlers.onPrevPage?.());
  jumpRow.appendChild(prevBtn);

  const nextBtn = doc.createElement("button");
  nextBtn.type = "button";
  nextBtn.className = "dbg-btn";
  nextBtn.textContent = "Next";
  nextBtn.addEventListener("click", () => currentHandlers.onNextPage?.());
  jumpRow.appendChild(nextBtn);
  memSection.appendChild(jumpRow);

  const jumpErrorEl = doc.createElement("p");
  jumpErrorEl.className = "dbg-error";
  jumpErrorEl.hidden = true;
  memSection.appendChild(jumpErrorEl);

  const searchRow = doc.createElement("div");
  searchRow.className = "dbg-input-row";
  const searchInput = doc.createElement("input");
  searchInput.type = "search";
  searchInput.className = "dbg-input";
  searchInput.placeholder = "Search hex (A9 01) or ASCII…";
  searchInput.setAttribute("aria-label", "Search memory bytes");
  searchRow.appendChild(searchInput);

  const findBtn = doc.createElement("button");
  findBtn.type = "button";
  findBtn.className = "dbg-btn";
  findBtn.textContent = "Find";
  findBtn.addEventListener("click", () => currentHandlers.onSearchMemory?.(searchInput.value));
  searchRow.appendChild(findBtn);
  memSection.appendChild(searchRow);

  const searchErrorEl = doc.createElement("p");
  searchErrorEl.className = "dbg-error";
  searchErrorEl.hidden = true;
  memSection.appendChild(searchErrorEl);

  const searchMatchesWrap = doc.createElement("div");
  searchMatchesWrap.className = "dbg-search-matches";
  searchMatchesWrap.hidden = true;
  memSection.appendChild(searchMatchesWrap);

  // Memory Poke row
  const pokeRow = doc.createElement("div");
  pokeRow.className = "dbg-input-row";
  const pokeAddrInput = doc.createElement("input");
  pokeAddrInput.type = "text";
  pokeAddrInput.className = "dbg-input";
  pokeAddrInput.placeholder = "Poke addr (0x0000)";
  pokeAddrInput.setAttribute("aria-label", "Memory poke address");
  pokeRow.appendChild(pokeAddrInput);

  const pokeValInput = doc.createElement("input");
  pokeValInput.type = "text";
  pokeValInput.className = "dbg-input";
  pokeValInput.placeholder = "Byte (0xFF)";
  pokeValInput.setAttribute("aria-label", "Memory poke byte value");
  pokeRow.appendChild(pokeValInput);

  const pokeBtn = doc.createElement("button");
  pokeBtn.type = "button";
  pokeBtn.className = "dbg-btn";
  pokeBtn.setAttribute("data-dbg-action", "poke");
  pokeBtn.textContent = "Write";
  pokeBtn.addEventListener("click", () => {
    currentHandlers.onPokeMemory?.(pokeAddrInput.value, pokeValInput.value);
  });
  pokeRow.appendChild(pokeBtn);
  memSection.appendChild(pokeRow);

  const pokeStatusEl = doc.createElement("p");
  pokeStatusEl.className = "dbg-muted";
  pokeStatusEl.hidden = true;
  memSection.appendChild(pokeStatusEl);

  const hexPre = doc.createElement("pre");
  hexPre.className = "dbg-hex-view";
  hexPre.setAttribute("aria-label", "Hexadecimal and ASCII memory dump");
  memSection.appendChild(hexPre);
  supportedWrap.appendChild(memSection);

  // 5. VRAM / Framebuffer Status
  const vramSection = doc.createElement("section");
  vramSection.className = "dbg-section";
  const vramHeading = doc.createElement("h3");
  vramHeading.textContent = "VRAM / Framebuffer Status";
  vramSection.appendChild(vramHeading);
  const vramText = doc.createElement("p");
  vramText.className = "dbg-vram-status";
  vramSection.appendChild(vramText);
  supportedWrap.appendChild(vramSection);

  body.appendChild(supportedWrap);
  details.appendChild(body);

  function clearChildren(el) {
    if (typeof el.replaceChildren === "function") {
      el.replaceChildren();
    } else {
      el.children = [];
    }
  }

  function update(viewModel, nextHandlers = null) {
    if (nextHandlers && typeof nextHandlers === "object") {
      Object.assign(currentHandlers, nextHandlers);
    }
    if (!mounted && mount) {
      if (typeof mount.replaceChildren === "function") {
        mount.replaceChildren(details);
      } else {
        mount.children = [details];
      }
      mounted = true;
    }

    const vm = viewModel || {};
    if (Boolean(details.open) !== Boolean(vm.open)) {
      details.open = Boolean(vm.open);
      if (vm.open) details.setAttribute("open", "");
      else details.removeAttribute?.("open");
    }

    if (vm.lastHitBp !== null && vm.lastHitBp !== undefined) {
      badge.setAttribute("data-dbg-state", "breakpoint");
      badge.textContent = `BP ${formatHexAddress(vm.lastHitBp)}`;
    } else if (vm.running) {
      badge.setAttribute("data-dbg-state", "running");
      badge.textContent = "Running (live)";
    } else {
      badge.setAttribute("data-dbg-state", "paused");
      badge.textContent = "Paused";
    }

    runBtn.textContent = vm.running ? "Running" : "Resume";
    const canStepInstr = vm.stepMode === "instruction";
    stepInstrBtn.disabled = !canStepInstr;
    stepInstrBtn.title = canStepInstr
      ? "Step 1 CPU instruction (F11)"
      : "Instruction stepping is only supported on instruction-mode VMs";

    emptyNote.hidden = Boolean(vm.supported);
    supportedWrap.hidden = !vm.supported;
    if (!vm.supported) {
      return details;
    }

    // Patch registers in-place
    const dbg = vm.debugState || {};
    const pairs = buildRegisterPairs(dbg);
    const regSig = pairs.map(([k]) => k).join("|");
    if (regSig !== lastRegSig) {
      lastRegSig = regSig;
      regValueNodes.clear();
      clearChildren(regDl);
      for (const [k, v] of pairs) {
        const item = doc.createElement("div");
        item.className = "dbg-reg-item";
        const dt = doc.createElement("dt");
        dt.textContent = k;
        const dd = doc.createElement("dd");
        dd.textContent = v;
        item.appendChild(dt);
        item.appendChild(dd);
        regDl.appendChild(item);
        regValueNodes.set(k, dd);
      }
    } else {
      for (const [k, v] of pairs) {
        const dd = regValueNodes.get(k);
        if (dd && dd.textContent !== v) {
          dd.textContent = v;
        }
      }
    }

    // Patch breakpoints only when changed
    if (vm.bpError) {
      bpErrorEl.hidden = false;
      bpErrorEl.textContent = vm.bpError;
    } else {
      bpErrorEl.hidden = true;
      bpErrorEl.textContent = "";
    }

    const bps = Array.isArray(vm.breakpoints) ? vm.breakpoints : [];
    const bpSig = `${vm.lastHitBp ?? ""}|${bps.map((b) => `${b.address}:${b.enabled ? 1 : 0}`).join(",")}`;
    if (bpSig !== lastBpSig) {
      lastBpSig = bpSig;
      clearChildren(bpList);
      if (bps.length === 0) {
        const emptyLi = doc.createElement("li");
        emptyLi.className = "dbg-muted";
        emptyLi.textContent = "No breakpoints set.";
        bpList.appendChild(emptyLi);
      } else {
        for (const bp of bps) {
          const li = doc.createElement("li");
          li.className = "dbg-bp-item";
          if (vm.lastHitBp === bp.address) {
            li.setAttribute("data-hit", "true");
          }
          const toggleBtn = doc.createElement("button");
          toggleBtn.type = "button";
          toggleBtn.className = "dbg-bp-toggle";
          toggleBtn.setAttribute("aria-pressed", String(Boolean(bp.enabled)));
          toggleBtn.textContent = `${bp.enabled ? "●" : "○"} ${formatHexAddress(bp.address)}`;
          toggleBtn.addEventListener("click", () => currentHandlers.onToggleBreakpoint?.(bp.address));
          li.appendChild(toggleBtn);

          const rmBtn = doc.createElement("button");
          rmBtn.type = "button";
          rmBtn.className = "dbg-bp-remove";
          rmBtn.setAttribute("aria-label", `Remove breakpoint ${formatHexAddress(bp.address)}`);
          rmBtn.textContent = "×";
          rmBtn.addEventListener("click", () => currentHandlers.onRemoveBreakpoint?.(bp.address));
          li.appendChild(rmBtn);

          bpList.appendChild(li);
        }
      }
    }

    // Patch memory heading & regions
    memHeading.textContent = `Memory Inspector (${vm.memorySize || 0} bytes)`;
    const regions = Array.isArray(dbg.regions) ? dbg.regions : [];
    const regionSig = regions.map((r) => `${r?.name || ""}:${r?.offset || 0}`).join("|");
    if (regionSig !== lastRegionSig) {
      lastRegionSig = regionSig;
      clearChildren(regionBar);
      if (regions.length > 0) {
        regionBar.hidden = false;
        for (const reg of regions) {
          if (!reg || typeof reg.name !== "string") continue;
          const rBtn = doc.createElement("button");
          rBtn.type = "button";
          rBtn.className = "dbg-region-btn";
          rBtn.textContent = `${reg.name} (${formatHexAddress(reg.offset || 0)})`;
          rBtn.addEventListener("click", () => currentHandlers.onJumpAddress?.(reg.offset || 0));
          regionBar.appendChild(rBtn);
        }
      } else {
        regionBar.hidden = true;
      }
    }

    const memOff = vm.memoryOffset || 0;
    const activeEl = doc.activeElement;
    if (memOff !== lastMemoryOffset && activeEl !== jumpInput) {
      lastMemoryOffset = memOff;
      jumpInput.value = formatHexAddress(memOff);
    }

    if (vm.jumpError) {
      jumpErrorEl.hidden = false;
      jumpErrorEl.textContent = vm.jumpError;
    } else {
      jumpErrorEl.hidden = true;
      jumpErrorEl.textContent = "";
    }

    // Patch search results only when changed
    if (vm.searchError) {
      searchErrorEl.hidden = false;
      searchErrorEl.textContent = vm.searchError;
      searchMatchesWrap.hidden = true;
    } else {
      searchErrorEl.hidden = true;
      searchErrorEl.textContent = "";
      const results = Array.isArray(vm.searchResults) ? vm.searchResults : [];
      const searchSig = `${vm.searchQuery || ""}|${vm.searchMode || ""}|${vm.searchTruncated ? 1 : 0}|${results.slice(0, 12).join(",")}`;
      if (searchSig !== lastSearchSig) {
        lastSearchSig = searchSig;
        clearChildren(searchMatchesWrap);
        if (vm.searchQuery) {
          searchMatchesWrap.hidden = false;
          if (results.length === 0) {
            const none = doc.createElement("span");
            none.className = "dbg-muted";
            none.textContent = `No matches (${vm.searchMode || "bytes"}).`;
            searchMatchesWrap.appendChild(none);
          } else {
            const count = doc.createElement("span");
            count.className = "dbg-muted";
            count.textContent = `${results.length}${vm.searchTruncated ? "+" : ""} matches (${vm.searchMode}): `;
            searchMatchesWrap.appendChild(count);
            for (const offset of results.slice(0, 12)) {
              const pill = doc.createElement("button");
              pill.type = "button";
              pill.className = "dbg-match-pill";
              pill.textContent = formatHexAddress(offset);
              pill.addEventListener("click", () => currentHandlers.onJumpAddress?.(offset));
              searchMatchesWrap.appendChild(pill);
            }
          }
        } else {
          searchMatchesWrap.hidden = true;
        }
      }
    }

    // Patch poke status/error
    if (vm.pokeError) {
      pokeStatusEl.hidden = false;
      pokeStatusEl.className = "dbg-error";
      pokeStatusEl.textContent = vm.pokeError;
    } else if (vm.pokeStatus) {
      pokeStatusEl.hidden = false;
      pokeStatusEl.className = "dbg-muted";
      pokeStatusEl.textContent = vm.pokeStatus;
    } else {
      pokeStatusEl.hidden = true;
      pokeStatusEl.textContent = "";
    }

    // Patch hex dump in-place preserving scrollTop
    const prevScrollTop = typeof hexPre.scrollTop === "number" ? hexPre.scrollTop : 0;
    const dumpLines = formatHexDump(vm.memoryBytes, memOff, 16);
    const nextDumpText =
      dumpLines.length > 0
        ? dumpLines.map((l) => l.line).join("\n")
        : "(No readable memory bytes at this offset.)";
    if (hexPre.textContent !== nextDumpText) {
      hexPre.textContent = nextDumpText;
    }
    if (typeof hexPre.scrollTop === "number") {
      hexPre.scrollTop = prevScrollTop;
    }

    // Patch VRAM status in-place
    const nextVramText = formatVramSummary(vm.vram);
    if (vramText.textContent !== nextVramText) {
      vramText.textContent = nextVramText;
    }

    return details;
  }

  return {
    root: details,
    elements: {
      badge,
      runBtn,
      pauseBtn,
      stepFrameBtn,
      stepInstrBtn,
      bpInput,
      bpAddBtn,
      jumpInput,
      pokeAddrInput,
      pokeValInput,
      pokeBtn,
      pokeStatusEl,
      hexPre,
      vramText,
    },
    update,
  };
}
