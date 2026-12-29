/**
 * Embeddable `<roc-wasm-app>` custom element, fail-closed capability bridge
 * (`CapBridge`), and persistent live session pool (`WasmSessionPool`) for
 * `roc-web-wasm` (driving the `web_*` ABI v1 and `web_wants`/`web_update`
 * capability protocol specified in `../ABI.md`).
 *
 * Safe to import in Node.js (without `HTMLElement` or `customElements`) as well
 * as browsers. All DOM construction uses `createElement` / `textContent` only.
 */

import {
  WebWasmApp,
  encodeKeyEvent,
  parseTickIntervals,
  wantsPlayers,
} from "./runtime.mjs";
import { isSafeUrl, renderSurface, safeString, sanitizeControlChars } from "./renderer.mjs";

/**
 * Standard capability refusal error codes aligned with `id-caps` wire protocol
 * plus `isolation_boundary_violation` for embed-mode containment enforcement.
 */
export const CAP_ERRORS = Object.freeze({
  CAP_DENIED: "cap_denied",
  UNKNOWN_CAP: "unknown_cap",
  ISOLATION_BOUNDARY_VIOLATION: "isolation_boundary_violation",
  BAD_ARGS: "bad_args",
  FAILED: "failed",
});

/**
 * Registry of known capabilities with structural purity, impurity class,
 * sensor wildcard-exclusion flag, and cross-boundary integration flag.
 * Unknown capabilities fail closed as impure and denied even under `"*"`.
 */
export const CAP_REGISTRY = Object.freeze({
  // Pure capabilities (preserve structural purity)
  "layout.self": Object.freeze({
    purity: "pure",
    impurityKind: null,
    sensor: false,
    crossBoundary: false,
  }),
  "embed.slot": Object.freeze({
    purity: "pure",
    impurityKind: null,
    sensor: false,
    crossBoundary: false,
  }),

  // Impure runtime / subscription / ambient capabilities
  "time.tick": Object.freeze({
    purity: "impure",
    impurityKind: "nondeterministic",
    sensor: false,
    crossBoundary: false,
  }),
  "time.now": Object.freeze({
    purity: "impure",
    impurityKind: "nondeterministic",
    sensor: false,
    crossBoundary: false,
  }),
  players: Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "players.list": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "world.info": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "device.info": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "records.read": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "chat.history": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "chat.say": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  notify: Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "schedule.at": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "schedule.cancel": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "kv.get": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "kv.set": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "kv.delete": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "blob.get": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "blob.put": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "blob.delete": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "http.fetch": Object.freeze({
    purity: "impure",
    impurityKind: "external_io",
    sensor: false,
    crossBoundary: false,
  }),
  "net.connect": Object.freeze({
    purity: "impure",
    impurityKind: "external_io",
    sensor: false,
    crossBoundary: false,
  }),
  "stream.post": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "clipboard.read": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "clipboard.write": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "fs.sandbox.read": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "fs.sandbox.write": Object.freeze({
    purity: "impure",
    impurityKind: "state_write",
    sensor: false,
    crossBoundary: false,
  }),
  "exec.python": Object.freeze({
    purity: "impure",
    impurityKind: "external_io",
    sensor: false,
    crossBoundary: false,
  }),

  // 4-tier layout introspection ladder
  "layout.inspect.page": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "layout.inspect.pages": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: false,
    crossBoundary: false,
  }),
  "layout.inspect.background": Object.freeze({
    purity: "impure",
    impurityKind: "ambient_read",
    sensor: true,
    crossBoundary: false,
  }),

  // Cross-boundary integration capabilities
  "ipc.call": Object.freeze({
    purity: "impure",
    impurityKind: "cross_app_bridge",
    sensor: false,
    crossBoundary: true,
  }),
  "ipc.subscribe": Object.freeze({
    purity: "impure",
    impurityKind: "cross_app_bridge",
    sensor: false,
    crossBoundary: true,
  }),
  "layout.integrate": Object.freeze({
    purity: "impure",
    impurityKind: "cross_app_bridge",
    sensor: false,
    crossBoundary: true,
  }),
  "portal.send": Object.freeze({
    purity: "impure",
    impurityKind: "cross_app_bridge",
    sensor: false,
    crossBoundary: true,
  }),
});

function own(obj, key) {
  return obj !== null && typeof obj === "object" && Object.hasOwn(obj, key)
    ? obj[key]
    : undefined;
}

function hasControlChars(str) {
  for (let i = 0; i < str.length; i++) {
    const c = str.charCodeAt(i);
    if (c <= 0x1f || (c >= 0x7f && c <= 0x9f)) return true;
  }
  return false;
}

function sortedUnion(a, b) {
  return Array.from(new Set([...a, ...b])).sort();
}

function requiredCapForTier(tier) {
  if (tier === 0) return "layout.self";
  if (tier === 1) return "layout.inspect.page";
  if (tier === 2) return "layout.inspect.pages";
  if (tier === 3) return "layout.inspect.background";
  return "layout.self";
}

function cloneRect(rect) {
  if (!rect || typeof rect !== "object") {
    return { x: 0, y: 0, width: 0, height: 0 };
  }
  return {
    x: Number.isFinite(rect.x) ? rect.x : 0,
    y: Number.isFinite(rect.y) ? rect.y : 0,
    width: Number.isFinite(rect.width) ? rect.width : 0,
    height: Number.isFinite(rect.height) ? rect.height : 0,
  };
}

/**
 * Fail-closed capability bridge enforcing structural purity, sensor exclusion
 * from `"*"`, `embed` containment isolation (`isolation_boundary_violation`),
 * `integrate` upsert-union composition, and a bounded audit log.
 */
export class CapBridge {
  #sessionId;
  #appId;
  #mode;
  #allowed;
  /** @type {Map<string, (args: unknown, ctx: Record<string, unknown>) => unknown>} */
  #handlers;
  /** @type {Map<string, Set<(msg: unknown) => unknown>>} */
  #bus;
  #audit;
  #auditSeq;
  #maxAuditEntries;
  #parentBridge;

  /**
   * @param {{
   *   sessionId?: string,
   *   appId?: string,
   *   mode?: "embed" | "integrate",
   *   allowedCaps?: Iterable<string> | string | null,
   *   handlers?: Map<string, (args: unknown, ctx: Record<string, unknown>) => unknown> | Record<string, (args: unknown, ctx: Record<string, unknown>) => unknown>,
   *   parentBridge?: CapBridge | null,
   *   maxAuditEntries?: number,
   *   sharedBus?: Map<string, Set<(msg: unknown) => unknown>> | null,
   * }} [options]
   */
  constructor(options = undefined) {
    if (new.target !== CapBridge) {
      throw new TypeError("CapBridge cannot be subclassed");
    }
    const opts = options !== null && typeof options === "object" ? options : {};
    const rawSessionId = own(opts, "sessionId");
    const rawAppId = own(opts, "appId");
    const rawMode = own(opts, "mode");
    const rawAllowedCaps = own(opts, "allowedCaps");
    const rawHandlers = own(opts, "handlers");
    const rawParentBridge = own(opts, "parentBridge");
    const rawMaxAuditEntries = own(opts, "maxAuditEntries");
    const rawSharedBus = own(opts, "sharedBus");

    this.#sessionId =
      rawSessionId !== undefined ? safeString(rawSessionId, "anonymous") || "anonymous" : "anonymous";
    this.#appId =
      rawAppId !== undefined ? safeString(rawAppId, "unknown") || "unknown" : "unknown";
    this.#mode = rawMode === "integrate" ? "integrate" : "embed";
    this.#parentBridge = CapBridge.isCapBridge(rawParentBridge) ? rawParentBridge : null;
    this.#maxAuditEntries =
      Number.isInteger(rawMaxAuditEntries) && rawMaxAuditEntries > 0 ? rawMaxAuditEntries : 500;
    this.#handlers = new Map();
    if (rawHandlers instanceof Map) {
      for (const [k, v] of rawHandlers.entries()) {
        if (typeof k === "string" && typeof v === "function") {
          this.#handlers.set(k, v);
        }
      }
    } else if (rawHandlers && typeof rawHandlers === "object") {
      for (const k of Object.keys(rawHandlers)) {
        const fn = rawHandlers[k];
        if (typeof fn === "function") {
          this.#handlers.set(k, fn);
        }
      }
    }
    this.#audit = [];
    this.#auditSeq = 0;
    this.#bus = rawSharedBus instanceof Map ? rawSharedBus : new Map();

    let parsedCaps;
    if (rawAllowedCaps === null || rawAllowedCaps === undefined) {
      parsedCaps = ["layout.self"];
    } else if (typeof rawAllowedCaps === "string") {
      parsedCaps = CapBridge.parseCapsAttribute(rawAllowedCaps);
    } else if (
      typeof rawAllowedCaps === "object" &&
      !(rawAllowedCaps instanceof String) &&
      Object.prototype.toString.call(rawAllowedCaps) !== "[object String]" &&
      typeof rawAllowedCaps[Symbol.iterator] === "function"
    ) {
      parsedCaps = Array.from(rawAllowedCaps);
    } else {
      parsedCaps = [];
    }
    this.#allowed = new Set();
    for (const rawCap of parsedCaps) {
      if (typeof rawCap !== "string" || hasControlChars(rawCap)) continue;
      const trimmed = rawCap.trim();
      if (!trimmed) continue;
      if (trimmed !== "*" && CapBridge.normalizeCapName(trimmed) === null) continue;
      this.#allowed.add(trimmed);
    }
    Object.freeze(this);
  }

  get sessionId() {
    return this.#sessionId;
  }

  get appId() {
    return this.#appId;
  }

  get mode() {
    return this.#mode;
  }

  get parentBridge() {
    return this.#parentBridge;
  }

  /**
   * Unforgeable private-brand check returning `true` only for genuine,
   * non-proxied `CapBridge` instances. Rejects `Proxy` wrappers,
   * `Object.create(CapBridge.prototype)`, and `Object.create(bridge)`.
   * @param {unknown} value
   * @returns {value is CapBridge}
   */
  static isCapBridge(value) {
    return value !== null && typeof value === "object" && #sessionId in value;
  }

  /**
   * Normalize a capability identifier (stripping `:<interval>` from `time.tick:<ms>`).
   * Rejects C0/C1 control characters (including newlines) before trimming and
   * enforces strict positive integers on `time.tick:<ms>`.
   * @param {unknown} raw
   * @returns {string | null}
   */
  static normalizeCapName(raw) {
    if (typeof raw !== "string") return null;
    if (hasControlChars(raw)) return null;
    const trimmed = raw.trim();
    if (!trimmed) return null;
    if (trimmed.startsWith("time.tick:")) {
      const suffix = trimmed.slice("time.tick:".length);
      if (!/^\d+$/.test(suffix)) return null;
      const ms = Number.parseInt(suffix, 10);
      if (!Number.isSafeInteger(ms) || ms <= 0) return null;
      return "time.tick";
    }
    return trimmed;
  }

