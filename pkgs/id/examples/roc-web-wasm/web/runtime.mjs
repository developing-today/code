/**
 * Standalone browser / JS host runtime for `roc-web-wasm` modules.
 *
 * Loads any import-free `.wasm` module compiled against
 * `pkgs/id/examples/roc-web-wasm/platform.roc` via `WebAssembly.instantiate`
 * with zero imports, drives its `web_*` ABI, and provides keyboard-to-terminal
 * encoding compatible with `Key.parse`.
 */

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const REQUIRED_EXPORTS = [
  "memory",
  "web_abi_version",
  "web_alloc",
  "web_free",
  "web_init",
  "web_update",
  "web_view",
  "web_layout",
  "web_records",
  "web_wants",
  "web_snapshot",
  "web_restore",
  "web_out_len",
];

export class WebWasmApp {
  /** @param {WebAssembly.Exports} exports @param {number} model */
  constructor(exports, model) {
    this.ex = exports;
    this.model = model;
  }

  /**
   * Instantiate a `roc-web-wasm` module from raw WASM bytes.
   * @param {BufferSource} bytes
   * @param {number | bigint} [seed=0n]
   */
  static async instantiate(bytes, seed = 0n) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const ex = instance.exports;
    for (const name of REQUIRED_EXPORTS) {
      if (ex[name] === undefined) {
        throw new Error(`roc-web-wasm module is missing required export "${name}"`);
      }
    }
    const version = ex.web_abi_version();
    if (version !== 1) {
      throw new Error(`unsupported roc-web-wasm ABI version: ${version} (expected 1)`);
    }
    const model = ex.web_init(BigInt(seed));
    return new WebWasmApp(ex, model);
  }

  /**
   * Fetch and instantiate a `roc-web-wasm` module from a URL.
   * @param {string} url
   * @param {number | bigint} [seed=0n]
   */
  static async load(url, seed = 0n) {
    const res = await fetch(url);
    if (!res.ok) {
      throw new Error(`failed to fetch ${url}: HTTP ${res.status}`);
    }
    const bytes = await res.arrayBuffer();
    const app = await WebWasmApp.instantiate(bytes, seed);
    app.byteLength = bytes.byteLength;
    return app;
  }

  /** @returns {number} */
  abiVersion() {
    return this.ex.web_abi_version();
  }

  /** Read the crash diagnostic buffer if a Roc crash occurred. */
  lastError() {
    if (!this.ex.web_error_ptr || !this.ex.web_error_len) return "";
    const len = this.ex.web_error_len();
    if (len <= 0) return "";
    const ptr = this.ex.web_error_ptr() >>> 0;
    const mem = new Uint8Array(this.ex.memory.buffer);
    return decoder.decode(mem.subarray(ptr, ptr + len));
  }

  /** @param {number} ptr */
  _readOut(ptr) {
    const len = this.ex.web_out_len();
    const uptr = ptr >>> 0;
    const mem = new Uint8Array(this.ex.memory.buffer);
    return decoder.decode(mem.subarray(uptr, uptr + len));
  }

  /** @param {Uint8Array} bytes @param {(ptr: number, len: number) => number} fn */
  _withInputBytes(bytes, fn) {
    const allocLen = Math.max(bytes.length, 1);
    const ptr = this.ex.web_alloc(allocLen) >>> 0;
    if (bytes.length > 0) {
      new Uint8Array(this.ex.memory.buffer, ptr, bytes.length).set(bytes);
    }
    try {
      return fn(ptr, bytes.length);
    } catch (err) {
      const crashMsg = this.lastError();
      if (crashMsg) {
        throw new Error(`roc-web-wasm guest crashed: ${crashMsg}`, { cause: err });
      }
      throw err;
    } finally {
      this.ex.web_free(ptr, allocLen);
    }
  }

  /**
   * Reset the app with a fresh seed.
   * @param {number | bigint} [seed=0n]
   */
  reset(seed = 0n) {
    this.model = this.ex.web_init(BigInt(seed));
  }

  /**
   * Deliver an input string from `participant` (0 = host, >=1 = player).
   * @param {number} participant
   * @param {string} text
   */
  update(participant, text) {
    const bytes = encoder.encode(text);
    this.model = this._withInputBytes(bytes, (ptr, len) =>
      this.ex.web_update(this.model, participant, ptr, len),
    );
  }

  /**
   * Deliver a raw UTF-8 byte array from `participant`.
   * @param {number} participant
   * @param {Uint8Array} bytes
   */
  updateBytes(participant, bytes) {
    this.model = this._withInputBytes(bytes, (ptr, len) =>
      this.ex.web_update(this.model, participant, ptr, len),
    );
  }

  /**
   * Deliver a structured host event (participant 0) as JSON.
   * @param {Record<string, unknown>} eventObj
   */
  sendHostEvent(eventObj) {
    this.update(0, JSON.stringify(eventObj));
  }

  /** Current view string (either a Screen JSON v1 document or plain text). */
  view() {
    return this._readOut(this.ex.web_view(this.model));
  }

  /** Viewport-aware view string. */
  layout(width, height) {
    return this._readOut(this.ex.web_layout(this.model, BigInt(width), BigInt(height)));
  }

  /** Raw records JSON string. */
  recordsRaw() {
    return this._readOut(this.ex.web_records(this.model));
  }

  /** Parsed records object (or null if empty/invalid). */
  records() {
    const raw = this.recordsRaw();
    try {
      return JSON.parse(raw);
    } catch {
      return null;
    }
  }

  /** Raw wants JSON string. */
  wantsRaw() {
    return this._readOut(this.ex.web_wants(this.model));
  }

  /** Parsed wants object `{ subscribe: string[], requests: unknown[] }`. */
  wants() {
    const raw = this.wantsRaw();
    try {
      const parsed = JSON.parse(raw);
      return {
        subscribe: Array.isArray(parsed?.subscribe) ? parsed.subscribe : [],
        requests: Array.isArray(parsed?.requests) ? parsed.requests : [],
      };
    } catch {
      return { subscribe: [], requests: [] };
    }
  }

  /** Serialize current model state to a portable snapshot string. */
  snapshot() {
    return this._readOut(this.ex.web_snapshot(this.model));
  }

  /** Restore model state from a snapshot string produced by `snapshot()`. */
  restore(snapshotText) {
    const bytes = encoder.encode(snapshotText);
    this.model = this._withInputBytes(bytes, (ptr, len) =>
      this.ex.web_restore(ptr, len),
    );
  }
}

