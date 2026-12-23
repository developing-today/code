/**
 * Standalone browser / JS host runtime for `roc-web-wasm` modules.
 *
 * Loads any import-free `.wasm` module compiled against
 * `pkgs/id/examples/roc-web-wasm/platform.roc` via `WebAssembly.instantiate`
 * with zero imports, drives the `web_*` ABI v1 specified in `../ABI.md`, and
 * provides keyboard-to-terminal encoding compatible with `Key.parse`.
 */

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** Coerce a viewport dimension to a non-negative integer BigInt for u64 ABI calls. */
function toNonNegU64(value) {
  const n = Number(value);
  if (!Number.isFinite(n) || n <= 0) return 0n;
  return BigInt(Math.trunc(n));
}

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

function own(obj, key) {
  if (!obj || typeof obj !== "object") return undefined;
  return Object.hasOwn(obj, key) ? obj[key] : undefined;
}

/**
 * Compute lowercase 64-char hex SHA-256 over the exact byte slice of a BufferSource.
 * Returns `null` if `crypto.subtle` is unavailable.
 * @param {BufferSource} bytes
 * @returns {Promise<string | null>}
 */
export async function computeWasmSha256(bytes) {
  const view = ArrayBuffer.isView(bytes)
    ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    : bytes instanceof ArrayBuffer
      ? new Uint8Array(bytes)
      : null;
  if (!view) {
    throw new TypeError("Expected BufferSource for WASM bytes");
  }
  if (!globalThis.crypto?.subtle) return null;
  const digest = await globalThis.crypto.subtle.digest("SHA-256", view);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function validateWebWasmExports(ex) {
  for (const name of REQUIRED_EXPORTS) {
    if (ex[name] === undefined) {
      throw new Error(`roc-web-wasm module is missing required export "${name}"`);
    }
  }
  const version = ex.web_abi_version();
  if (version !== 1) {
    throw new Error(`unsupported roc-web-wasm ABI version: ${version} (expected 1)`);
  }
}

export class WebWasmApp {
  /**
   * @param {WebAssembly.Exports} exports
   * @param {number} model
   * @param {{ buildSha256?: string | null, byteLength?: number | null, seed?: number | bigint }} [meta]
   */
  constructor(exports, model, meta = undefined) {
    this.ex = exports;
    this.model = model;
    this.buildSha256 = typeof meta?.buildSha256 === "string" ? meta.buildSha256 : null;
    this.byteLength = Number.isInteger(meta?.byteLength) ? meta.byteLength : null;
    this.seed =
      meta?.seed !== undefined && meta?.seed !== null
        ? BigInt.asUintN(64, BigInt(meta.seed))
        : 0n;
  }

  /**
   * Instantiate a `roc-web-wasm` module from raw WASM bytes.
   * @param {BufferSource} bytes
   * @param {number | bigint} [seed=0n]
   * @param {{ buildSha256?: string | null }} [options]
   */
  static async instantiate(bytes, seed = 0n, options = undefined) {
    const buildSha256 =
      typeof options?.buildSha256 === "string"
        ? options.buildSha256
        : await computeWasmSha256(bytes);
    const byteLength = bytes.byteLength;
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const ex = instance.exports;
    validateWebWasmExports(ex);
    const u64Seed = BigInt.asUintN(64, BigInt(seed));
    const model = ex.web_init(u64Seed);
    return new WebWasmApp(ex, model, { buildSha256, byteLength, seed: u64Seed });
  }

  /**
   * Instantiate a `roc-web-wasm` module from a precompiled `WebAssembly.Module`.
   * @param {WebAssembly.Module} module
   * @param {number | bigint} [seed=0n]
   * @param {{ buildSha256?: string | null, byteLength?: number | null }} [options]
   */
  static async fromModule(module, seed = 0n, options = undefined) {
    if (!(module instanceof WebAssembly.Module)) {
      throw new TypeError("Expected WebAssembly.Module");
    }
    const instance = await WebAssembly.instantiate(module, {});
    const ex = instance.exports;
    validateWebWasmExports(ex);
    const u64Seed = BigInt.asUintN(64, BigInt(seed));
    const model = ex.web_init(u64Seed);
    return new WebWasmApp(ex, model, {
      buildSha256: typeof options?.buildSha256 === "string" ? options.buildSha256 : null,
      byteLength: Number.isInteger(options?.byteLength) ? options.byteLength : null,
      seed: u64Seed,
    });
  }

  /**
   * Fetch and instantiate a `roc-web-wasm` module from a URL.
   * @param {string} url
   * @param {number | bigint} [seed=0n]
   * @param {{ buildSha256?: string | null }} [options]
   */
  static async load(url, seed = 0n, options = undefined) {
    const res = await fetch(url);
    if (!res.ok) {
      throw new Error(`failed to fetch ${url}: HTTP ${res.status}`);
    }
    const bytes = await res.arrayBuffer();
    return WebWasmApp.instantiate(bytes, seed, options);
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
    let failed = false;
    try {
      return fn(ptr, bytes.length);
    } catch (err) {
      failed = true;
      const crashMsg = this.lastError();
      if (crashMsg) {
        throw new Error(`roc-web-wasm guest crashed: ${crashMsg}`, { cause: err });
      }
      throw err;
    } finally {
      if (failed) {
        try {
          this.ex.web_free(ptr, allocLen);
        } catch {
          // Preserve the original guest crash diagnostic rather than masking it.
        }
      } else {
        this.ex.web_free(ptr, allocLen);
      }
    }
  }

  /**
   * Reset the app with a fresh seed.
   * @param {number | bigint} [seed=0n]
   */
  reset(seed = 0n) {
    this.seed = BigInt.asUintN(64, BigInt(seed));
    this.model = this.ex.web_init(this.seed);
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

  /**
   * Current view string: a versioned JSON surface (`screen/1`, `text/1`,
   * `semantic/1`, `semantic/2`, `form/1`, `widget/1`) or plain text.
   */
  view() {
    return this._readOut(this.ex.web_view(this.model));
  }

  /** Viewport-aware view string. */
  layout(width, height) {
    return this._readOut(
      this.ex.web_layout(this.model, toNonNegU64(width), toNonNegU64(height)),
    );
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
      const sub = own(parsed, "subscribe");
      const req = own(parsed, "requests");
      return {
        subscribe: Array.isArray(sub) ? sub : [],
        requests: Array.isArray(req) ? req : [],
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
 * Parse a `view()` / `layout()` string into a structured surface document
 * (`screen/1`, `text/1`, `semantic/1` or `semantic/2`, `form/1`, `widget/1`) or a plain-text
 * fallback.
 * @param {string} raw
 */
export function parseView(raw) {
  if (typeof raw === "string" && raw.startsWith("{")) {
    try {
      const doc = JSON.parse(raw);
      if (doc && typeof doc === "object") {
        const kind = own(doc, "kind");
        const version = own(doc, "version");
        const width = own(doc, "width");
        const height = own(doc, "height");
        const rows = own(doc, "rows");
        if (
          kind === "screen" &&
          version === 1 &&
          Number.isInteger(width) &&
          width >= 0 &&
          Number.isInteger(height) &&
          height >= 0 &&
          Array.isArray(rows)
        ) {
          const styles = own(doc, "styles");
          const tokens = own(doc, "tokens");
          return {
            kind: "screen",
            version: 1,
            width,
            height,
            rows,
            styles: Array.isArray(styles) ? styles : [],
            tokens: Array.isArray(tokens) ? tokens : [],
          };
        }
        const rawLines = own(doc, "lines");
        if (kind === "text" && version === 1 && Array.isArray(rawLines)) {
          const lines = [];
          for (let i = 0; i < rawLines.length; i++) {
            if (Object.hasOwn(rawLines, i) && typeof rawLines[i] === "string") {
              lines.push(rawLines[i]);
            }
          }
          return {
            kind: "text",
            version: 1,
            width: Number.isInteger(width) && width > 0 ? width : 80,
            lines,
            text: lines.join("\n"),
          };
        }
        const root = own(doc, "root");
        if (
          kind === "semantic" &&
          (version === 1 || version === 2) &&
          root &&
          typeof root === "object"
        ) {
          const title = own(doc, "title");
          const actions = own(doc, "actions");
          return {
            kind: "semantic",
            version,
            title: typeof title === "string" ? title : "",
            root,
            actions: Array.isArray(actions) ? actions : [],
          };
        }
        const formId = own(doc, "form_id");
        const fields = own(doc, "fields");
        const actions = own(doc, "actions");
        if (
          kind === "form" &&
          version === 1 &&
          typeof formId === "string" &&
          Array.isArray(fields) &&
          Array.isArray(actions)
        ) {
          const presentationToken = own(doc, "presentation_token");
          const title = own(doc, "title");
          return {
            kind: "form",
            version: 1,
            form_id: formId,
            presentation_token:
              typeof presentationToken === "string" ? presentationToken : null,
            title: typeof title === "string" ? title : "",
            fields,
            actions,
          };
        }
        const controls = own(doc, "controls");
        if (kind === "widget" && version === 1 && Array.isArray(controls)) {
          const title = own(doc, "title");
          return {
            kind: "widget",
            version: 1,
            title: typeof title === "string" ? title : "",
            controls,
          };
        }
      }
    } catch {
      // Fall through to plain text.
    }
  }
  const fallbackText =
    typeof raw === "string"
      ? raw
      : typeof raw === "number" || typeof raw === "boolean" || typeof raw === "bigint"
        ? String(raw)
        : "";
  return { kind: "text", text: fallbackText };
}

/**
 * Extract tick interval subscriptions (in milliseconds) from `wants()`.
 * Requires a strict positive integer suffix (`time.tick:<ms>`).
 * @param {{ subscribe?: string[] }} wantsObj
 * @returns {number[]}
 */
export function parseTickIntervals(wantsObj) {
  const subs = own(wantsObj, "subscribe");
  if (!Array.isArray(subs)) return [];
  const intervals = [];
  for (let i = 0; i < subs.length; i++) {
    if (!Object.hasOwn(subs, i)) continue;
    const sub = subs[i];
    if (typeof sub === "string" && sub.startsWith("time.tick:")) {
      const suffix = sub.slice("time.tick:".length);
      if (/^\d+$/.test(suffix)) {
        const ms = Number.parseInt(suffix, 10);
        if (Number.isSafeInteger(ms) && ms > 0) {
          intervals.push(ms);
        }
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
  const subs = own(wantsObj, "subscribe");
  if (!Array.isArray(subs)) return false;
  for (let i = 0; i < subs.length; i++) {
    if (Object.hasOwn(subs, i) && subs[i] === "players") return true;
  }
  return false;
}

const SPECIAL_KEYS = Object.freeze({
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
});

/**
 * Encode a browser KeyboardEvent into terminal bytes understood by `Key.parse`.
 * Returns `null` for modifier-only keys or browser shortcuts (Cmd/Meta, etc.).
 * @param {{ key: string, ctrlKey?: boolean, altKey?: boolean, metaKey?: boolean }} event
 * @returns {string | null}
 */
export function encodeKeyEvent(event) {
  if (!event || typeof event !== "object" || event.metaKey) return null;
  const { key } = event;
  if (
    typeof key !== "string" ||
    !key ||
    key === "Unidentified" ||
    key === "Dead" ||
    key === "Process"
  ) {
    return null;
  }
  if (key === "Tab" && event.shiftKey && !event.ctrlKey && !event.altKey) {
    return "\x1b[Z";
  }
  if (Object.hasOwn(SPECIAL_KEYS, key)) {
    return event.ctrlKey || event.altKey ? null : SPECIAL_KEYS[key];
  }
  if (event.ctrlKey) {
    if (!event.altKey && key.length === 1 && /^[a-z]$/i.test(key)) {
      return String.fromCharCode(key.toLowerCase().charCodeAt(0) - 96);
    }
    return null;
  }
  if (key.length === 1) {
    return event.altKey ? `\x1b${key}` : key;
  }
  return null;
}