  /**
   * Parse an HTML `caps="..."` attribute into an array of capability names.
   * Defaults to pure minimal `["layout.self"]` when absent or empty.
   * @param {string | null | undefined} attr
   * @returns {string[]}
   */
  static parseCapsAttribute(attr) {
    if (attr === null || attr === undefined) return ["layout.self"];
    const raw = safeString(attr, "");
    if (hasControlChars(raw)) return ["layout.self"];
    const trimmed = raw.trim();
    if (!trimmed) return ["layout.self"];
    const parts = trimmed
      .split(/[ ,]+/)
      .map((s) => s.trim())
      .filter((s) => s.length > 0 && !hasControlChars(s));
    return parts.length > 0 ? Array.from(new Set(parts)) : ["layout.self"];
  }

  /**
   * Classify a capability name against `CAP_REGISTRY`.
   * Unregistered names fail closed as impure, sensor-excluded, and unknown.
   * @param {string} cap
   */
  static classifyCap(cap) {
    const base = CapBridge.normalizeCapName(cap);
    if (!base || base === "*") {
      return {
        known: false,
        cap: base ?? "",
        purity: "impure",
        impurityKind: "unknown",
        sensor: true,
        crossBoundary: false,
      };
    }
    if (Object.hasOwn(CAP_REGISTRY, base)) {
      const entry = CAP_REGISTRY[base];
      return {
        known: true,
        cap: base,
        purity: entry.purity,
        impurityKind: entry.impurityKind,
        sensor: entry.sensor,
        crossBoundary: entry.crossBoundary,
      };
    }
    // Unregistered capabilities fail closed as impure + sensor-excluded from "*".
    return {
      known: false,
      cap: base,
      purity: "impure",
      impurityKind: "unknown",
      sensor: true,
      crossBoundary: false,
    };
  }

  /**
   * Evaluate composition algebra for `embed` (isolated containment) vs
   * `integrate` (upsert union of pure and impure permission sets).
   * @param {"embed" | "integrate"} mode
   * @param {CapBridge} parentBridge
   * @param {CapBridge} childBridge
   */
  static compose(mode, parentBridge, childBridge) {
    if (!CapBridge.isCapBridge(parentBridge) || !CapBridge.isCapBridge(childBridge)) {
      throw new TypeError("CapBridge.compose requires CapBridge instances");
    }
    const parentEff = parentBridge.#effectivePermissions();
    const childEff = childBridge.#effectivePermissions();
    if (mode === "integrate") {
      const pure = sortedUnion(parentEff.pure, childEff.pure);
      const impure = sortedUnion(parentEff.impure, childEff.impure);
      const all = sortedUnion(pure, impure);
      const isPure = impure.length === 0;
      const makeUnified = () => ({
        mode: "integrate",
        pure: [...pure],
        impure: [...impure],
        all: [...all],
        isPure,
      });
      return {
        mode: "integrate",
        allowDirectIpc: true,
        isolationEnforced: false,
        unified: makeUnified(),
        parentEffective: makeUnified(),
        childEffective: makeUnified(),
      };
    }
    return {
      mode: "embed",
      allowDirectIpc: false,
      isolationEnforced: true,
      parentEffective: parentEff,
      childEffective: childEff,
    };
  }