/**
 * Parse a `view()` / `layout()` string into either a structured Screen v1
 * document or a plain-text fallback.
 * @param {string} raw
 */
export function parseView(raw) {
  if (raw.startsWith("{")) {
    try {
      const doc = JSON.parse(raw);
      if (
        doc &&
        doc.kind === "screen" &&
        doc.version === 1 &&
        typeof doc.width === "number" &&
        typeof doc.height === "number" &&
        Array.isArray(doc.rows)
      ) {
        return {
          kind: "screen",
          width: doc.width,
          height: doc.height,
          rows: doc.rows,
          styles: Array.isArray(doc.styles) ? doc.styles : [],
        };
      }
    } catch {
      // Fall through to plain text.
    }
  }
  return { kind: "text", text: raw };
}

/**
 * Extract tick interval subscriptions (in milliseconds) from `wants()`.
 * @param {{ subscribe?: string[] }} wantsObj
 * @returns {number[]}
 */
export function parseTickIntervals(wantsObj) {
  const subs = wantsObj?.subscribe ?? [];
  const intervals = [];
  for (const sub of subs) {
    if (typeof sub === "string" && sub.startsWith("time.tick:")) {
      const ms = Number.parseInt(sub.slice("time.tick:".length), 10);
      if (Number.isFinite(ms) && ms > 0) {
        intervals.push(ms);
      }
    }
  }
  return intervals;
}

/**
 * Check whether the app subscribes to `players` presence events.
 * @param {{ subscribe?: string[] }} wantsObj
 */
export function wantsPlayers(wantsObj) {
  const subs = wantsObj?.subscribe ?? [];
  return subs.includes("players");
}

const SPECIAL_KEYS = {
  Enter: "\r",
  Tab: "\t",
  Backspace: "\x7f",
  Escape: "\x1b",
  Delete: "\x1b[3~",
  Home: "\x1b[H",
  End: "\x1b[F",
  PageUp: "\x1b[5~",
  PageDown: "\x1b[6~",
  ArrowUp: "\x1b[A",
  ArrowDown: "\x1b[B",
  ArrowRight: "\x1b[C",
  ArrowLeft: "\x1b[D",
};

/**
 * Encode a browser KeyboardEvent into terminal bytes understood by `Key.parse`.
 * Returns `null` for modifier-only keys or browser shortcuts (Cmd/Meta, etc.).
 * @param {{ key: string, ctrlKey?: boolean, altKey?: boolean, metaKey?: boolean }} event
 * @returns {string | null}
 */
export function encodeKeyEvent(event) {
  if (!event || event.metaKey) return null;
  const { key } = event;
  if (!key || key === "Unidentified" || key === "Dead" || key === "Process") {
    return null;
  }
  if (Object.hasOwn(SPECIAL_KEYS, key)) {
    return SPECIAL_KEYS[key];
  }
  if (event.ctrlKey && !event.altKey) {
    if (key.length === 1 && /^[a-z]$/i.test(key)) {
      return String.fromCharCode(key.toLowerCase().charCodeAt(0) - 96);
    }
    return null;
  }
  if (key.length === 1) {
    return event.altKey ? `\x1b${key}` : key;
  }
  return null;
}