  /**
   * Create an integrated `CapBridge` whose permission set is the upsert union
   * of `parentBridge` and `childBridge` (plus optional `extraCaps`).
   * @param {CapBridge} parentBridge
   * @param {CapBridge} childBridge
   * @param {{ sessionId?: string, appId?: string, extraCaps?: Iterable<string>, handlers?: Map<string, unknown> | Record<string, unknown>, sharedBus?: Map<string, Set<(msg: unknown) => unknown>>, maxAuditEntries?: number }} [opts]
   * @returns {CapBridge}
   */
  static integrate(parentBridge, childBridge, opts = undefined) {
    if (!CapBridge.isCapBridge(parentBridge) || !CapBridge.isCapBridge(childBridge)) {
      throw new TypeError("CapBridge.integrate requires CapBridge instances");
    }
    if (opts !== undefined && opts !== null && typeof opts !== "object") {
      throw new TypeError("CapBridge.integrate opts must be an object");
    }
    const safeOpts = opts ?? {};
    const rawExtraCaps = own(safeOpts, "extraCaps");
    const sanitizedExtraCaps = [];
    if (rawExtraCaps !== undefined && rawExtraCaps !== null) {
      if (
        typeof rawExtraCaps !== "object" ||
        rawExtraCaps instanceof String ||
        Object.prototype.toString.call(rawExtraCaps) === "[object String]" ||
        typeof rawExtraCaps[Symbol.iterator] !== "function"
      ) {
        throw new TypeError(
          "CapBridge.integrate opts.extraCaps must be an iterable of capability strings",
        );
      }
      for (const rawCap of rawExtraCaps) {
        if (typeof rawCap !== "string" || hasControlChars(rawCap)) continue;
        const trimmed = rawCap.trim();
        if (!trimmed) continue;
        if (trimmed !== "*" && CapBridge.normalizeCapName(trimmed) === null) continue;
        sanitizedExtraCaps.push(trimmed);
      }
    }
    const comp = CapBridge.compose("integrate", parentBridge, childBridge);
    const mergedCaps = sortedUnion(comp.unified.all, sanitizedExtraCaps);
    const rawSharedBus = own(safeOpts, "sharedBus");
    const sharedBus = rawSharedBus instanceof Map ? rawSharedBus : new Map();
    const mergedHandlers = new Map();
    for (const [k, v] of parentBridge.#handlers.entries()) mergedHandlers.set(k, v);
    for (const [k, v] of childBridge.#handlers.entries()) mergedHandlers.set(k, v);
    const rawHandlers = own(safeOpts, "handlers");
    if (rawHandlers instanceof Map) {
      for (const [k, v] of rawHandlers.entries()) {
        if (typeof k === "string" && typeof v === "function") mergedHandlers.set(k, v);
      }
    } else if (rawHandlers && typeof rawHandlers === "object") {
      for (const k of Object.keys(rawHandlers)) {
        const fn = rawHandlers[k];
        if (typeof fn === "function") mergedHandlers.set(k, fn);
      }
    }
    const rawSessionId = own(safeOpts, "sessionId");
    const rawAppId = own(safeOpts, "appId");
    const rawMaxAuditEntries = own(safeOpts, "maxAuditEntries");
    return new CapBridge({
      sessionId: rawSessionId ?? `${parentBridge.#sessionId}+${childBridge.#sessionId}`,
      appId: rawAppId ?? `${parentBridge.#appId}+${childBridge.#appId}`,
      mode: "integrate",
      allowedCaps: mergedCaps,
      handlers: mergedHandlers,
      parentBridge,
      sharedBus,
      ...(rawMaxAuditEntries !== undefined ? { maxAuditEntries: rawMaxAuditEntries } : {}),
    });
  }

  #recordAudit({ action, cap, decision, error = null, reason = null }) {
    this.#auditSeq += 1;
    this.#audit.push({
      seq: this.#auditSeq,
      ts: Date.now(),
      sessionId: this.#sessionId,
      appId: this.#appId,
      mode: this.#mode,
      action,
      cap,
      decision,
      error,
      reason,
    });
    if (this.#audit.length > this.#maxAuditEntries) {
      this.#audit.splice(0, this.#audit.length - this.#maxAuditEntries);
    }
  }

  /** Return a shallow copy of the audit log entries. */
  auditLog() {
    return this.#audit.map((entry) => ({ ...entry }));
  }

  #isAllowed(cap) {
    if (typeof cap !== "string" || hasControlChars(cap)) return false;
    const baseCap = CapBridge.normalizeCapName(cap);
    if (!baseCap) return false;
    const info = CapBridge.classifyCap(baseCap);
    if (!info.known) return false;
    if (info.crossBoundary && this.#mode === "embed") return false;
    const trimmed = cap.trim();
    if (this.#allowed.has(trimmed)) return true;
    if (baseCap !== trimmed && this.#allowed.has(baseCap)) return true;
    if (this.#allowed.has("*") && !info.sensor && !info.crossBoundary) {
      return true;
    }
    return false;
  }

  /**
   * Check whether a capability is allowed by this bridge (fail-closed).
   * Unknown capabilities are always denied; cross-boundary capabilities are
   * always denied in `"embed"` mode; sensor and cross-boundary capabilities are
   * excluded from wildcard `"*"` grants.
   * @param {string} cap
   * @returns {boolean}
   */
  isAllowed(cap) {
    return this.#isAllowed(cap);
  }

  /**
   * True iff every explicitly granted capability is known and structurally pure
   * (and `"*"` is not granted).
   * @returns {boolean}
   */
  isPure() {
    if (this.#allowed.has("*")) return false;
    for (const entry of this.#allowed) {
      const info = CapBridge.classifyCap(entry);
      if (!info.known || info.purity !== "pure") {
        return false;
      }
    }
    return true;
  }

  #effectivePermissions() {
    const pure = [];
    const impure = [];
    for (const entry of this.#allowed) {
      if (entry === "*") {
        impure.push("*");
        continue;
      }
      const info = CapBridge.classifyCap(entry);
      if (info.known && info.purity === "pure") {
        pure.push(entry);
      } else {
        impure.push(entry);
      }
    }
    pure.sort();
    impure.sort();
    const all = sortedUnion(pure, impure);
    return {
      mode: this.#mode,
      pure,
      impure,
      all,
      isPure: impure.length === 0,
    };
  }

  /**
   * Return normalized effective permission partition `{ mode, pure, impure, all, isPure }`.
   */
  effectivePermissions() {
    return this.#effectivePermissions();
  }

  /**
   * Authorize a host subscription (`players`, `time.tick:<ms>`, etc.).
   * @param {string} sub
   */
  canSubscribe(sub) {
    if (typeof sub !== "string" || hasControlChars(sub) || !sub.trim()) {
      this.#recordAudit({
        action: "subscribe",
        cap: safeString(sub, ""),
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason: "invalid subscription string",
      });
      return { ok: false, error: CAP_ERRORS.BAD_ARGS, reason: "invalid subscription string" };
    }
    const trimmed = sub.trim();
    if (trimmed.startsWith("time.tick:") && CapBridge.normalizeCapName(trimmed) === null) {
      this.#recordAudit({
        action: "subscribe",
        cap: trimmed,
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason: "time.tick interval must be a positive integer",
      });
      return {
        ok: false,
        error: CAP_ERRORS.BAD_ARGS,
        reason: "time.tick interval must be a positive integer",
      };
    }
    const info = CapBridge.classifyCap(trimmed);
    if (!info.known) {
      this.#recordAudit({
        action: "subscribe",
        cap: trimmed,
        decision: "deny",
        error: CAP_ERRORS.UNKNOWN_CAP,
        reason: `unknown capability "${trimmed}"`,
      });
      return {
        ok: false,
        error: CAP_ERRORS.UNKNOWN_CAP,
        reason: `unknown capability "${trimmed}"`,
      };
    }
    if (info.crossBoundary && this.#mode === "embed") {
      this.#recordAudit({
        action: "subscribe",
        cap: trimmed,
        decision: "deny",
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason: `cross-boundary subscription "${trimmed}" refused in embed mode`,
      });
      return {
        ok: false,
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason: `cross-boundary subscription "${trimmed}" refused in embed mode`,
      };
    }
    if (!this.#isAllowed(trimmed)) {
      this.#recordAudit({
        action: "subscribe",
        cap: trimmed,
        decision: "deny",
        error: CAP_ERRORS.CAP_DENIED,
        reason: `subscription "${trimmed}" is not granted`,
      });
      return {
        ok: false,
        error: CAP_ERRORS.CAP_DENIED,
        reason: `subscription "${trimmed}" is not granted`,
      };
    }
    this.#recordAudit({
      action: "subscribe",
      cap: trimmed,
      decision: "allow",
    });
    return { ok: true };
  }

  /**
   * Handle a single guest capability request following the standard wire format.
   * @param {{ id: string, cap: string, args?: unknown }} req
   */
  handleRequest(req) {
    const rawId = own(req, "id");
    const rawCap = own(req, "cap");
    const rawArgs = own(req, "args");
    if (
      !req ||
      typeof req !== "object" ||
      typeof rawId !== "string" ||
      !rawId ||
      hasControlChars(rawId) ||
      typeof rawCap !== "string" ||
      hasControlChars(rawCap) ||
      !rawCap.trim()
    ) {
      const id = typeof rawId === "string" ? rawId : "";
      this.#recordAudit({
        action: "request",
        cap: safeString(rawCap, ""),
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason: "request must provide non-empty string id and cap",
      });
      return {
        cap: "result",
        id,
        ok: false,
        error: CAP_ERRORS.BAD_ARGS,
        reason: "request must provide non-empty string id and cap",
      };
    }

    const cap = rawCap.trim();
    if (cap.startsWith("time.tick:") && CapBridge.normalizeCapName(cap) === null) {
      this.#recordAudit({
        action: "request",
        cap,
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason: "time.tick interval must be a positive integer",
      });
      return {
        cap: "result",
        id: rawId,
        ok: false,
        error: CAP_ERRORS.BAD_ARGS,
        reason: "time.tick interval must be a positive integer",
      };
    }

    const info = CapBridge.classifyCap(cap);
    if (!info.known) {
      this.#recordAudit({
        action: "request",
        cap,
        decision: "deny",
        error: CAP_ERRORS.UNKNOWN_CAP,
        reason: `unknown capability "${cap}"`,
      });
      return {
        cap: "result",
        id: rawId,
        ok: false,
        error: CAP_ERRORS.UNKNOWN_CAP,
        reason: `unknown capability "${cap}"`,
      };
    }

    if (info.crossBoundary && this.#mode === "embed") {
      this.#recordAudit({
        action: "request",
        cap,
        decision: "deny",
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason: `cross-boundary capability "${cap}" refused in embed mode`,
      });
      return {
        cap: "result",
        id: rawId,
        ok: false,
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason: `cross-boundary capability "${cap}" refused in embed mode`,
      };
    }

    if (!this.#isAllowed(cap)) {
      this.#recordAudit({
        action: "request",
        cap,
        decision: "deny",
        error: CAP_ERRORS.CAP_DENIED,
        reason: `capability "${cap}" is not granted`,
      });
      return {
        cap: "result",
        id: rawId,
        ok: false,
        error: CAP_ERRORS.CAP_DENIED,
        reason: `capability "${cap}" is not granted`,
      };
    }

    const handler = this.#handlers.get(cap) ?? this.#handlers.get(info.cap);
    try {
      let value;
      if (typeof handler === "function") {
        value = handler(rawArgs ?? {}, {
          sessionId: this.#sessionId,
          appId: this.#appId,
          cap,
          mode: this.#mode,
        });
      } else if (info.cap === "time.now") {
        value = { now_ms: Date.now() };
      } else if (info.cap === "device.info") {
        value = { platform: "roc-web-wasm", mode: this.#mode };
      } else if (info.cap === "layout.self") {
        value = { sessionId: this.#sessionId, appId: this.#appId, mode: this.#mode };
      } else {
        this.#recordAudit({
          action: "request",
          cap,
          decision: "deny",
          error: CAP_ERRORS.FAILED,
          reason: `no handler registered for "${cap}"`,
        });
        return {
          cap: "result",
          id: rawId,
          ok: false,
          error: CAP_ERRORS.FAILED,
          reason: `no handler registered for "${cap}"`,
        };
      }
      this.#recordAudit({ action: "request", cap, decision: "allow" });
      return { cap: "result", id: rawId, ok: true, value };
    } catch (err) {
      const reason = err instanceof Error ? err.message : safeString(err, "handler error");
      this.#recordAudit({
        action: "request",
        cap,
        decision: "deny",
        error: CAP_ERRORS.FAILED,
        reason,
      });
      return {
        cap: "result",
        id: rawId,
        ok: false,
        error: CAP_ERRORS.FAILED,
        reason,
      };
    }
  }

  /**
   * Register a scoped IPC message listener on this bridge's bus (used in `integrate` mode).
   * Returns an unsubscribe callback.
   * @param {string} targetSessionId
   * @param {(msg: { fromSessionId: string, toSessionId: string, cap: string, payload: unknown }) => unknown} listener
   * @returns {() => void}
   */
  onMessage(targetSessionId, listener) {
    const key = safeString(targetSessionId, "");
    if (!key || typeof listener !== "function") return () => {};
    if (!this.#bus.has(key)) {
      this.#bus.set(key, new Set());
    }
    const set = this.#bus.get(key);
    set.add(listener);
    return () => {
      set.delete(listener);
      if (set.size === 0) this.#bus.delete(key);
    };
  }

  /**
   * Perform a cross-boundary IPC call.
   * Always refused in `"embed"` mode with `isolation_boundary_violation`.
   * In `"integrate"` mode, requires a known `crossBoundary: true` capability
   * explicitly granted to this bridge, clones payloads and listener responses
   * with `structuredClone`, and isolates throwing listeners so fan-out and
   * audit logging always complete.
   * @param {{ fromSessionId?: string, toSessionId?: string, cap?: string, payload?: unknown }} call
   */
  invokeCrossBoundary(call = undefined) {
    const safeCall = call !== null && typeof call === "object" ? call : {};
    const rawFrom = own(safeCall, "fromSessionId");
    const rawTo = own(safeCall, "toSessionId");
    const rawCap = own(safeCall, "cap");
    const rawPayload = own(safeCall, "payload");
    const fromSessionId = rawFrom !== undefined ? rawFrom : this.#sessionId;
    const toSessionId = rawTo !== undefined ? rawTo : "*";
    const cap = rawCap !== undefined ? rawCap : "ipc.call";
    const payload = rawPayload !== undefined ? rawPayload : null;
    const safeCap = safeString(cap, "");
    if (this.#mode !== "integrate") {
      const reason = "cross-boundary call refused in embed mode";
      this.#recordAudit({
        action: "cross_boundary",
        cap: safeCap,
        decision: "deny",
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason,
      });
      return {
        ok: false,
        error: CAP_ERRORS.ISOLATION_BOUNDARY_VIOLATION,
        reason,
        cap: safeCap,
        mode: this.#mode,
      };
    }

    if (typeof cap !== "string" || hasControlChars(cap) || !cap.trim()) {
      const reason = "cross-boundary call requires a valid capability string";
      this.#recordAudit({
        action: "cross_boundary",
        cap: safeCap,
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason,
      });
      return { ok: false, error: CAP_ERRORS.BAD_ARGS, reason, cap: safeCap };
    }

    const trimmedCap = cap.trim();
    const info = CapBridge.classifyCap(trimmedCap);
    if (!info.known) {
      const reason = `unknown capability "${trimmedCap}"`;
      this.#recordAudit({
        action: "cross_boundary",
        cap: trimmedCap,
        decision: "deny",
        error: CAP_ERRORS.UNKNOWN_CAP,
        reason,
      });
      return { ok: false, error: CAP_ERRORS.UNKNOWN_CAP, reason, cap: trimmedCap };
    }

    if (!info.crossBoundary) {
      const reason = `capability "${trimmedCap}" is not a cross-boundary capability`;
      this.#recordAudit({
        action: "cross_boundary",
        cap: trimmedCap,
        decision: "deny",
        error: CAP_ERRORS.CAP_DENIED,
        reason,
      });
      return { ok: false, error: CAP_ERRORS.CAP_DENIED, reason, cap: trimmedCap };
    }

    if (!this.#isAllowed(trimmedCap)) {
      const reason = `cross-boundary capability "${trimmedCap}" is not granted`;
      this.#recordAudit({
        action: "cross_boundary",
        cap: trimmedCap,
        decision: "deny",
        error: CAP_ERRORS.CAP_DENIED,
        reason,
      });
      return { ok: false, error: CAP_ERRORS.CAP_DENIED, reason, cap: trimmedCap };
    }

    let cloned;
    try {
      cloned = structuredClone(payload);
    } catch (err) {
      const reason = err instanceof Error ? err.message : "payload is not structured-cloneable";
      this.#recordAudit({
        action: "cross_boundary",
        cap: trimmedCap,
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason,
      });
      return { ok: false, error: CAP_ERRORS.BAD_ARGS, reason, cap: trimmedCap };
    }

    const targets = new Set();
    const targetKey = safeString(toSessionId, "*");
    const fromId = safeString(fromSessionId, this.#sessionId);
    if (this.#bus.has(targetKey)) {
      for (const fn of this.#bus.get(targetKey)) targets.add(fn);
    }
    if (targetKey !== "*" && this.#bus.has("*")) {
      for (const fn of this.#bus.get("*")) targets.add(fn);
    }

    const responses = [];
    const errors = [];
    let delivered = 0;
    for (const listener of targets) {
      const msg = {
        fromSessionId: fromId,
        toSessionId: targetKey,
        cap: trimmedCap,
        payload: structuredClone(cloned),
      };
      delivered += 1;
      try {
        const rawResp = listener(msg);
        try {
          responses.push(structuredClone(rawResp));
        } catch {
          responses.push(undefined);
        }
      } catch (err) {
        const errMsg = err instanceof Error ? err.message : safeString(err, "listener error");
        errors.push(errMsg);
        responses.push(undefined);
      }
    }

    this.#recordAudit({
      action: "cross_boundary",
      cap: trimmedCap,
      decision: "allow",
      reason: errors.length > 0 ? `delivered with ${errors.length} listener error(s)` : null,
    });
    const out = { ok: true, delivered, responses };
    if (errors.length > 0) {
      out.errors = errors;
    }
    return out;
  }

  /**
   * Gate the 4-tier layout introspection ladder (subsumption: 0 <= 1 <= 2 <= 3).
   * Tier 3 (`layout.inspect.background`) is sensor-like and excluded from `"*"`.
   * @param {number} tier
   */
  inspectTierAllowed(tier) {
    if (!Number.isInteger(tier) || tier < 0 || tier > 3) {
      this.#recordAudit({
        action: "inspect",
        cap: `tier:${safeString(tier, "invalid")}`,
        decision: "deny",
        error: CAP_ERRORS.BAD_ARGS,
        reason: "introspection tier must be an integer 0..3",
      });
      return {
        ok: false,
        error: CAP_ERRORS.BAD_ARGS,
        tier,
        reason: "introspection tier must be an integer 0..3",
      };
    }

    const requiredCap = requiredCapForTier(tier);
    const hasBg = this.#isAllowed("layout.inspect.background");
    const hasPages = hasBg || this.#isAllowed("layout.inspect.pages");
    const hasPage = hasPages || this.#isAllowed("layout.inspect.page");
    const hasSelf = hasPage || this.#isAllowed("layout.self");

    const allowed =
      tier === 0 ? hasSelf : tier === 1 ? hasPage : tier === 2 ? hasPages : hasBg;

    if (!allowed) {
      const reason = `tier ${tier} introspection requires "${requiredCap}"`;
      this.#recordAudit({
        action: "inspect",
        cap: requiredCap,
        decision: "deny",
        error: CAP_ERRORS.CAP_DENIED,
        reason,
      });
      return {
        ok: false,
        error: CAP_ERRORS.CAP_DENIED,
        tier,
        requiredCap,
        reason,
      };
    }

    this.#recordAudit({
      action: "inspect",
      cap: requiredCap,
      decision: "allow",
    });
    return { ok: true, tier };
  }
}

Object.freeze(CapBridge.prototype);
Object.freeze(CapBridge);

const isGenuineCapBridge = CapBridge.isCapBridge;
const capBridgeIsPure = CapBridge.prototype.isPure;
const capBridgeCanSubscribe = CapBridge.prototype.canSubscribe;
const capBridgeInspectTierAllowed = CapBridge.prototype.inspectTierAllowed;
const capBridgeInvokeCrossBoundary = CapBridge.prototype.invokeCrossBoundary;
const capBridgeModeGetter = /** @type {() => "embed" | "integrate"} */ (
  Object.getOwnPropertyDescriptor(CapBridge.prototype, "mode")?.get
);

// Match the replay verifier's first eight distinct tick subscriptions.
// Browsers coerce longer delays to a signed 32-bit value, potentially
// turning an out-of-range request into a rapid interval.
export function hostTickIntervals(wants) {
  return [...new Set(parseTickIntervals(wants))].slice(0, 8).filter(ms => ms <= 0x7fffffff);
}

/**
 * Persistent host session pool managing live `WebWasmApp` instances across
 * layout/tab/page switches without resetting WASM state when backgrounded.
 * Raw `WebWasmApp` instances remain encapsulated in `#sessions`.
 */
export class WasmSessionPool {
  /** @type {Map<string, any>} */
  #sessions = new Map();
  /** @type {((src: string, seed: bigint) => Promise<WebWasmApp>) | null} */
  #loader = null;
  #nextId = 1;
  /** @type {Map<string, number>} */
  #mountSeq = new Map();
  /** @type {Map<string, number>} */
  #inFlightMounts = new Map();

  /**
   * @param {{ loader?: ((src: string, seed: bigint) => Promise<WebWasmApp>) | null }} [options]
   */
  constructor(options = undefined) {
    if (new.target !== WasmSessionPool) {
      throw new TypeError("WasmSessionPool cannot be subclassed");
    }
    const rawLoader = own(options, "loader");
    this.#loader = typeof rawLoader === "function" ? rawLoader : null;
    Object.freeze(this);
  }

  /**
   * Unforgeable private-brand check returning `true` only for genuine,
   * non-proxied `WasmSessionPool` instances.
   * @param {unknown} value
   * @returns {value is WasmSessionPool}
   */
  static isSessionPool(value) {
    return value !== null && typeof value === "object" && #sessions in value;
  }

  #bumpMountSeq(sid) {
    const next = (this.#mountSeq.get(sid) ?? 0) + 1;
    this.#mountSeq.set(sid, next);
    return next;
  }

  #opaqueDescriptor(session, { includeEscalated = false, includeTelemetry = true } = {}) {
    const desc = {
      sessionId: session.sessionId,
      appId: session.appId,
      slotId: session.slotId,
      pageId: session.pageId,
      status: session.status,
      mode: session.mode,
      rect: cloneRect(session.rect),
      focused: Boolean(session.focused),
      isPure: capBridgeIsPure.call(session.capBridge),
    };
    if (includeTelemetry) {
      desc.tickCount = session.tickCount;
      desc.lastActiveAt = session.lastActiveAt;
    }
    if (includeEscalated) {
      desc.escalated = Boolean(session.escalated);
    }
    return desc;
  }

  #requireSession(sessionId) {
    const sid = safeString(sessionId, "");
    const session = sid ? this.#sessions.get(sid) : undefined;
    if (!session) {
      throw new Error(`unknown or destroyed WASM session "${sid}"`);
    }
    return session;
  }

  /** Number of live sessions in the pool. */
  get size() {
    return this.#sessions.size;
  }

  /** @param {string} sessionId */
  has(sessionId) {
    const sid = safeString(sessionId, "");
    return sid ? this.#sessions.has(sid) : false;
  }

  /** Return the normalized source URL associated with a live session, or `null`. */
  getSessionSrc(sessionId) {
    const sid = safeString(sessionId, "");
    const session = sid ? this.#sessions.get(sid) : undefined;
    return session ? session.src ?? null : null;
  }

  /**
   * Mount a new WASM session or re-attach an existing live session without
   * restarting its WASM model.
   * @param {{
   *   sessionId?: string,
   *   appId?: string,
   *   slotId?: string | null,
   *   pageId?: string,
   *   mode?: "embed" | "integrate",
   *   rect?: { x?: number, y?: number, width?: number, height?: number } | null,
   *   container?: Element | null,
   *   focused?: boolean,
   *   escalated?: boolean,
   *   capBridge?: CapBridge | null,
   *   allowedCaps?: Iterable<string> | string | null,
   *   src?: string | null,
   *   bytes?: BufferSource | null,
   *   seed?: number | bigint,
   *   app?: WebWasmApp | null,
   *   replace?: boolean,
   *   shouldCommit?: (() => boolean | "foreground" | "background" | "abort" | null) | null,
   * }} options
   */
  async mount(options = undefined) {
    const safeOpts = options !== null && typeof options === "object" ? options : {};
    const rawSessionId = own(safeOpts, "sessionId");
    const rawSrc = own(safeOpts, "src");
    const rawCapBridge = own(safeOpts, "capBridge");
    const rawReplace = own(safeOpts, "replace");
    const rawShouldCommit = own(safeOpts, "shouldCommit");
    const rawSlotId = own(safeOpts, "slotId");
    const rawPageId = own(safeOpts, "pageId");
    const rawRect = own(safeOpts, "rect");
    const rawContainer = own(safeOpts, "container");
    const rawFocused = own(safeOpts, "focused");
    const rawEscalated = own(safeOpts, "escalated");
    const rawAppId = own(safeOpts, "appId");
    const rawMode = own(safeOpts, "mode");
    const rawAllowedCaps = own(safeOpts, "allowedCaps");
    const rawSeed = own(safeOpts, "seed");
    const rawApp = own(safeOpts, "app");
    const rawBytes = own(safeOpts, "bytes");

    const rawSidClean =
      typeof rawSessionId === "string" && rawSessionId.trim()
        ? sanitizeControlChars(rawSessionId.trim(), false)
        : "";
    const sid = rawSidClean || `wasm-session-${this.#nextId++}`;

    if (rawCapBridge !== undefined && rawCapBridge !== null && !isGenuineCapBridge(rawCapBridge)) {
      throw new TypeError("WasmSessionPool.mount capBridge must be a CapBridge instance");
    }

    if (rawSrc !== undefined && rawSrc !== null && !isSafeUrl(rawSrc)) {
      if (this.#inFlightMounts.has(sid)) {
        this.#bumpMountSeq(sid);
      }
      const desc =
        sanitizeControlChars(safeString(rawSrc, "<invalid>"), false) || "<invalid>";
      throw new Error(`unsafe WASM module URL rejected: ${desc}`);
    }

    const normalizedSrc =
      typeof rawSrc === "string" && rawSrc.trim() ? rawSrc.trim() : null;
    const forceReplace = rawReplace === true;
    const appId = typeof rawAppId === "string" && rawAppId ? rawAppId : "app";
    const mode = rawMode === "integrate" ? "integrate" : "embed";
    const seed = BigInt(rawSeed ?? 0n);
    const pageId = typeof rawPageId === "string" && rawPageId ? rawPageId : "default";

    const existing = this.#sessions.get(sid);
    const shouldReplaceExisting =
      forceReplace ||
      (existing !== undefined &&
        normalizedSrc !== null &&
        existing.src !== null &&
        normalizedSrc !== existing.src);

    if (existing && !shouldReplaceExisting) {
      if (this.#inFlightMounts.has(sid)) {
        // Supersede any stale in-flight mount for this sessionId.
        this.#bumpMountSeq(sid);
      }
      if (rawSlotId !== undefined) existing.slotId = rawSlotId;
      if (rawPageId !== undefined) existing.pageId = safeString(rawPageId, existing.pageId);
      if (rawRect !== undefined) existing.rect = cloneRect(rawRect);
      if (rawContainer !== undefined) existing.container = rawContainer;
      existing.focused = rawFocused ?? true;
      if (rawEscalated !== undefined) existing.escalated = Boolean(rawEscalated);
      existing.status = "foreground";
      existing.lastActiveAt = Date.now();
      return {
        sessionId: existing.sessionId,
        appId: existing.appId,
        slotId: existing.slotId,
        pageId: existing.pageId,
        status: existing.status,
        mode: existing.mode,
        reused: true,
        aborted: false,
        capBridge: existing.capBridge,
      };
    }

    const hasApp = rawApp instanceof WebWasmApp;
    if (!hasApp && !rawBytes && !normalizedSrc) {
      throw new Error(`WasmSessionPool.mount("${sid}") requires app, bytes, or src`);
    }

    const seq = this.#bumpMountSeq(sid);
    this.#inFlightMounts.set(sid, (this.#inFlightMounts.get(sid) ?? 0) + 1);
    try {
      /** @type {WebWasmApp} */
      let app;
      if (hasApp) {
        app = rawApp;
      } else if (rawBytes) {
        app = await WebWasmApp.instantiate(rawBytes, seed);
      } else {
        if (this.#loader) {
          app = await this.#loader(normalizedSrc, seed);
        } else {
          app = await WebWasmApp.load(normalizedSrc, seed);
        }
      }

      // Layer 1 check: another mount/replace/reuse/destroy superseded this load.
      if (this.#mountSeq.get(sid) !== seq) {
        return {
          sessionId: sid,
          appId,
          slotId: rawSlotId ?? null,
          pageId,
          status: "aborted",
          mode,
          reused: false,
          aborted: true,
          capBridge: null,
        };
      }

      // Layer 2 check: caller-supplied commit predicate (e.g. element generation/state).
      let commitStatus = "foreground";
      if (typeof rawShouldCommit === "function") {
        const decision = rawShouldCommit();
        if (decision === false || decision === null || decision === "abort") {
          return {
            sessionId: sid,
            appId,
            slotId: rawSlotId ?? null,
            pageId,
            status: "aborted",
            mode,
            reused: false,
            aborted: true,
            capBridge: null,
          };
        }
        if (decision === "background") {
          commitStatus = "background";
        }
      }

      const capBridge =
        rawCapBridge ??
        new CapBridge({
          sessionId: sid,
          appId,
          mode,
          allowedCaps: rawAllowedCaps ?? ["layout.self"],
        });

      const session = {
        sessionId: sid,
        appId,
        src: normalizedSrc,
        slotId: rawSlotId ?? null,
        pageId,
        status: commitStatus,
        mode: capBridgeModeGetter.call(capBridge),
        rect: cloneRect(rawRect),
        focused: commitStatus === "background" ? false : (rawFocused ?? true),
        tickCount: 0,
        lastActiveAt: Date.now(),
        escalated: Boolean(rawEscalated),
        capBridge,
        app,
        container: commitStatus === "background" ? null : (rawContainer ?? null),
        lastTickAtByInterval: new Map(),
        joinedPlayers: new Set(),
      };

      // Retire any replaced prior session cleanly before atomic swap.
      const previous = this.#sessions.get(sid);
      if (previous) {
        previous.status = "destroyed";
        previous.container = null;
      }
      this.#sessions.set(sid, session);
      return {
        sessionId: session.sessionId,
        appId: session.appId,
        slotId: session.slotId,
        pageId: session.pageId,
        status: session.status,
        mode: session.mode,
        reused: false,
        aborted: false,
        capBridge: session.capBridge,
      };
    } finally {
      const remaining = (this.#inFlightMounts.get(sid) ?? 1) - 1;
      if (remaining <= 0) {
        this.#inFlightMounts.delete(sid);
        this.#mountSeq.delete(sid);
      } else {
        this.#inFlightMounts.set(sid, remaining);
      }
    }
  }

  /** Detach DOM container while keeping WASM session alive. */
  detach(sessionId) {
    const sid = safeString(sessionId, "");
    const session = sid ? this.#sessions.get(sid) : undefined;
    if (!session) return false;
    session.container = null;
    session.status = "detached";
    session.focused = false;
    return true;
  }

  /** Move session to background while keeping live WASM state tickable. */
  background(sessionId) {
    const sid = safeString(sessionId, "");
    const session = sid ? this.#sessions.get(sid) : undefined;
    if (!session) return false;
    session.status = "background";
    session.focused = false;
    return true;
  }

  /** Restore a background/detached session to foreground without restarting WASM. */
  foreground(sessionId, opts = undefined) {
    const session = this.#requireSession(sessionId);
    const safeOpts = opts !== null && typeof opts === "object" ? opts : {};
    const container = own(safeOpts, "container");
    const slotId = own(safeOpts, "slotId");
    const pageId = own(safeOpts, "pageId");
    const rect = own(safeOpts, "rect");
    const rawFocused = own(safeOpts, "focused");
    if (container !== undefined) session.container = container;
    if (slotId !== undefined) session.slotId = slotId;
    if (pageId !== undefined) session.pageId = safeString(pageId, session.pageId);
    if (rect !== undefined) session.rect = cloneRect(rect);
    session.status = "foreground";
    session.focused = rawFocused !== undefined ? Boolean(rawFocused) : true;
    session.lastActiveAt = Date.now();
    return this.#opaqueDescriptor(session);
  }

  /** Update session layout rect `{ x, y, width, height }` and return a defensive clone. */
  setRect(sessionId, rect) {
    const session = this.#requireSession(sessionId);
    session.rect = cloneRect(rect);
    return cloneRect(session.rect);
  }

  /** Mark or clear a session's escalated activity flag (visible at Tier 3). */
  setEscalated(sessionId, escalated) {
    const session = this.#requireSession(sessionId);
    session.escalated = Boolean(escalated);
    return session.escalated;
  }

  /** Check whether `participant` has already joined this live session. */
  hasJoinedPlayer(sessionId, participant) {
    return this.#requireSession(sessionId).joinedPlayers.has(participant);
  }

  /**
   * Join `participant` at most once per live session (avoiding duplicate
   * `players:joined` host events across `<roc-wasm-app>` remounts).
   * @returns {boolean} True iff a new `players:joined` event was sent.
   */
  ensurePlayerJoined(sessionId, participant = 1) {
    const session = this.#requireSession(sessionId);
    if (session.joinedPlayers.has(participant)) return false;
    if (!wantsPlayers(session.app.wants())) return false;
    const gate = capBridgeCanSubscribe.call(session.capBridge, "players");
    if (!gate.ok) return false;
    session.joinedPlayers.add(participant);
    session.app.sendHostEvent({
      cap: "players",
      event: "joined",
      participant: { id: participant, name: `p${participant}` },
    });
    session.lastActiveAt = Date.now();
    return true;
  }

  /** Deliver participant input to a live session. */
  sendInput(sessionId, participant, text) {
    const session = this.#requireSession(sessionId);
    session.app.update(participant, text);
    session.lastActiveAt = Date.now();
  }

  /** Deliver a structured host event (participant 0) to a live session. */
  sendHostEvent(sessionId, eventObj) {
    const session = this.#requireSession(sessionId);
    session.app.sendHostEvent(eventObj);
    if (eventObj && typeof eventObj === "object" && own(eventObj, "cap") === "players") {
      const participant = own(eventObj, "participant");
      const pid = own(participant, "id");
      const evKind = own(eventObj, "event");
      if (typeof pid === "number") {
        if (evKind === "joined") {
          session.joinedPlayers.add(pid);
        } else if (evKind === "left") {
          session.joinedPlayers.delete(pid);
        }
      }
    }
    session.lastActiveAt = Date.now();
  }

  /** Read current view (or viewport-aware `layout(width, height)` when positive). */
  getView(sessionId, opts = undefined) {
    const session = this.#requireSession(sessionId);
    const width = own(opts, "width");
    const height = own(opts, "height");
    if (
      Number.isInteger(width) &&
      width > 0 &&
      Number.isInteger(height) &&
      height > 0
    ) {
      return session.app.layout(width, height);
    }
    return session.app.view();
  }

  getRecords(sessionId) {
    return this.#requireSession(sessionId).app.records();
  }

  getRecordsRaw(sessionId) {
    return this.#requireSession(sessionId).app.recordsRaw();
  }

  getWants(sessionId) {
    return this.#requireSession(sessionId).app.wants();
  }

  getSnapshot(sessionId) {
    return this.#requireSession(sessionId).app.snapshot();
  }

  restoreSnapshot(sessionId, snapshotText) {
    const session = this.#requireSession(sessionId);
    session.app.restore(snapshotText);
    session.lastActiveAt = Date.now();
  }

  getCapBridge(sessionId) {
    return this.#requireSession(sessionId).capBridge;
  }

  /** Destroy and remove a session from the pool (and invalidate any in-flight mount). */
  destroy(sessionId) {
    const sid = safeString(sessionId, "");
    if (!sid) return false;
    if (this.#inFlightMounts.has(sid)) {
      this.#bumpMountSeq(sid);
    }
    const session = this.#sessions.get(sid);
    if (!session) return false;
    session.status = "destroyed";
    session.container = null;
    this.#sessions.delete(sid);
    return true;
  }

  /**
   * Return opaque metadata descriptors only (never exposes WASM instances,
   * memory buffers, or model handles).
   * @param {{ status?: string | null, pageId?: string | null }} [filter]
   */
  listSessions(filter = undefined) {
    const rawStatus = own(filter, "status");
    const rawPageId = own(filter, "pageId");
    const status = rawStatus !== undefined ? rawStatus : null;
    const pageId = rawPageId !== undefined ? rawPageId : null;
    const out = [];
    for (const session of this.#sessions.values()) {
      if (status !== null && session.status !== status) continue;
      if (pageId !== null && session.pageId !== pageId) continue;
      out.push(this.#opaqueDescriptor(session));
    }
    return out;
  }

  /**
   * Tick live background (or all) sessions that subscribe to `time.tick:<ms>`
   * AND are authorized by their `CapBridge`.
   * @param {number} [nowMs=Date.now()]
   * @param {{ onlyBackground?: boolean, respectInterval?: boolean }} [opts]
   */
  tickBackground(nowMs = Date.now(), opts = undefined) {
    const rawOnlyBg = own(opts, "onlyBackground");
    const rawRespect = own(opts, "respectInterval");
    const onlyBackground = rawOnlyBg !== undefined ? Boolean(rawOnlyBg) : true;
    const respectInterval = rawRespect !== undefined ? Boolean(rawRespect) : false;
    const results = [];
    for (const session of this.#sessions.values()) {
      if (
        onlyBackground &&
        session.status !== "background" &&
        session.status !== "detached"
      ) {
        continue;
      }
      const intervals = hostTickIntervals(session.app.wants());
      for (const intervalMs of intervals) {
        const subName = `time.tick:${intervalMs}`;
        const gate = capBridgeCanSubscribe.call(session.capBridge, subName);
        if (!gate.ok) {
          results.push({
            sessionId: session.sessionId,
            appId: session.appId,
            ticked: false,
            intervalMs,
            denied: true,
            error: gate.error,
          });
          continue;
        }
        if (respectInterval) {
          const prev = session.lastTickAtByInterval.get(intervalMs);
          if (prev !== undefined && nowMs - prev < intervalMs) {
            continue;
          }
        }
        session.app.sendHostEvent({
          cap: "time.tick",
          interval: intervalMs,
          now: nowMs,
        });
        session.tickCount += 1;
        session.lastActiveAt = nowMs;
        session.lastTickAtByInterval.set(intervalMs, nowMs);
        results.push({
          sessionId: session.sessionId,
          appId: session.appId,
          ticked: true,
          intervalMs,
          tickCount: session.tickCount,
        });
      }
    }
    return results;
  }

  /**
   * Enforce the 4-tier layout introspection escalation ladder:
   * - Tier 0 (`layout.self`): own session metadata only.
   * - Tier 1 (`layout.inspect.page`): visible slots on the requester's page.
   * - Tier 2 (`layout.inspect.pages`): visible slots across all pages.
   * - Tier 3 (`layout.inspect.background`, excluded from `*`): also background,
   *   detached, and escalated sessions.
   * @param {number} tier
   * @param {{ requesterSessionId?: string | null, capBridge?: CapBridge | null }} [opts]
   */
  inspect(tier, opts = undefined) {
    const safeOpts = opts !== null && typeof opts === "object" ? opts : {};
    const rawReqSid = own(safeOpts, "requesterSessionId");
    const rawCapBridge = own(safeOpts, "capBridge");
    const reqSid = rawReqSid !== undefined && rawReqSid !== null ? safeString(rawReqSid, "") : "";
    const requester = reqSid ? this.#sessions.get(reqSid) ?? null : null;

    let bridge = null;
    if (rawCapBridge !== undefined && rawCapBridge !== null) {
      if (!isGenuineCapBridge(rawCapBridge)) {
        return {
          ok: false,
          error: CAP_ERRORS.CAP_DENIED,
          tier,
          requiredCap: requiredCapForTier(tier),
          reason: "invalid CapBridge provided for introspection",
        };
      }
      bridge = rawCapBridge;
    } else {
      bridge = requester?.capBridge ?? null;
    }

    if (!bridge || !isGenuineCapBridge(bridge)) {
      return {
        ok: false,
        error: CAP_ERRORS.CAP_DENIED,
        tier,
        requiredCap: requiredCapForTier(tier),
        reason: "no CapBridge provided for introspection",
      };
    }

    const gate = capBridgeInspectTierAllowed.call(bridge, tier);
    if (!gate.ok) {
      return gate;
    }

    const includeTier3 = tier >= 3;
    const descOpts = {
      includeEscalated: includeTier3,
      includeTelemetry: includeTier3,
    };
    const selfDesc = requester ? this.#opaqueDescriptor(requester, descOpts) : null;
    if (tier === 0) {
      return { ok: true, tier: 0, self: selfDesc };
    }

    if (tier === 1) {
      const pageId = requester?.pageId ?? "default";
      const slots = [];
      for (const session of this.#sessions.values()) {
        if (session.status === "foreground" && session.pageId === pageId) {
          slots.push(this.#opaqueDescriptor(session, descOpts));
        }
      }
      return { ok: true, tier: 1, pageId, self: selfDesc, slots };
    }

    /** @type {Record<string, Array<ReturnType<WasmSessionPool["listSessions"]>[number]>>} */
    const pages = Object.create(null);
    for (const session of this.#sessions.values()) {
      if (session.status !== "foreground") continue;
      const desc = this.#opaqueDescriptor(session, descOpts);
      if (!Object.hasOwn(pages, desc.pageId)) pages[desc.pageId] = [];
      pages[desc.pageId].push(desc);
    }

    if (tier === 2) {
      return { ok: true, tier: 2, self: selfDesc, pages };
    }

    const background = [];
    const escalated = [];
    for (const session of this.#sessions.values()) {
      const desc = this.#opaqueDescriptor(session, descOpts);
      if (session.status === "background" || session.status === "detached") {
        background.push(desc);
      }
      if (session.escalated) {
        escalated.push(desc);
      }
    }

    return {
      ok: true,
      tier: 3,
      self: selfDesc,
      pages,
      background,
      escalated,
    };
  }
}

Object.freeze(WasmSessionPool.prototype);
Object.freeze(WasmSessionPool);

/** Shared default `WasmSessionPool` used by `<roc-wasm-app>` unless overridden. */
export const defaultSessionPool = new WasmSessionPool();

const SHADOW_STYLES = `
:host {
  display: block;
  box-sizing: border-box;
  contain: content;
}
.roc-stage {
  outline: none;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.roc-stage[hidden],
.roc-fallback[hidden],
.roc-error[hidden] {
  display: none;
}
.roc-error {
  padding: 0.5rem 0.75rem;
  border: 1px solid #c94a4a;
  border-radius: 4px;
  color: #ff6b6b;
  font-size: 0.875rem;
  white-space: pre-wrap;
}
.screen-grid {
  white-space: pre;
  line-height: 1.25;
}
.screen-bold {
  font-weight: 700;
}
`;

/**
 * Minimal Node-safe fallback base class when `globalThis.HTMLElement` is absent.
 */
class FallbackHTMLElement {
  constructor() {
    this._attrs = new Map();
    this._listeners = new Map();
  }
  getAttribute(name) {
    return this._attrs.has(name) ? this._attrs.get(name) : null;
  }
  setAttribute(name, value) {
    const oldVal = this.getAttribute(name);
    const nextVal = String(value);
    this._attrs.set(name, nextVal);
    if (typeof this.attributeChangedCallback === "function") {
      const obs = this.constructor?.observedAttributes ?? [];
      if (obs.includes(name) && oldVal !== nextVal) {
        this.attributeChangedCallback(name, oldVal, nextVal);
      }
    }
  }
  removeAttribute(name) {
    const oldVal = this.getAttribute(name);
    this._attrs.delete(name);
    if (typeof this.attributeChangedCallback === "function") {
      const obs = this.constructor?.observedAttributes ?? [];
      if (obs.includes(name) && oldVal !== null) {
        this.attributeChangedCallback(name, oldVal, null);
      }
    }
  }
  hasAttribute(name) {
    return this._attrs.has(name);
  }
  addEventListener(type, listener) {
    if (!this._listeners.has(type)) this._listeners.set(type, new Set());
    this._listeners.get(type).add(listener);
  }
  removeEventListener(type, listener) {
    this._listeners.get(type)?.delete(listener);
  }
  dispatchEvent(event) {
    const listeners = this._listeners.get(event?.type);
    if (!listeners) return true;
    for (const fn of listeners) fn.call(this, event);
    return !event?.defaultPrevented;
  }
}

let elementSessionCounter = 1;

/**
 * Factory creating the `<roc-wasm-app>` Custom Element class on top of any
 * `HTMLElement` base class (real browser `HTMLElement`, Node fallback, or test
 * mock DOM element).
 * @param {typeof HTMLElement} [BaseElement]
 */
export function createRocWasmAppElementClass(
  BaseElement = typeof globalThis.HTMLElement === "function"
    ? globalThis.HTMLElement
    : /** @type {any} */ (FallbackHTMLElement),
) {
  return class RocWasmAppElement extends BaseElement {
    static get observedAttributes() {
      return [
        "src",
        "wasm-url",
        "data-wasm",
        "app",
        "data-app",
        "slot",
        "data-slot",
        "mode",
        "data-mode",
        "seed",
        "caps",
        "width",
        "height",
        "session-id",
        "auto-tick",
        "page-id",
      ];
    }

    #shadow = null;
    #stage = null;
    #fallback = null;
    #errorBox = null;
    #pool = defaultSessionPool;
    #sessionId = null;
    #capBridge = null;
    #resizeObserver = null;
    #composing = false;
    #resizeRenderPending = false;
    #resizeRenderTimer = null;
    #tickTimers = [];
    #clockSignature = "";
    #state = "idle";
    #lastCols = null;
    #lastRows = null;
    #connected = false;
    #loadGeneration = 0;
    #boundKeydown = null;

    constructor() {
      super();
      if (this.ownerDocument || globalThis.document) {
        this.#ensureShadow();
      }
    }

    /** App identifier declared via `app="..."` or `data-app="..."`. */
    get appId() {
      const raw = this.getAttribute("app") ?? this.getAttribute("data-app");
      if (raw === null) return "app";
      return sanitizeControlChars(raw, false) || "app";
    }

    /**
     * Slot identifier declared via `slot="..."` or `data-slot="..."`.
     * Deliberately named `slotId` to avoid shadowing `Element.prototype.slot`.
     */
    get slotId() {
      const raw = this.getAttribute("slot") ?? this.getAttribute("data-slot");
      return raw !== null ? sanitizeControlChars(raw, false) : null;
    }

    /** Logical layout page identifier (`page-id="..."`). */
    get pageId() {
      const raw = this.getAttribute("page-id");
      if (raw === null) return "default";
      return sanitizeControlChars(raw, false) || "default";
    }

    /** Composition mode (`mode="..."` or `data-mode="..."`): `"integrate"` only if explicitly set, otherwise `"embed"`. */
    get mode() {
      const raw = this.getAttribute("mode") ?? this.getAttribute("data-mode");
      return raw === "integrate" ? "integrate" : "embed";
    }

    /** Stable session identifier in the attached `WasmSessionPool`. */
    get sessionId() {
      const attr = this.getAttribute("session-id");
      if (attr && attr.trim()) {
        const clean = sanitizeControlChars(attr.trim(), false);
        if (clean) {
          this.#sessionId = clean;
        }
      }
      if (!this.#sessionId) {
        this.#sessionId = `roc-wasm-${this.appId}-${elementSessionCounter++}`;
      }
      return this.#sessionId;
    }

    /** Lifecycle state: `"idle" | "loading" | "ready" | "background" | "error" | "destroyed"`. */
    get sessionState() {
      return this.#state;
    }

    /** Current `CapBridge` governing this element's capabilities. */
    get capBridge() {
      return this.#capBridge;
    }

    /**
     * Opaque handle safe for outer layout apps — never exposes raw WASM
     * memory, exports, or model pointers.
     */
    get opaqueHandle() {
      const sid = this.#sessionId ?? this.sessionId;
      const rect = this.#pool.has(sid)
        ? this.#pool.listSessions().find((s) => s.sessionId === sid)?.rect ?? {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
          }
        : { x: 0, y: 0, width: 0, height: 0 };
      return {
        sessionId: sid,
        appId: this.appId,
        slotId: this.slotId,
        pageId: this.pageId,
        mode: this.mode,
        status: this.#state,
        rect,
        isPure: this.#capBridge ? capBridgeIsPure.call(this.#capBridge) : true,
      };
    }

    /** Attach a specific `WasmSessionPool` instance to this element. */
    setPool(pool) {
      if (!WasmSessionPool.isSessionPool(pool)) {
        throw new TypeError("setPool requires a WasmSessionPool instance");
      }
      if (pool !== this.#pool) {
        this.#clearTickTimers();
        this.#loadGeneration += 1;
        this.#capBridge = null;
        this.#pool = pool;
      }
    }

    #resolveDoc() {
      return this.#shadow?.ownerDocument ?? this.ownerDocument ?? globalThis.document ?? null;
    }

    #ensureShadow() {
      if (this.#stage) return true;
      if (typeof this.attachShadow !== "function") return false;
      const docRef = this.#resolveDoc();
      if (!docRef) return false;

      this.#shadow = this.shadowRoot ?? this.attachShadow({ mode: "open" });
      const styleEl = docRef.createElement("style");
      styleEl.textContent = SHADOW_STYLES;

      const stage = docRef.createElement("div");
      stage.className = "roc-stage";
      stage.setAttribute("tabindex", "0");
      stage.setAttribute("role", "application");
      stage.hidden = true;

      const fallback = docRef.createElement("div");
      fallback.className = "roc-fallback";
      const slotEl = docRef.createElement("slot");
      fallback.append(slotEl);

      const errorBox = docRef.createElement("div");
      errorBox.className = "roc-error";
      errorBox.setAttribute("role", "status");
      errorBox.hidden = true;

      this.#boundKeydown = (event) => this.#onKeydown(event);
      stage.addEventListener("keydown", this.#boundKeydown);
      stage.addEventListener("compositionstart", () => {
        this.#composing = true;
      });
      stage.addEventListener("compositionend", () => {
        this.#composing = false;
        if (!this.#resizeRenderPending || this.#resizeRenderTimer !== null) return;
        // Let the browser commit the composition's final input before a
        // resize render snapshots form values and replaces the fields.
        this.#resizeRenderTimer = globalThis.setTimeout(() => {
          this.#resizeRenderTimer = null;
          if (!this.#resizeRenderPending || this.#composing || this.#state !== "ready") return;
          this.#resizeRenderPending = false;
          this.render({ preserveFormState: true });
        }, 0);
      });

      this.#shadow.replaceChildren(styleEl, stage, fallback, errorBox);
      this.#stage = stage;
      this.#fallback = fallback;
      this.#errorBox = errorBox;
      return true;
    }

    #dispatch(type, detail) {
      const composed = this.mode === "integrate";
      const ev =
        typeof globalThis.CustomEvent === "function"
          ? new globalThis.CustomEvent(type, { detail, bubbles: true, composed })
          : { type, detail, bubbles: true, composed, defaultPrevented: false };
      this.dispatchEvent(ev);
    }

    #parseSeed() {
      const raw = this.getAttribute("seed");
      if (!raw) return 0n;
      try {
        return BigInt(raw.trim());
      } catch {
        return 0n;
      }
    }

    #configuredDims() {
      const rawW = Number.parseInt(this.getAttribute("width") ?? "", 10);
      const rawH = Number.parseInt(this.getAttribute("height") ?? "", 10);
      const width =
        this.#lastCols ?? (Number.isInteger(rawW) && rawW > 0 ? rawW : undefined);
      const height =
        this.#lastRows ?? (Number.isInteger(rawH) && rawH > 0 ? rawH : undefined);
      return { width, height };
    }

    #isAutoTickEnabled() {
      if (!this.hasAttribute("auto-tick")) return false;
      const val = String(this.getAttribute("auto-tick") ?? "").trim().toLowerCase();
      return val !== "false" && val !== "0";
    }

    #clearTickTimers() {
      for (const timerId of this.#tickTimers) {
        clearInterval(timerId);
      }
      this.#tickTimers = [];
      this.#clockSignature = "";
    }

    #syncTickTimers() {
      const sid = this.#sessionId;
      if (this.#state !== "ready" || !this.#isAutoTickEnabled() ||
          !sid || !this.#pool.has(sid) || !this.#capBridge) {
        if (this.#clockSignature) this.#clearTickTimers();
        return;
      }
      const intervals = hostTickIntervals(this.#pool.getWants(sid));
      const signature = intervals.join(",");
      if (signature === this.#clockSignature) return;
      this.#clearTickTimers();
      this.#clockSignature = signature;
      const timers = this.#tickTimers;
      for (const ms of intervals) {
        const gate = capBridgeCanSubscribe.call(this.#capBridge, `time.tick:${ms}`);
        if (!gate.ok) continue;
        const timerId = setInterval(() => {
          if (timers !== this.#tickTimers || this.#sessionId !== sid ||
              !this.#pool.has(sid) || this.#state !== "ready") return;
          this.#pool.sendHostEvent(sid, {
            cap: "time.tick",
            interval: ms,
            now: Date.now(),
          });
          this.render();
        }, Math.max(50, ms));
        this.#tickTimers.push(timerId);
      }
    }

    #ensurePlayerJoined(participant = 1) {
      const sid = this.#sessionId;
      if (!sid || !this.#pool.has(sid)) return;
      this.#pool.ensurePlayerJoined(sid, participant);
    }

    #onKeydown(event) {
      if (this.#state !== "ready" || !this.#sessionId || !this.#pool.has(this.#sessionId)) {
        return;
      }
      const target = /** @type {Element | null | undefined} */ (event?.target);
      if (
        target &&
        typeof target.closest === "function" &&
        target.closest("input, textarea, select, button, [contenteditable='true']")
      ) {
        if (this.mode === "embed") event?.stopPropagation?.();
        return;
      }
      const encoded = encodeKeyEvent(event);
      if (encoded === null) return;
      event?.preventDefault?.();
      if (this.mode === "embed") {
        event?.stopPropagation?.();
      }
      this.sendInput(encoded, 1);
    }

    #showReady() {
      if (this.#stage) this.#stage.hidden = false;
      if (this.#fallback) this.#fallback.hidden = true;
      if (this.#errorBox) {
        this.#errorBox.hidden = true;
        this.#errorBox.textContent = "";
      }
    }

    #showIdle() {
      if (this.#stage) this.#stage.hidden = true;
      if (this.#fallback) this.#fallback.hidden = false;
      if (this.#errorBox) {
        this.#errorBox.hidden = true;
        this.#errorBox.textContent = "";
      }
    }

    #showError(err) {
      const rawMessage =
        err instanceof Error
          ? safeString(err.message, "unknown error")
          : safeString(err, "unknown error");
      const message = sanitizeControlChars(rawMessage, true);
      const cleanAppId = this.appId;
      const cleanSessionId =
        this.#sessionId !== null ? sanitizeControlChars(this.#sessionId, false) : null;
      this.#state = "error";
      this.#clearTickTimers();
      if (this.#sessionId && this.#pool.has(this.#sessionId)) {
        this.#pool.background(this.#sessionId);
      }
      if (this.#stage) this.#stage.hidden = true;
      if (this.#fallback) this.#fallback.hidden = false;
      if (this.#errorBox) {
        this.#errorBox.hidden = false;
        this.#errorBox.textContent = `Unable to load ${cleanAppId}: ${message}`;
      }
      this.#dispatch("roc-wasm-error", {
        sessionId: cleanSessionId,
        appId: cleanAppId,
        error: message,
      });
    }

    #attachResizeObserver() {
      this.#disconnectResizeObserver();
      if (typeof globalThis.ResizeObserver !== "function") return;
      this.#resizeObserver = new globalThis.ResizeObserver((entries) => {
        const entry = entries?.[0];
        const box = entry?.contentRect;
        if (!box) return;
        const cols = Math.max(1, Math.min(120, Math.floor(box.width / 8) || 1));
        const rows = Math.max(1, Math.min(50, Math.floor(box.height / 16) || 1));
        this.#lastCols = cols;
        this.#lastRows = rows;
        const sid = this.#sessionId;
        if (sid && this.#pool.has(sid)) {
          this.#pool.setRect(sid, {
            x: box.x ?? 0,
            y: box.y ?? 0,
            width: box.width ?? 0,
            height: box.height ?? 0,
          });
          if (this.#state === "ready") {
            // Replacing even a matching field destroys its native IME
            // composition range. Keep the mounted field until input commits.
            if (this.#composing || this.#resizeRenderTimer !== null) {
              this.#resizeRenderPending = true;
            } else {
              this.#resizeRenderPending = false;
              this.render({ preserveFormState: true });
            }
          }
        }
      });
      this.#resizeObserver.observe(this);
    }

    #disconnectResizeObserver() {
      this.#composing = false;
      this.#resizeRenderPending = false;
      if (this.#resizeRenderTimer !== null) {
        globalThis.clearTimeout(this.#resizeRenderTimer);
        this.#resizeRenderTimer = null;
      }
      if (this.#resizeObserver) {
        this.#resizeObserver.disconnect();
        this.#resizeObserver = null;
      }
    }

    #buildCapBridge(sid, customBridge = null) {
      if (customBridge !== null && customBridge !== undefined) {
        if (!isGenuineCapBridge(customBridge)) {
          throw new TypeError("capBridge must be a CapBridge instance");
        }
        return customBridge;
      }
      return new CapBridge({
        sessionId: sid,
        appId: this.appId,
        mode: this.mode,
        allowedCaps: CapBridge.parseCapsAttribute(this.getAttribute("caps")),
      });
    }

    #makeShouldCommit(gen, sid) {
      return () => {
        if (
          this.#state === "destroyed" ||
          gen !== this.#loadGeneration ||
          this.#sessionId !== sid
        ) {
          return false;
        }
        if (this.#state === "background") {
          return "background";
        }
        return "foreground";
      };
    }

    #finishMount(gen, sid, mounted) {
      if (!mounted || mounted.aborted) {
        if (gen === this.#loadGeneration && this.#state === "loading") {
          this.#state = "idle";
          this.#showIdle();
        }
        return null;
      }
      if (this.#state === "destroyed") {
        this.#clearTickTimers();
        this.#pool.destroy(sid);
        return null;
      }
      if (gen !== this.#loadGeneration || this.#sessionId !== sid) {
        return null;
      }
      if (this.#state === "background" || mounted.status === "background") {
        this.#clearTickTimers();
        this.#capBridge = mounted.capBridge;
        if (this.#pool.has(sid)) {
          this.#pool.background(sid);
        }
        this.#state = "background";
        return null;
      }
      this.#capBridge = mounted.capBridge;
      this.#state = "ready";
      this.#ensurePlayerJoined(1);
      this.#showReady();
      this.render();
      this.#syncTickTimers();
      this.#dispatch("roc-wasm-ready", {
        sessionId: sanitizeControlChars(sid, false),
        appId: this.appId,
        reused: mounted.reused,
      });
      return this.opaqueHandle;
    }

    /**
     * Load or attach a WASM module from raw bytes.
     * @param {BufferSource} bytes
     * @param {{ seed?: number | bigint, capBridge?: CapBridge | null, replace?: boolean }} [opts]
     */
    async loadBytes(bytes, opts = undefined) {
      this.#ensureShadow();
      const gen = ++this.#loadGeneration;
      this.#clearTickTimers();
      this.#state = "loading";
      const sid = this.sessionId;
      try {
        const safeOpts = opts !== null && typeof opts === "object" ? opts : {};
        const optCapBridge = own(safeOpts, "capBridge");
        const optSeed = own(safeOpts, "seed");
        const optReplace = own(safeOpts, "replace");
        const capBridge = this.#buildCapBridge(sid, optCapBridge ?? null);
        const mounted = await this.#pool.mount({
          sessionId: sid,
          appId: this.appId,
          slotId: this.slotId,
          pageId: this.pageId,
          mode: this.mode,
          container: this.#stage,
          capBridge,
          bytes,
          seed: optSeed ?? this.#parseSeed(),
          replace: optReplace === true,
          shouldCommit: this.#makeShouldCommit(gen, sid),
        });
        return this.#finishMount(gen, sid, mounted);
      } catch (err) {
        if (
          gen !== this.#loadGeneration ||
          this.#state === "destroyed" ||
          this.#state === "background"
        ) {
          return null;
        }
        this.#showError(err);
        return null;
      }
    }

    /**
     * Fetch and mount a WASM module from `url` (or reuse an existing live
     * session matching `session-id`). Validates `url` via `isSafeUrl` before
     * any network fetch or pool mount.
     * @param {string} url
     * @param {{ seed?: number | bigint, capBridge?: CapBridge | null, replace?: boolean }} [opts]
     */
    async loadUrl(url, opts = undefined) {
      this.#ensureShadow();
      const gen = ++this.#loadGeneration;
      this.#clearTickTimers();
      if (!isSafeUrl(url)) {
        const desc =
          sanitizeControlChars(safeString(url, "<invalid>"), false) || "<invalid>";
        this.#showError(new Error(`unsafe WASM module URL rejected: ${desc}`));
        return null;
      }
      const safeUrl = url.trim();
      this.#state = "loading";
      const sid = this.sessionId;
      try {
        const safeOpts = opts !== null && typeof opts === "object" ? opts : {};
        const optCapBridge = own(safeOpts, "capBridge");
        const optSeed = own(safeOpts, "seed");
        const optReplace = own(safeOpts, "replace");
        const capBridge = this.#buildCapBridge(sid, optCapBridge ?? null);
        const mounted = await this.#pool.mount({
          sessionId: sid,
          appId: this.appId,
          slotId: this.slotId,
          pageId: this.pageId,
          mode: this.mode,
          container: this.#stage,
          capBridge,
          src: safeUrl,
          seed: optSeed ?? this.#parseSeed(),
          replace: optReplace === true,
          shouldCommit: this.#makeShouldCommit(gen, sid),
        });
        return this.#finishMount(gen, sid, mounted);
      } catch (err) {
        if (
          gen !== this.#loadGeneration ||
          this.#state === "destroyed" ||
          this.#state === "background"
        ) {
          return null;
        }
        this.#showError(err);
        return null;
      }
    }

    /** Render the current session view into the Shadow DOM stage. */
    render(options = undefined) {
      this.#ensureShadow();
      const sid = this.#sessionId;
      if (!sid || !this.#pool.has(sid) || !this.#stage) return null;
      // An input, tick or restored snapshot can change the guest's clock.
      this.#syncTickTimers();
      const rawView = this.#pool.getView(sid, this.#configuredDims());
      const safeOptions = options !== null && typeof options === "object" ? options : {};
      if (safeOptions.preserveFormState !== true) {
        // A deliberate non-resize render may replace the composing field.
        this.#composing = false;
        this.#resizeRenderPending = false;
      }
      return renderSurface(this.#stage, rawView, {
        preserveFormState: safeOptions.preserveFormState === true,
        onInput: (input) => this.sendInput(input, 1),
        onAction: (action) => this.sendInput(safeString(action, ""), 1),
        onFormSubmit: (payload) => this.sendInput(JSON.stringify(payload), 1),
      });
    }

    /** Deliver input to the active session and re-render. */
    sendInput(text, participant = 1) {
      const sid = this.#sessionId;
      if (!sid || !this.#pool.has(sid)) return;
      this.#ensurePlayerJoined(participant);
      this.#pool.sendInput(sid, participant, safeString(text, ""));
      this.render();
    }

    /**
     * Request cross-boundary IPC through this element's `CapBridge`.
     * Always fails closed with `isolation_boundary_violation` in `"embed"` mode.
     * @param {{ toSessionId?: string, cap?: string, payload?: unknown }} call
     */
    requestCrossBoundary(call = undefined) {
      const safeCall = call !== null && typeof call === "object" ? call : {};
      const rawTo = own(safeCall, "toSessionId");
      const rawCap = own(safeCall, "cap");
      const rawPayload = own(safeCall, "payload");
      const bridge = this.#capBridge ?? this.#buildCapBridge(this.sessionId);
      this.#capBridge = bridge;
      return capBridgeInvokeCrossBoundary.call(bridge, {
        fromSessionId: this.sessionId,
        toSessionId: rawTo !== undefined ? rawTo : "*",
        cap: rawCap !== undefined ? rawCap : "ipc.call",
        payload: rawPayload !== undefined ? rawPayload : null,
      });
    }

    /** Explicitly move this session to background without destroying WASM state. */
    background() {
      this.#clearTickTimers();
      const sid = this.#sessionId;
      if (sid && this.#pool.has(sid)) {
        this.#pool.background(sid);
      }
      if (this.#state !== "destroyed") {
        this.#state = "background";
      }
    }

    /** Explicitly restore this session to foreground and re-render. */
    foreground() {
      this.#ensureShadow();
      const sid = this.sessionId;
      if (!this.#pool.has(sid)) return false;
      this.#loadGeneration += 1;
      this.#pool.foreground(sid, {
        container: this.#stage,
        slotId: this.slotId,
        pageId: this.pageId,
        focused: true,
      });
      this.#capBridge = this.#pool.getCapBridge(sid);
      this.#state = "ready";
      this.#showReady();
      this.render();
      this.#syncTickTimers();
      return true;
    }

    /** Tear down timers, ResizeObserver, and destroy the underlying WASM session. */
    destroy() {
      this.#connected = false;
      this.#loadGeneration += 1;
      this.#disconnectResizeObserver();
      this.#clearTickTimers();
      const sid = this.#sessionId;
      if (sid) {
        this.#pool.destroy(sid);
      }
      this.#state = "destroyed";
    }

    #resolveSrc() {
      return (
        this.getAttribute("src") ??
        this.getAttribute("wasm-url") ??
        this.getAttribute("data-wasm")
      );
    }

    connectedCallback() {
      this.#connected = true;
      this.#ensureShadow();
      this.#attachResizeObserver();
      const sid = this.sessionId;
      const src = this.#resolveSrc();
      const hasSrc = typeof src === "string" && src.trim().length > 0;
      if (this.#pool.has(sid)) {
        const existingSrc = this.#pool.getSessionSrc(sid);
        if (
          hasSrc &&
          (!isSafeUrl(src) || (existingSrc !== null && src.trim() !== existingSrc))
        ) {
          void this.loadUrl(src, { replace: true });
          return;
        }
        this.foreground();
        return;
      }
      if (hasSrc) {
        void this.loadUrl(src);
      }
    }

    disconnectedCallback() {
      this.#connected = false;
      this.#disconnectResizeObserver();
      this.#clearTickTimers();
      const sid = this.#sessionId;
      if (this.#state !== "destroyed") {
        if (sid && this.#pool.has(sid)) {
          this.#pool.background(sid);
        }
        if (this.#state === "ready" || this.#state === "loading") {
          this.#state = "background";
        }
      }
    }

    attributeChangedCallback(name, oldVal, newVal) {
      if (oldVal === newVal) return;
      if (name === "src" || name === "wasm-url" || name === "data-wasm") {
        const effectiveSrc = this.#resolveSrc();
        if (this.#connected && typeof effectiveSrc === "string" && effectiveSrc.trim()) {
          const sid = this.sessionId;
          const existingSrc = this.#pool.getSessionSrc(sid);
          const replace = this.#pool.has(sid) && existingSrc !== effectiveSrc.trim();
          // Pass raw `effectiveSrc` (untrimmed) so `isSafeUrl` catches control chars at ends.
          void this.loadUrl(effectiveSrc, { replace });
        }
      } else if (name === "session-id" && typeof newVal === "string" && newVal.trim()) {
        const nextSid = sanitizeControlChars(newVal.trim(), false);
        if (!nextSid) return;
        const prevSid =
          this.#sessionId ??
          (typeof oldVal === "string" && oldVal.trim()
            ? sanitizeControlChars(oldVal.trim(), false)
            : null);
        if (nextSid === prevSid) return;

        this.#clearTickTimers();
        this.#loadGeneration += 1;
        if (prevSid && this.#pool.has(prevSid)) {
          this.#pool.background(prevSid);
        }
        this.#sessionId = nextSid;
        this.#capBridge = null;

        if (this.#state === "destroyed") return;

        if (this.#connected) {
          if (this.#pool.has(nextSid)) {
            const src = this.#resolveSrc();
            const hasSrc = typeof src === "string" && src.trim().length > 0;
            const existingSrc = this.#pool.getSessionSrc(nextSid);
            if (
              hasSrc &&
              (!isSafeUrl(src) || (existingSrc !== null && src.trim() !== existingSrc))
            ) {
              void this.loadUrl(src, { replace: true });
            } else {
              this.foreground();
            }
          } else {
            const src = this.#resolveSrc();
            if (typeof src === "string" && src.trim()) {
              void this.loadUrl(src);
            } else {
              this.#state = "idle";
              this.#showIdle();
            }
          }
        } else {
          this.#state = this.#pool.has(nextSid) ? "background" : "idle";
        }
      } else if (name === "auto-tick") {
        this.#syncTickTimers();
      } else if ((name === "width" || name === "height") && this.#state === "ready") {
        this.render();
      }
    }
  };
}

/** Default `<roc-wasm-app>` Custom Element class (browser or Node-safe fallback). */
export const RocWasmAppElement = createRocWasmAppElementClass();

/**
 * Safely register `<roc-wasm-app>` into a CustomElementRegistry (idempotent).
 * @param {CustomElementRegistry | undefined} [registry]
 * @param {string} [tagName="roc-wasm-app"]
 * @param {CustomElementConstructor} [ElementClass=RocWasmAppElement]
 * @returns {boolean}
 */
export function registerRocWasmApp(
  registry = globalThis.customElements,
  tagName = "roc-wasm-app",
  ElementClass = RocWasmAppElement,
) {
  if (!registry || typeof registry.define !== "function") return false;
  if (typeof registry.get === "function" && registry.get(tagName)) return false;
  registry.define(tagName, ElementClass);
  return true;
}

if (
  typeof globalThis.customElements !== "undefined" &&
  typeof globalThis.HTMLElement !== "undefined"
) {
  registerRocWasmApp();
}
