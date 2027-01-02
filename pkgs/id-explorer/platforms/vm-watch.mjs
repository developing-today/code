/**
 * Option 1: Zero-ROM-Edit RAM/State Watch Engine (`id.vm-watch/v1`, Contract #1).
 *
 * Portable pure ESM (Node 22, Browser, Cloudflare Workers `workerd` — ZERO
 * `node:*` imports, ZERO `eval`/`new Function`, ZERO ambient clocks/randomness).
 *
 * Supports:
 *   - 5 read-only VM domains: `ram`, `storage`, `register`, `variable`, `text`
 *   - 14 binary scalar types + 4 strict fail-closed BCD decoders
 *   - Bounded pointer chains (max depth 4) with bus masking
 *   - Pure total expression AST (max 64 nodes, max depth 12, zero `eval`)
 *   - Bounded non-backtracking regex validator (zero ReDoS)
 *   - Lifecycle triggers (`startWhen`, `levelKey`, `lapKey`, `terminalWhen`, `resetWhen`)
 *   - Fail-closed invariants (`monotonic`, `deltaMax`, `range`)
 *   - Multi-board / multi-level / racing splits / platformer / combat KDA outputs
 *   - 9 reusable pattern families + verified descriptors for all 25 VMs & vendored carts
 */

import { sha256Hex } from "./sha256.mjs";
import {
  BUILTIN_WATCH_PATTERNS,
  BUILTIN_WATCH_DESCRIPTORS,
} from "./ram-watch/index.mjs";

export const VM_WATCH_SCHEMA = "id.vm-watch/v1";
export const MAX_PTR_CHAIN_DEPTH = 4;
export const MAX_EXPR_NODES = 64;
export const MAX_EXPR_DEPTH = 12;
export const MAX_REGEX_LENGTH = 128;
export const MAX_TEXT_TAIL_CHARS = 2048;
export const MAX_INHERITANCE_DEPTH = 4;
export const MAX_LEVEL_RECORDS = 256;
export const MAX_LAP_SPLITS = 128;
export const MAX_VIOLATIONS = 64;
export const MAX_REGEX_MATCHES = 64;
export const MAX_CLONE_NODES = 16384;

const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const ALLOWED_COMBAT_KEYS = new Set(["wins", "losses", "draws", "kills", "deaths", "assists", "kda"]);
const SHA256_RE = /^[0-9a-f]{64}$/;
const DESCRIPTOR_ID_RE = /^[a-z0-9][a-z0-9:._/-]{0,127}$/i;
const BOARD_ID_RE = /^[a-z0-9][a-z0-9:._-]{0,127}$/i;
const CANONICAL_BOARD_ID_RE = /^system:[a-z0-9-]+:cart:[a-z0-9-]+$/;
const SYSTEM_ID_RE = /^(\*|[a-z0-9]+(?:-[a-z0-9]+)*)$/;

const VALID_DOMAINS = new Set(["ram", "storage", "register", "variable", "text"]);
export const WATCH_MATCH_TIERS = Object.freeze([
  "exact-sha",
  "cartridge-id",
  "system-convention",
  "session-only",
]);
const VALID_MATCH_TIERS = new Set(WATCH_MATCH_TIERS);
const VALID_SCALAR_TYPES = new Set([
  "u8",
  "i8",
  "u16le",
  "u16be",
  "i16le",
  "i16be",
  "u32le",
  "u32be",
  "i32le",
  "i32be",
  "f32le",
  "f64le",
  "bit",
  "bitmask",
  "bcd_packed_be",
  "bcd_packed_le",
  "bcd_unpacked_be",
  "bcd_unpacked_le",
]);
const VALID_PTR_TYPES = new Set(["u16le", "u16be", "u32le", "u32be"]);
const VALID_AST_OPS = new Set([
  "add",
  "sub",
  "mul",
  "div",
  "mod",
  "min",
  "max",
  "clamp",
  "abs",
  "floor",
  "ceil",
  "round",
  "neg",
  "bitand",
  "bitor",
  "shr",
  "shl",
  "kda",
  "frameTimeMs",
  "eq",
  "ne",
  "gt",
  "gte",
  "lt",
  "lte",
  "and",
  "or",
  "not",
  "if",
  "exists",
  "flag",
]);
const VALID_INVARIANT_KINDS = new Set(["monotonic", "deltaMax", "range"]);
const VALID_MONOTONIC_DIRS = new Set([
  "non_decreasing",
  "non_increasing",
  "strictly_increasing",
]);

function isPlainObject(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v) || ArrayBuffer.isView(v)) {
    return false;
  }
  const proto = Object.getPrototypeOf(v);
  return proto === Object.prototype || proto === null;
}

function deepFreezeValue(root) {
  if (root === null || typeof root !== "object") return root;
  const stack = [root];
  const seen = new Set();
  while (stack.length > 0) {
    const cur = stack.pop();
    if (!cur || typeof cur !== "object" || seen.has(cur)) continue;
    seen.add(cur);
    if (!ArrayBuffer.isView(cur)) {
      Object.freeze(cur);
      if (Array.isArray(cur)) {
        for (let i = 0; i < cur.length; i++) stack.push(cur[i]);
      } else {
        for (const k of Object.keys(cur)) stack.push(cur[k]);
      }
    }
  }
  return root;
}

function isJsonScalar(v) {
  return (
    v === null ||
    typeof v === "boolean" ||
    typeof v === "string" ||
    (typeof v === "number" && Number.isFinite(v))
  );
}

function assertNoForbiddenOrSymbolKeys(obj, label) {
  const rawOwnKeys = Reflect.ownKeys(obj);
  for (let i = 0; i < rawOwnKeys.length; i++) {
    const key = rawOwnKeys[i];
    if (typeof key === "symbol") {
      throw new Error(`forbidden symbol key in ${label}`);
    }
    if (FORBIDDEN_KEYS.has(key)) {
      throw new Error(`forbidden key '${key}' in ${label}`);
    }
  }
  return rawOwnKeys;
}

function clonePlain(value, depth = 0, budget = { nodes: 0 }) {
  budget.nodes += 1;
  if (budget.nodes > MAX_CLONE_NODES) {
    throw new RangeError("watch clone exceeds maximum node budget");
  }
  if (depth > 24) throw new RangeError("watch descriptor nesting exceeds limit");
  if (value === null || value === undefined) {
    return value;
  }
  const t = typeof value;
  if (t === "boolean" || t === "string") return value;
  if (t === "number") {
    if (!Number.isFinite(value)) {
      throw new Error("watch descriptor contains non-finite number");
    }
    return value;
  }
  if (t !== "object") {
    throw new Error(`watch descriptor contains unsupported value type '${t}'`);
  }
  if (Array.isArray(value)) {
    const len = value.length;
    if (typeof len !== "number" || !Number.isSafeInteger(len) || len < 0 || len > 10000) {
      throw new Error("watch descriptor contains array with invalid length");
    }
    if (budget.nodes + len > MAX_CLONE_NODES) {
      throw new RangeError("watch clone exceeds maximum node budget");
    }
    assertNoForbiddenOrSymbolKeys(value, "watch descriptor");
    const out = new Array(len);
    for (let i = 0; i < len; i++) {
      out[i] = clonePlain(value[i], depth + 1, budget);
    }
    return out;
  }
  if (!isPlainObject(value)) {
    throw new Error("watch descriptor contains non-plain object");
  }
  const rawOwnKeys = assertNoForbiddenOrSymbolKeys(value, "watch descriptor");
  const out = {};
  for (let i = 0; i < rawOwnKeys.length; i++) {
    const key = rawOwnKeys[i];
    if (!Object.prototype.propertyIsEnumerable.call(value, key)) {
      budget.nodes += 1;
      if (budget.nodes > MAX_CLONE_NODES) {
        throw new RangeError("watch clone exceeds maximum node budget");
      }
      continue;
    }
    const v = value[key];
    if (v !== undefined) {
      Object.defineProperty(out, key, {
        value: clonePlain(v, depth + 1, budget),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    } else {
      budget.nodes += 1;
      if (budget.nodes > MAX_CLONE_NODES) {
        throw new RangeError("watch clone exceeds maximum node budget");
      }
    }
  }
  return out;
}

function clonePlainStrict(value, depth = 0, budget = { nodes: 0 }) {
  budget.nodes += 1;
  if (budget.nodes > MAX_CLONE_NODES) {
    throw new RangeError("watch clone exceeds maximum node budget");
  }
  if (depth > 24) throw new RangeError("watch evaluator snapshot nesting exceeds limit");
  if (value === null) return null;
  const t = typeof value;
  if (t === "boolean" || t === "string") return value;
  if (t === "number") {
    if (!Number.isFinite(value)) {
      throw new Error("watch evaluator snapshot contains non-finite number");
    }
    return value;
  }
  if (t !== "object") {
    throw new Error(`watch evaluator snapshot contains unsupported value type '${t}'`);
  }
  if (Array.isArray(value)) {
    const len = value.length;
    if (typeof len !== "number" || !Number.isSafeInteger(len) || len < 0 || len > 10000) {
      throw new Error("watch evaluator snapshot contains array with invalid length");
    }
    if (budget.nodes + len > MAX_CLONE_NODES) {
      throw new RangeError("watch clone exceeds maximum node budget");
    }
    assertNoForbiddenOrSymbolKeys(value, "watch evaluator snapshot");
    const out = new Array(len);
    for (let i = 0; i < len; i++) {
      if (!Object.hasOwn(value, i)) {
        throw new Error("watch evaluator snapshot contains sparse array");
      }
      out[i] = clonePlainStrict(value[i], depth + 1, budget);
    }
    return out;
  }
  if (!isPlainObject(value)) {
    throw new Error("watch evaluator snapshot contains non-plain object");
  }
  const rawOwnKeys = assertNoForbiddenOrSymbolKeys(value, "watch evaluator snapshot");
  const out = {};
  for (let i = 0; i < rawOwnKeys.length; i++) {
    const key = rawOwnKeys[i];
    if (!Object.prototype.propertyIsEnumerable.call(value, key)) {
      budget.nodes += 1;
      if (budget.nodes > MAX_CLONE_NODES) {
        throw new RangeError("watch clone exceeds maximum node budget");
      }
      continue;
    }
    const v = value[key];
    if (v === undefined) {
      throw new Error(`watch evaluator snapshot key '${key}' cannot be undefined`);
    }
    Object.defineProperty(out, key, {
      value: clonePlainStrict(v, depth + 1, budget),
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  return out;
}

function cloneScalarRecord(obj, fieldName, budget = { nodes: 0 }) {
  budget.nodes += 1;
  if (budget.nodes > MAX_CLONE_NODES) {
    throw new RangeError("watch clone exceeds maximum node budget");
  }
  if (!isPlainObject(obj)) {
    throw new Error(`watch evaluator snapshot field '${fieldName}' must be a plain object`);
  }
  const rawOwnKeys = assertNoForbiddenOrSymbolKeys(obj, `watch evaluator snapshot '${fieldName}'`);
  const out = {};
  for (let i = 0; i < rawOwnKeys.length; i++) {
    budget.nodes += 1;
    if (budget.nodes > MAX_CLONE_NODES) {
      throw new RangeError("watch clone exceeds maximum node budget");
    }
    const k = rawOwnKeys[i];
    if (!Object.prototype.propertyIsEnumerable.call(obj, k)) continue;
    const v = obj[k];
    if (!isJsonScalar(v)) {
      throw new Error(
        `watch evaluator snapshot '${fieldName}.${k}' must be null, boolean, string, or finite number`,
      );
    }
    Object.defineProperty(out, k, {
      value: v,
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  return out;
}

/**
 * Canonical deterministic JSON serialization (sorted keys, no `undefined`, finite numbers only).
 */
export function canonicalWatchJson(value) {
  if (value === null) return "null";
  const t = typeof value;
  if (t === "boolean") return value ? "true" : "false";
  if (t === "number") {
    if (!Number.isFinite(value)) return "null";
    return JSON.stringify(Object.is(value, -0) ? 0 : value);
  }
  if (t === "string") return JSON.stringify(value);
  if (Array.isArray(value)) {
    return `[${value.map((el) => canonicalWatchJson(el === undefined ? null : el)).join(",")}]`;
  }
  if (t === "object") {
    const keys = Object.keys(value)
      .filter((k) => !FORBIDDEN_KEYS.has(k) && value[k] !== undefined)
      .sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalWatchJson(value[k])}`).join(",")}}`;
  }
  return "null";
}

/**
 * Compute canonical 64-hex lowercase SHA-256 of a watch descriptor.
 */
export function computeDescriptorSha256(descriptor) {
  return sha256Hex(canonicalWatchJson(descriptor));
}

const REGEX_MAX_UNBOUNDED_QUANTS = 2;
const REGEX_MAX_VAR_QUANTS = 12;
const REGEX_MAX_ALTERNATIONS = 6;
const REGEX_MAX_ALT_BRANCH_PRODUCT = 64;
const REGEX_GROUP_NAME_RE = /^[A-Za-z_$][A-Za-z0-9_$]*$/;
const NON_ASCII_SPACE_RE = /^\s$/;

function rxEmptySet() {
  return { w0: 0, w1: 0, w2: 0, w3: 0, nonAsciiSpace: false, nonAsciiOther: false };
}

function rxFullSet() {
  return { w0: ~0, w1: ~0, w2: ~0, w3: ~0, nonAsciiSpace: true, nonAsciiOther: true };
}

function rxAddCode(set, code, ignoreCase, unicode = false) {
  if (code < 0 || code > 0x10ffff) return;
  if (code >= 128) {
    const ch = String.fromCodePoint(code);
    if (NON_ASCII_SPACE_RE.test(ch)) {
      set.nonAsciiSpace = true;
    } else {
      set.nonAsciiOther = true;
    }
    if (ignoreCase && unicode) {
      if (code === 0x212a) rxAddCode(set, 0x6b, true, false); // Kelvin sign <-> k/K
      else if (code === 0x017f) rxAddCode(set, 0x73, true, false); // Long s <-> s/S
    }
    return;
  }
  const addBit = (c) => {
    if (c < 32) set.w0 |= 1 << c;
    else if (c < 64) set.w1 |= 1 << (c - 32);
    else if (c < 96) set.w2 |= 1 << (c - 64);
    else set.w3 |= 1 << (c - 96);
  };
  addBit(code);
  if (ignoreCase) {
    if (code >= 65 && code <= 90) addBit(code + 32);
    else if (code >= 97 && code <= 122) addBit(code - 32);
    if (unicode && (code === 0x4b || code === 0x6b || code === 0x53 || code === 0x73)) {
      set.nonAsciiOther = true;
    }
  }
}

function rxAddRange(set, lo, hi, ignoreCase, unicode = false) {
  const start = Math.max(0, lo);
  const end = Math.min(127, hi);
  for (let c = start; c <= end; c++) {
    rxAddCode(set, c, ignoreCase, unicode);
  }
  if (hi >= 128) {
    set.nonAsciiSpace = true;
    set.nonAsciiOther = true;
    if (ignoreCase && unicode) {
      if (lo <= 0x017f && hi >= 0x017f) rxAddCode(set, 0x73, true, false); // Long s <-> s/S
      if (lo <= 0x212a && hi >= 0x212a) rxAddCode(set, 0x6b, true, false); // Kelvin sign <-> k/K
    }
  }
}

function rxInvertSet(set, exactNonAscii = false) {
  return {
    w0: ~set.w0,
    w1: ~set.w1,
    w2: ~set.w2,
    w3: ~set.w3,
    // A negated user class `[^...]` excluding individual non-ASCII chars still
    // matches other non-ASCII chars; only exact complements (\D/\W/\S) invert bits.
    nonAsciiSpace: exactNonAscii ? !set.nonAsciiSpace : true,
    nonAsciiOther: exactNonAscii ? !set.nonAsciiOther : true,
  };
}

function rxUnionInto(dst, src) {
  dst.w0 |= src.w0;
  dst.w1 |= src.w1;
  dst.w2 |= src.w2;
  dst.w3 |= src.w3;
  if (src.nonAsciiSpace) dst.nonAsciiSpace = true;
  if (src.nonAsciiOther) dst.nonAsciiOther = true;
}

function rxSetsOverlap(a, b) {
  return (
    (a.nonAsciiSpace && b.nonAsciiSpace) ||
    (a.nonAsciiOther && b.nonAsciiOther) ||
    (a.w0 & b.w0) !== 0 ||
    (a.w1 & b.w1) !== 0 ||
    (a.w2 & b.w2) !== 0 ||
    (a.w3 & b.w3) !== 0
  );
}

function rxIsEmptySet(s) {
  return (
    !s.nonAsciiSpace &&
    !s.nonAsciiOther &&
    s.w0 === 0 &&
    s.w1 === 0 &&
    s.w2 === 0 &&
    s.w3 === 0
  );
}

function rxDotSet() {
  const s = rxFullSet();
  s.w0 &= ~(1 << 10); // \n
  s.w0 &= ~(1 << 13); // \r
  return s;
}

function rxDigitSet() {
  const s = rxEmptySet();
  rxAddRange(s, 48, 57, false);
  return s;
}

function rxWordSet(ignoreCase = false, unicode = false) {
  const s = rxEmptySet();
  rxAddRange(s, 48, 57, false);
  rxAddRange(s, 65, 90, false);
  rxAddRange(s, 97, 122, false);
  rxAddCode(s, 95, false);
  if (ignoreCase && unicode) {
    // Under /iu, \w also matches U+017F (Long s <-> s/S) and U+212A (Kelvin sign <-> k/K).
    s.nonAsciiOther = true;
  }
  return s;
}

function rxSpaceSet() {
  const s = rxEmptySet();
  rxAddCode(s, 9, false);
  rxAddCode(s, 10, false);
  rxAddCode(s, 11, false);
  rxAddCode(s, 12, false);
  rxAddCode(s, 13, false);
  rxAddCode(s, 32, false);
  s.nonAsciiSpace = true;
  return s;
}

/**
 * Parse an escape starting at `pattern[idx] === '\\'`.
 * Strictly aligned with ECMAScript RegExp grammar (fails closed on any
 * malformed `\u`, `\p`/`\P`, `\x`, `\c`, legacy octal, or backreference escape).
 * Returns `{ ok, nextIdx, charset, isAnchor, singleCode }` or `{ ok: false, reason }`.
 */
function rxParseEscape(pattern, idx, inClass, ignoreCase, unicode) {
  if (idx + 1 >= pattern.length) {
    return { ok: false, reason: "trailing backslash in regex" };
  }
  const next = pattern[idx + 1];
  if (next >= "1" && next <= "9") {
    return {
      ok: false,
      reason: inClass
        ? `legacy numeric escape '\\${next}' in character class is forbidden`
        : `backreference '\\${next}' is forbidden`,
    };
  }
  if (!inClass) {
    if (next === "k") {
      return { ok: false, reason: "named backreference '\\k' is forbidden" };
    }
    if (next === "b" || next === "B") {
      return { ok: true, nextIdx: idx + 1, charset: null, isAnchor: true, singleCode: null };
    }
  }
  if (next === "0") {
    if (idx + 2 < pattern.length && pattern[idx + 2] >= "0" && pattern[idx + 2] <= "9") {
      return { ok: false, reason: "legacy octal escape in regex is forbidden" };
    }
    const s = rxEmptySet();
    rxAddCode(s, 0, false);
    return { ok: true, nextIdx: idx + 1, charset: s, isAnchor: false, singleCode: 0 };
  }
  if (next === "d") return { ok: true, nextIdx: idx + 1, charset: rxDigitSet(), isAnchor: false, singleCode: null };
  if (next === "D") return { ok: true, nextIdx: idx + 1, charset: rxInvertSet(rxDigitSet(), true), isAnchor: false, singleCode: null };
  if (next === "w") return { ok: true, nextIdx: idx + 1, charset: rxWordSet(ignoreCase, unicode), isAnchor: false, singleCode: null };
  if (next === "W") return { ok: true, nextIdx: idx + 1, charset: rxInvertSet(rxWordSet(false, false), true), isAnchor: false, singleCode: null };
  if (next === "s") return { ok: true, nextIdx: idx + 1, charset: rxSpaceSet(), isAnchor: false, singleCode: null };
  if (next === "S") return { ok: true, nextIdx: idx + 1, charset: rxInvertSet(rxSpaceSet(), true), isAnchor: false, singleCode: null };

  const simpleControl = { t: 9, n: 10, v: 11, f: 12, r: 13, b: 8 };
  if (Object.hasOwn(simpleControl, next)) {
    const code = simpleControl[next];
    const s = rxEmptySet();
    rxAddCode(s, code, false);
    return { ok: true, nextIdx: idx + 1, charset: s, isAnchor: false, singleCode: code };
  }
  if (next === "x") {
    if (idx + 3 >= pattern.length) {
      return { ok: false, reason: "invalid hex escape '\\x' in regex" };
    }
    const hex = pattern.slice(idx + 2, idx + 4);
    if (!/^[0-9a-fA-F]{2}$/.test(hex)) {
      return { ok: false, reason: "invalid hex escape '\\x' in regex" };
    }
    const code = parseInt(hex, 16);
    const s = rxEmptySet();
    rxAddCode(s, code, ignoreCase, unicode);
    return { ok: true, nextIdx: idx + 3, charset: s, isAnchor: false, singleCode: code };
  }
  if (next === "u") {
    if (pattern[idx + 2] === "{") {
      if (!unicode) {
        return { ok: false, reason: "invalid unicode escape in regex" };
      }
      const close = pattern.indexOf("}", idx + 3);
      if (close <= idx + 3) {
        return { ok: false, reason: "invalid unicode escape in regex" };
      }
      const body = pattern.slice(idx + 3, close);
      if (!/^[0-9a-fA-F]{1,6}$/.test(body)) {
        return { ok: false, reason: "invalid unicode escape in regex" };
      }
      const code = parseInt(body, 16);
      if (code > 0x10ffff) {
        return { ok: false, reason: "invalid unicode escape in regex" };
      }
      const s = rxEmptySet();
      rxAddCode(s, code, ignoreCase, unicode);
      return { ok: true, nextIdx: close, charset: s, isAnchor: false, singleCode: code };
    }
    if (idx + 5 >= pattern.length) {
      return { ok: false, reason: "invalid unicode escape in regex" };
    }
    const hex4 = pattern.slice(idx + 2, idx + 6);
    if (!/^[0-9a-fA-F]{4}$/.test(hex4)) {
      return { ok: false, reason: "invalid unicode escape in regex" };
    }
    const code = parseInt(hex4, 16);
    if (
      unicode &&
      code >= 0xd800 &&
      code <= 0xdbff &&
      idx + 11 < pattern.length &&
      pattern.slice(idx + 6, idx + 8) === "\\u"
    ) {
      const lowHex = pattern.slice(idx + 8, idx + 12);
      if (/^[0-9a-fA-F]{4}$/.test(lowHex)) {
        const low = parseInt(lowHex, 16);
        if (low >= 0xdc00 && low <= 0xdfff) {
          const cp = ((code - 0xd800) << 10) + (low - 0xdc00) + 0x10000;
          const s = rxEmptySet();
          rxAddCode(s, cp, ignoreCase, unicode);
          return { ok: true, nextIdx: idx + 11, charset: s, isAnchor: false, singleCode: cp };
        }
      }
    }
    const s = rxEmptySet();
    rxAddCode(s, code, ignoreCase, unicode);
    return { ok: true, nextIdx: idx + 5, charset: s, isAnchor: false, singleCode: code };
  }
  if (next === "p" || next === "P") {
    if (!unicode || pattern[idx + 2] !== "{") {
      return { ok: false, reason: "invalid unicode property escape in regex" };
    }
    const close = pattern.indexOf("}", idx + 3);
    if (close <= idx + 3) {
      return { ok: false, reason: "invalid unicode property escape in regex" };
    }
    const body = pattern.slice(idx + 3, close);
    if (!/^[A-Za-z0-9_=]{1,64}$/.test(body)) {
      return { ok: false, reason: "invalid unicode property escape in regex" };
    }
    return { ok: true, nextIdx: close, charset: rxFullSet(), isAnchor: false, singleCode: null, isApprox: true };
  }
  if (next === "c") {
    if (idx + 2 >= pattern.length || !/^[A-Za-z]$/.test(pattern[idx + 2])) {
      return { ok: false, reason: "invalid control escape '\\c' in regex" };
    }
    const ctrlCode = pattern.charCodeAt(idx + 2) % 32;
    const s = rxEmptySet();
    rxAddCode(s, ctrlCode, false);
    return { ok: true, nextIdx: idx + 2, charset: s, isAnchor: false, singleCode: ctrlCode };
  }

  const code = next.charCodeAt(0);
  const s = rxEmptySet();
  rxAddCode(s, code, ignoreCase, unicode);
  return { ok: true, nextIdx: idx + 1, charset: s, isAnchor: false, singleCode: code };
}

/**
 * Bounded non-backtracking regex validator (prevents exponential & polynomial ReDoS in Node/Workers).
 */
export function validateSafeRegex(pattern, flags = "") {
  if (typeof pattern !== "string" || pattern.length === 0) {
    return { ok: false, reason: "regex pattern must be a non-empty string" };
  }
  if (pattern.length > MAX_REGEX_LENGTH) {
    return {
      ok: false,
      reason: `regex pattern length ${pattern.length} exceeds limit ${MAX_REGEX_LENGTH}`,
    };
  }
  if (typeof flags !== "string") {
    return { ok: false, reason: "regex flags must be a string" };
  }
  const seenFlags = new Set();
  for (let i = 0; i < flags.length; i++) {
    const ch = flags[i];
    if (ch !== "i" && ch !== "m" && ch !== "u" && ch !== "g") {
      return { ok: false, reason: `unsupported regex flag '${ch}'` };
    }
    if (seenFlags.has(ch)) {
      return { ok: false, reason: `duplicate regex flag '${ch}'` };
    }
    seenFlags.add(ch);
  }
  const ignoreCase = seenFlags.has("i");
  const unicode = seenFlags.has("u");

  const readQuantifierAt = (idx) => {
    const c = pattern[idx];
    let baseLen = 0;
    let min = 0;
    let max = 0;
    if (c === "*") {
      baseLen = 1;
      min = 0;
      max = Infinity;
    } else if (c === "+") {
      baseLen = 1;
      min = 1;
      max = Infinity;
    } else if (c === "?") {
      baseLen = 1;
      min = 0;
      max = 1;
    } else if (c === "{") {
      let j = idx + 1;
      let mStr = "";
      while (j < pattern.length && pattern[j] >= "0" && pattern[j] <= "9") {
        mStr += pattern[j++];
      }
      if (mStr.length === 0) return null;
      let nStr = null;
      if (pattern[j] === ",") {
        j++;
        nStr = "";
        while (j < pattern.length && pattern[j] >= "0" && pattern[j] <= "9") {
          nStr += pattern[j++];
        }
      }
      if (pattern[j] !== "}") return null;
      min = Number(mStr);
      max = nStr === null ? min : nStr === "" ? Infinity : Number(nStr);
      if (max === 0) {
        return {
          ok: false,
          reason: "zero-max quantifier is forbidden",
        };
      }
      if (min > 64 || (Number.isFinite(max) && max > 64) || max < min) {
        return {
          ok: false,
          reason: `regex repetition {${mStr}${nStr !== null ? `,${nStr}` : ""}} exceeds safe bound 64`,
        };
      }
      baseLen = j - idx + 1;
    } else {
      return null;
    }

    let len = baseLen;
    if (idx + baseLen < pattern.length && pattern[idx + baseLen] === "?") {
      len += 1;
    }
    const isUnbounded = !Number.isFinite(max);
    const span = isUnbounded ? Infinity : max - min + 1;
    return { ok: true, len, min, max, isUnbounded, span };
  };

  const groupStack = [];
  let totalUnbounded = 0;
  let totalVarQuants = 0;
  let totalAltCount = 0;
  let totalAltProduct = 1;
  let topLevelBranches = 1;
  let activeVarQuants = [];
  let prevWasQuantifier = false;

  const sealActive = (charset) => {
    if (activeVarQuants.length === 0) return;
    activeVarQuants = activeVarQuants.filter((entry) => rxSetsOverlap(entry.charset, charset));
  };

  const recordAtomCharset = (charset) => {
    if (groupStack.length > 0) {
      rxUnionInto(groupStack[groupStack.length - 1].groupCharset, charset);
    }
  };

  const applyQuantifier = (atomCharset, q) => {
    if (q.isUnbounded || q.max > q.min) {
      totalVarQuants += 1;
      if (totalVarQuants > REGEX_MAX_VAR_QUANTS) {
        return {
          ok: false,
          reason: `too many variable quantifiers in regex (max ${REGEX_MAX_VAR_QUANTS})`,
        };
      }
      if (q.isUnbounded) {
        totalUnbounded += 1;
        if (totalUnbounded > REGEX_MAX_UNBOUNDED_QUANTS) {
          return {
            ok: false,
            reason: `too many unbounded quantifiers in regex (max ${REGEX_MAX_UNBOUNDED_QUANTS})`,
          };
        }
      }
      for (const e of activeVarQuants) {
        if (rxSetsOverlap(e.charset, atomCharset)) {
          return {
            ok: false,
            reason: "overlapping variable quantifiers are forbidden",
          };
        }
      }
      if (q.min >= 1) sealActive(atomCharset);
      activeVarQuants.push({ charset: atomCharset, isUnbounded: q.isUnbounded, span: q.span });
      return { ok: true };
    }
    if (q.min >= 1) {
      sealActive(atomCharset);
    }
    return { ok: true };
  };

  const mergeActiveLists = (lists) => {
    const mergedByKey = new Map();
    for (const list of lists) {
      const branchCounts = new Map();
      for (const e of list) {
        const key = `${e.isUnbounded ? 1 : 0}:${e.span}:${e.charset.w0}:${e.charset.w1}:${e.charset.w2}:${e.charset.w3}:${e.charset.nonAsciiSpace ? 1 : 0}:${e.charset.nonAsciiOther ? 1 : 0}`;
        const prev = branchCounts.get(key);
        if (prev) {
          prev.count += 1;
        } else {
          branchCounts.set(key, { entry: e, count: 1 });
        }
      }
      for (const [key, { entry, count }] of branchCounts) {
        const existing = mergedByKey.get(key);
        if (!existing || count > existing.count) {
          mergedByKey.set(key, { entry, count });
        }
      }
    }
    const out = [];
    for (const { entry, count } of mergedByKey.values()) {
      for (let c = 0; c < count; c++) {
        out.push(entry);
      }
    }
    return out;
  };

  for (let i = 0; i < pattern.length; i++) {
    const ch = pattern[i];

    // Quantifiers must follow an atom (never start/group-open/alternation/quantifier)
    const strayQ = readQuantifierAt(i);
    if (strayQ) {
      if (!strayQ.ok) return strayQ;
      return {
        ok: false,
        reason: prevWasQuantifier
          ? "adjacent quantifiers are forbidden"
          : "dangling quantifier without preceding atom",
      };
    }

    if (ch === "(") {
      if (pattern[i + 1] === "?") {
        const c2 = pattern[i + 2];
        const c3 = pattern[i + 3];
        if (c2 === "=" || c2 === "!" || (c2 === "<" && (c3 === "=" || c3 === "!"))) {
          return { ok: false, reason: "lookahead/lookbehind assertions are forbidden" };
        }
        if (c2 === ":") {
          i += 2;
        } else if (c2 === "<") {
          const gt = pattern.indexOf(">", i + 3);
          if (gt <= i + 3) {
            return { ok: false, reason: "unterminated named capture group '(?<'" };
          }
          const gname = pattern.slice(i + 3, gt);
          if (!REGEX_GROUP_NAME_RE.test(gname)) {
            return { ok: false, reason: `invalid capture group name '${gname}'` };
          }
          i = gt;
        } else {
          return { ok: false, reason: "unsupported group prefix '(?'" };
        }
      }
      groupStack.push({
        hasQuantifier: false,
        hasAlternation: false,
        branchCount: 1,
        groupCharset: rxEmptySet(),
        entryActive: activeVarQuants.slice(),
        branchEndActives: [],
      });
      prevWasQuantifier = false;
      continue;
    }

    if (ch === "|") {
      totalAltCount += 1;
      if (totalAltCount > REGEX_MAX_ALTERNATIONS) {
        return {
          ok: false,
          reason: `too many alternation operators in regex (max ${REGEX_MAX_ALTERNATIONS})`,
        };
      }
      if (groupStack.length > 0) {
        const top = groupStack[groupStack.length - 1];
        top.hasAlternation = true;
        top.branchCount += 1;
        top.branchEndActives.push(activeVarQuants.slice());
        activeVarQuants = top.entryActive.slice();
      } else {
        topLevelBranches += 1;
        activeVarQuants = [];
      }
      prevWasQuantifier = false;
      continue;
    }

    if (ch === ")") {
      if (groupStack.length === 0) {
        return { ok: false, reason: "unmatched ')' in regex" };
      }
      const popped = groupStack.pop();
      const nextQ = i + 1 < pattern.length ? readQuantifierAt(i + 1) : null;
      if (nextQ) {
        if (!nextQ.ok) return nextQ;
        if (popped.hasQuantifier) {
          return { ok: false, reason: "nested quantifiers inside quantified group are forbidden" };
        }
        if (popped.hasAlternation) {
          return { ok: false, reason: "alternation inside quantified group is forbidden" };
        }
        if (rxIsEmptySet(popped.groupCharset)) {
          return { ok: false, reason: "quantified empty group is forbidden" };
        }
        activeVarQuants = popped.entryActive.slice();
        const qRes = applyQuantifier(popped.groupCharset, nextQ);
        if (!qRes.ok) return qRes;
        if (groupStack.length > 0) {
          const parent = groupStack[groupStack.length - 1];
          parent.hasQuantifier = true;
          rxUnionInto(parent.groupCharset, popped.groupCharset);
        }
        i += nextQ.len;
        prevWasQuantifier = true;
        continue;
      }

      // Unquantified group close: propagate BOTH hasQuantifier AND hasAlternation + charset
      if (popped.hasAlternation) {
        totalAltProduct *= popped.branchCount;
        if (totalAltProduct > REGEX_MAX_ALT_BRANCH_PRODUCT) {
          return {
            ok: false,
            reason: `excessive alternation branching product in regex (max ${REGEX_MAX_ALT_BRANCH_PRODUCT})`,
          };
        }
        popped.branchEndActives.push(activeVarQuants.slice());
        activeVarQuants = mergeActiveLists(popped.branchEndActives);
      }
      if (groupStack.length > 0) {
        const parent = groupStack[groupStack.length - 1];
        if (popped.hasQuantifier) parent.hasQuantifier = true;
        if (popped.hasAlternation) parent.hasAlternation = true;
        rxUnionInto(parent.groupCharset, popped.groupCharset);
      }
      prevWasQuantifier = false;
      continue;
    }

    if (ch === "^" || ch === "$") {
      // Zero-width anchors do not seal active quantifiers and cannot be quantified
      prevWasQuantifier = false;
      continue;
    }

    // Parse single atom (escape, character class, dot, or literal)
    let atomCharset = null;
    if (ch === "\\") {
      const esc = rxParseEscape(pattern, i, false, ignoreCase, unicode);
      if (!esc.ok) return esc;
      i = esc.nextIdx;
      if (esc.isAnchor) {
        prevWasQuantifier = false;
        continue;
      }
      atomCharset = esc.charset;
    } else if (ch === "[") {
      let j = i + 1;
      let negated = false;
      if (j < pattern.length && pattern[j] === "^") {
        negated = true;
        j++;
      }
      const clsSet = rxEmptySet();
      let closed = false;
      let prevSingleCode = null;
      let prevWasClassAtom = false;
      let classElemCount = 0;
      while (j < pattern.length) {
        const c = pattern[j];
        // In ECMAScript RegExp, `]` ALWAYS closes `[` immediately (no POSIX leading-`]` rule).
        if (c === "]") {
          closed = true;
          break;
        }
        if (
          c === "-" &&
          prevWasClassAtom &&
          j + 1 < pattern.length &&
          pattern[j + 1] !== "]"
        ) {
          if (prevSingleCode === null) {
            return { ok: false, reason: "character class escape in range is forbidden" };
          }
          let hiCode = null;
          let endIdx = j + 1;
          if (pattern[j + 1] === "\\") {
            const escHi = rxParseEscape(pattern, j + 1, true, ignoreCase, unicode);
            if (!escHi.ok) return escHi;
            endIdx = escHi.nextIdx;
            if (escHi.singleCode === null) {
              return { ok: false, reason: "character class escape in range is forbidden" };
            }
            hiCode = escHi.singleCode;
          } else {
            hiCode = pattern.charCodeAt(j + 1);
            if (
              unicode &&
              hiCode >= 0xd800 &&
              hiCode <= 0xdbff &&
              j + 2 < pattern.length
            ) {
              const low = pattern.charCodeAt(j + 2);
              if (low >= 0xdc00 && low <= 0xdfff) {
                hiCode = ((hiCode - 0xd800) << 10) + (low - 0xdc00) + 0x10000;
                endIdx = j + 2;
              }
            }
          }
          if (hiCode < prevSingleCode) {
            return { ok: false, reason: "invalid reversed range in character class" };
          }
          rxAddRange(clsSet, prevSingleCode, hiCode, ignoreCase, unicode);
          prevSingleCode = null;
          prevWasClassAtom = false;
          classElemCount += 1;
          j = endIdx + 1;
          continue;
        }
        if (c === "\\") {
          const esc = rxParseEscape(pattern, j, true, ignoreCase, unicode);
          if (!esc.ok) return esc;
          if (!negated || !esc.isApprox) {
            rxUnionInto(clsSet, esc.charset);
          }
          prevSingleCode = esc.singleCode;
          prevWasClassAtom = true;
          classElemCount += 1;
          j = esc.nextIdx + 1;
          continue;
        }
        let code = pattern.charCodeAt(j);
        if (
          unicode &&
          code >= 0xd800 &&
          code <= 0xdbff &&
          j + 1 < pattern.length
        ) {
          const low = pattern.charCodeAt(j + 1);
          if (low >= 0xdc00 && low <= 0xdfff) {
            code = ((code - 0xd800) << 10) + (low - 0xdc00) + 0x10000;
            j++;
          }
        }
        rxAddCode(clsSet, code, ignoreCase, unicode);
        prevSingleCode = code;
        prevWasClassAtom = true;
        classElemCount += 1;
        j++;
      }
      if (!closed) {
        return { ok: false, reason: "unclosed group or character class in regex" };
      }
      if (!negated && classElemCount === 0) {
        return { ok: false, reason: "empty character class '[]' is forbidden" };
      }
      i = j;
      atomCharset = negated ? rxInvertSet(clsSet) : clsSet;
    } else if (ch === ".") {
      atomCharset = rxDotSet();
    } else {
      atomCharset = rxEmptySet();
      let code = pattern.charCodeAt(i);
      if (
        unicode &&
        code >= 0xd800 &&
        code <= 0xdbff &&
        i + 1 < pattern.length
      ) {
        const low = pattern.charCodeAt(i + 1);
        if (low >= 0xdc00 && low <= 0xdfff) {
          code = ((code - 0xd800) << 10) + (low - 0xdc00) + 0x10000;
          i += 1;
        }
      }
      rxAddCode(atomCharset, code, ignoreCase, unicode);
    }

    recordAtomCharset(atomCharset);

    const nextQ = i + 1 < pattern.length ? readQuantifierAt(i + 1) : null;
    if (nextQ) {
      if (!nextQ.ok) return nextQ;
      const qRes = applyQuantifier(atomCharset, nextQ);
      if (!qRes.ok) return qRes;
      if (groupStack.length > 0) {
        groupStack[groupStack.length - 1].hasQuantifier = true;
      }
      i += nextQ.len;
      prevWasQuantifier = true;
    } else {
      sealActive(atomCharset);
      prevWasQuantifier = false;
    }
  }

  if (groupStack.length !== 0) {
    return { ok: false, reason: "unclosed group or character class in regex" };
  }
  if (topLevelBranches > 1) {
    totalAltProduct *= topLevelBranches;
    if (totalAltProduct > REGEX_MAX_ALT_BRANCH_PRODUCT) {
      return {
        ok: false,
        reason: `excessive alternation branching product in regex (max ${REGEX_MAX_ALT_BRANCH_PRODUCT})`,
      };
    }
  }

  try {
    // Compile once to verify syntax.
    // eslint-disable-next-line no-new
    new RegExp(pattern, flags);
  } catch (err) {
    return { ok: false, reason: err instanceof Error ? err.message : "invalid regex syntax" };
  }
  return { ok: true };
}

function getScalarByteWidth(spec) {
  const type = spec?.type || "u8";
  switch (type) {
    case "u8":
    case "i8":
    case "bit":
      return 1;
    case "u16le":
    case "u16be":
    case "i16le":
    case "i16be":
      return 2;
    case "u32le":
    case "u32be":
    case "i32le":
    case "i32be":
    case "f32le":
      return 4;
    case "f64le":
      return 8;
    case "bitmask": {
      const w = spec.width ?? 1;
      return Number.isInteger(w) && w >= 1 && w <= 4 ? w : 1;
    }
    case "bcd_packed_be":
    case "bcd_packed_le": {
      const n = spec.bytes ?? 2;
      return Number.isInteger(n) && n >= 1 && n <= 6 ? n : -1;
    }
    case "bcd_unpacked_be":
    case "bcd_unpacked_le": {
      const n = spec.bytes ?? 3;
      return Number.isInteger(n) && n >= 1 && n <= 8 ? n : -1;
    }
    default:
      return -1;
  }
}

/**
 * Decode binary scalar or strict fail-closed BCD value from `Uint8Array`.
 */
export function decodeBinaryScalar(bytes, spec) {
  if (!(bytes instanceof Uint8Array)) {
    return { ok: false, value: null, reason: "invalid_bytes" };
  }
  const type = spec?.type || "u8";
  const needed = getScalarByteWidth(spec);
  if (needed < 1 || bytes.length < needed) {
    return { ok: false, value: null, reason: "out_of_bounds" };
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  switch (type) {
    case "u8":
      return { ok: true, value: dv.getUint8(0) };
    case "i8":
      return { ok: true, value: dv.getInt8(0) };
    case "u16le":
      return { ok: true, value: dv.getUint16(0, true) };
    case "u16be":
      return { ok: true, value: dv.getUint16(0, false) };
    case "i16le":
      return { ok: true, value: dv.getInt16(0, true) };
    case "i16be":
      return { ok: true, value: dv.getInt16(0, false) };
    case "u32le":
      return { ok: true, value: dv.getUint32(0, true) };
    case "u32be":
      return { ok: true, value: dv.getUint32(0, false) };
    case "i32le":
      return { ok: true, value: dv.getInt32(0, true) };
    case "i32be":
      return { ok: true, value: dv.getInt32(0, false) };
    case "f32le": {
      const v = dv.getFloat32(0, true);
      if (!Number.isFinite(v)) return { ok: false, value: null, reason: "non_finite_float" };
      return { ok: true, value: Object.is(v, -0) ? 0 : v };
    }
    case "f64le": {
      const v = dv.getFloat64(0, true);
      if (!Number.isFinite(v)) return { ok: false, value: null, reason: "non_finite_float" };
      return { ok: true, value: Object.is(v, -0) ? 0 : v };
    }
    case "bit": {
      const idx = spec.bitIndex ?? 0;
      if (!Number.isInteger(idx) || idx < 0 || idx > 7) {
        return { ok: false, value: null, reason: "invalid_bit_index" };
      }
      return { ok: true, value: (bytes[0] >>> idx) & 1 };
    }
    case "bitmask": {
      const be = spec.endian === "be";
      let raw = 0;
      if (needed === 1) raw = dv.getUint8(0);
      else if (needed === 2) raw = dv.getUint16(0, !be);
      else if (needed === 3) {
        raw = be
          ? ((bytes[0] << 16) | (bytes[1] << 8) | bytes[2]) >>> 0
          : ((bytes[2] << 16) | (bytes[1] << 8) | bytes[0]) >>> 0;
      } else {
        raw = dv.getUint32(0, !be);
      }
      const mask = typeof spec.mask === "number" ? spec.mask >>> 0 : 0xffffffff;
      const shift = Number.isInteger(spec.shift) && spec.shift >= 0 && spec.shift <= 31 ? spec.shift : 0;
      return { ok: true, value: ((raw & mask) >>> shift) >>> 0 };
    }
    case "bcd_packed_be": {
      let acc = 0;
      for (let i = 0; i < needed; i++) {
        const b = bytes[i];
        const hi = (b >>> 4) & 0x0f;
        const lo = b & 0x0f;
        if (hi > 9 || lo > 9) {
          return { ok: false, value: null, reason: "invalid_bcd_nibble" };
        }
        acc = acc * 100 + hi * 10 + lo;
      }
      return { ok: true, value: acc };
    }
    case "bcd_packed_le": {
      let acc = 0;
      for (let i = needed - 1; i >= 0; i--) {
        const b = bytes[i];
        const hi = (b >>> 4) & 0x0f;
        const lo = b & 0x0f;
        if (hi > 9 || lo > 9) {
          return { ok: false, value: null, reason: "invalid_bcd_nibble" };
        }
        acc = acc * 100 + hi * 10 + lo;
      }
      return { ok: true, value: acc };
    }
    case "bcd_unpacked_be": {
      let acc = 0;
      for (let i = 0; i < needed; i++) {
        const d = bytes[i];
        if (d > 9) {
          return { ok: false, value: null, reason: "invalid_bcd_digit" };
        }
        acc = acc * 10 + d;
      }
      return { ok: true, value: acc };
    }
    case "bcd_unpacked_le": {
      let acc = 0;
      for (let i = needed - 1; i >= 0; i--) {
        const d = bytes[i];
        if (d > 9) {
          return { ok: false, value: null, reason: "invalid_bcd_digit" };
        }
        acc = acc * 10 + d;
      }
      return { ok: true, value: acc };
    }
    default:
      return { ok: false, value: null, reason: "unknown_scalar_type" };
  }
}

function toFiniteNumber(v) {
  if (typeof v === "number") return Number.isFinite(v) ? (Object.is(v, -0) ? 0 : v) : null;
  if (typeof v === "boolean") return v ? 1 : 0;
  return null;
}

/**
 * Pure total AST expression evaluator (zero `eval`, bounded depth, never throws).
 */
export function evaluateWatchExpr(expr, ctx = {}, depth = 0) {
  if (depth > MAX_EXPR_DEPTH) return null;
  if (expr === null || expr === undefined) return null;
  const t = typeof expr;
  if (t === "number") return Number.isFinite(expr) ? (Object.is(expr, -0) ? 0 : expr) : null;
  if (t === "boolean" || t === "string") return expr;
  if (!isPlainObject(expr)) return null;

  if (Object.hasOwn(expr, "const")) {
    return evaluateWatchExpr(expr.const, ctx, depth + 1);
  }
  if (Object.hasOwn(expr, "ref") && !Object.hasOwn(expr, "op")) {
    const key = expr.ref;
    if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return null;
    const fields = ctx.fields || {};
    const val = Object.hasOwn(fields, key) ? fields[key] : undefined;
    if (val === undefined || val === null) {
      return Object.hasOwn(expr, "default") ? evaluateWatchExpr(expr.default, ctx, depth + 1) : null;
    }
    return val;
  }
  if (Object.hasOwn(expr, "prevRef")) {
    const key = expr.prevRef;
    if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return null;
    const prev = ctx.prevFields || {};
    const val = Object.hasOwn(prev, key) ? prev[key] : undefined;
    if (val === undefined || val === null) {
      return Object.hasOwn(expr, "default") ? evaluateWatchExpr(expr.default, ctx, depth + 1) : null;
    }
    return val;
  }
  if (Object.hasOwn(expr, "reg")) {
    const key = expr.reg;
    if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return null;
    let val;
    if (ctx.runtimeRegs && Object.hasOwn(ctx.runtimeRegs, key)) {
      val = ctx.runtimeRegs[key];
    } else if (ctx.registers && Object.hasOwn(ctx.registers, key)) {
      val = ctx.registers[key];
    }
    if (val === undefined || val === null || !isJsonScalar(val)) {
      return Object.hasOwn(expr, "default") ? evaluateWatchExpr(expr.default, ctx, depth + 1) : null;
    }
    return val;
  }
  if (Object.hasOwn(expr, "flag") && !Object.hasOwn(expr, "op")) {
    const key = expr.flag;
    if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return false;
    const flags = ctx.flags || {};
    const raw = Object.hasOwn(flags, key) ? Boolean(flags[key]) : false;
    return Object.hasOwn(expr, "eq") ? raw === Boolean(expr.eq) : raw;
  }
  if (Array.isArray(expr.add)) {
    let sum = 0;
    for (const item of expr.add) {
      const n = toFiniteNumber(evaluateWatchExpr(item, ctx, depth + 1));
      if (n === null) return null;
      sum += n;
    }
    return Number.isFinite(sum) ? sum : null;
  }

  const op = expr.op;
  if (typeof op !== "string") return null;

  switch (op) {
    case "flag": {
      const key = expr.name ?? expr.flag;
      if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return false;
      const flags = ctx.flags || {};
      const raw = Object.hasOwn(flags, key) ? Boolean(flags[key]) : false;
      return Object.hasOwn(expr, "eq") ? raw === Boolean(expr.eq) : raw;
    }
    case "exists": {
      const key = expr.ref;
      if (typeof key !== "string" || FORBIDDEN_KEYS.has(key)) return false;
      const fields = ctx.fields || {};
      return Object.hasOwn(fields, key) && fields[key] !== null && fields[key] !== undefined;
    }
    case "add": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      let sum = 0;
      for (const a of args) {
        const n = toFiniteNumber(evaluateWatchExpr(a, ctx, depth + 1));
        if (n === null) return null;
        sum += n;
      }
      return Number.isFinite(sum) ? sum : null;
    }
    case "sub": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      if (a === null || b === null) return null;
      const r = a - b;
      return Number.isFinite(r) ? r : null;
    }
    case "mul": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      let prod = 1;
      for (const a of args) {
        const n = toFiniteNumber(evaluateWatchExpr(a, ctx, depth + 1));
        if (n === null) return null;
        prod *= n;
      }
      return Number.isFinite(prod) ? (Object.is(prod, -0) ? 0 : prod) : null;
    }
    case "div": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      if (a === null || b === null) return null;
      if (b === 0) {
        const fb = typeof expr.divByZero === "number" && Number.isFinite(expr.divByZero) ? expr.divByZero : 0;
        return fb;
      }
      const q = a / b;
      if (!Number.isFinite(q)) return null;
      return expr.floor ? Math.floor(q) : q;
    }
    case "mod": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      if (a === null || b === null) return null;
      if (b === 0) return 0;
      const r = a % b;
      return Number.isFinite(r) ? (Object.is(r, -0) ? 0 : r) : null;
    }
    case "min": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      let best = Infinity;
      for (const a of args) {
        const n = toFiniteNumber(evaluateWatchExpr(a, ctx, depth + 1));
        if (n === null) return null;
        if (n < best) best = n;
      }
      return Number.isFinite(best) ? best : null;
    }
    case "max": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      let best = -Infinity;
      for (const a of args) {
        const n = toFiniteNumber(evaluateWatchExpr(a, ctx, depth + 1));
        if (n === null) return null;
        if (n > best) best = n;
      }
      return Number.isFinite(best) ? best : null;
    }
    case "clamp": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value, ctx, depth + 1));
      const lo = toFiniteNumber(evaluateWatchExpr(expr.min, ctx, depth + 1));
      const hi = toFiniteNumber(evaluateWatchExpr(expr.max, ctx, depth + 1));
      if (v === null || lo === null || hi === null) return null;
      return Math.min(hi, Math.max(lo, v));
    }
    case "abs": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1));
      return v === null ? null : Math.abs(v);
    }
    case "floor": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1));
      return v === null ? null : Math.floor(v);
    }
    case "ceil": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1));
      return v === null ? null : Math.ceil(v);
    }
    case "round": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1));
      return v === null ? null : Math.round(v);
    }
    case "neg": {
      const v = toFiniteNumber(evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1));
      return v === null ? null : (v === 0 ? 0 : -v);
    }
    case "bitand": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      return a === null || b === null ? null : ((a | 0) & (b | 0)) >>> 0;
    }
    case "bitor": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      return a === null || b === null ? null : ((a | 0) | (b | 0)) >>> 0;
    }
    case "shr": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      return a === null || b === null ? null : (a >>> (b & 31)) >>> 0;
    }
    case "shl": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      return a === null || b === null ? null : ((a | 0) << (b & 31)) >>> 0;
    }
    case "kda": {
      const k = toFiniteNumber(evaluateWatchExpr(expr.kills, ctx, depth + 1)) ?? 0;
      const d = toFiniteNumber(evaluateWatchExpr(expr.deaths, ctx, depth + 1)) ?? 0;
      const a = expr.assists !== undefined
        ? (toFiniteNumber(evaluateWatchExpr(expr.assists, ctx, depth + 1)) ?? 0)
        : 0;
      const denom = Math.max(1, d);
      const scale = Number.isInteger(expr.precision) && expr.precision >= 0 && expr.precision <= 6
        ? Math.pow(10, expr.precision)
        : 1000;
      const out = Math.round(((k + a) / denom) * scale) / scale;
      return Number.isFinite(out) ? out : null;
    }
    case "frameTimeMs": {
      const frames = expr.frames !== undefined
        ? toFiniteNumber(evaluateWatchExpr(expr.frames, ctx, depth + 1))
        : (typeof ctx.frameCount === "number" ? ctx.frameCount : 0);
      const hz = typeof expr.hz === "number" && Number.isFinite(expr.hz) && expr.hz > 0
        ? expr.hz
        : (typeof ctx.targetHz === "number" && Number.isFinite(ctx.targetHz) && ctx.targetHz > 0 ? ctx.targetHz : 60);
      if (frames === null) return null;
      const ms = Math.round((frames * 1000) / hz);
      return Number.isFinite(ms) ? ms : null;
    }
    case "eq": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      return evaluateWatchExpr(aExpr, ctx, depth + 1) === evaluateWatchExpr(bExpr, ctx, depth + 1);
    }
    case "ne": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      return evaluateWatchExpr(aExpr, ctx, depth + 1) !== evaluateWatchExpr(bExpr, ctx, depth + 1);
    }
    case "gt":
    case "gte":
    case "lt":
    case "lte": {
      const [aExpr, bExpr] = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      const a = toFiniteNumber(evaluateWatchExpr(aExpr, ctx, depth + 1));
      const b = toFiniteNumber(evaluateWatchExpr(bExpr, ctx, depth + 1));
      if (a === null || b === null) return false;
      if (op === "gt") return a > b;
      if (op === "gte") return a >= b;
      if (op === "lt") return a < b;
      return a <= b;
    }
    case "and": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      for (const a of args) {
        if (!evaluateWatchExpr(a, ctx, depth + 1)) return false;
      }
      return true;
    }
    case "or": {
      const args = Array.isArray(expr.args) ? expr.args : [expr.left, expr.right];
      for (const a of args) {
        if (evaluateWatchExpr(a, ctx, depth + 1)) return true;
      }
      return false;
    }
    case "not": {
      return !evaluateWatchExpr(expr.value ?? expr.arg, ctx, depth + 1);
    }
    case "if": {
      const cond = evaluateWatchExpr(expr.cond, ctx, depth + 1);
      return cond
        ? evaluateWatchExpr(expr.then, ctx, depth + 1)
        : evaluateWatchExpr(expr.else, ctx, depth + 1);
    }
    default:
      return null;
  }
}

function readRamSlice(adapter, region, addr, len) {
  if (!Number.isInteger(addr) || addr < 0 || !Number.isInteger(len) || len <= 0) {
    return null;
  }
  try {
    if (typeof region === "string" && region.length > 0) {
      if (typeof adapter.readMemoryDomain === "function") {
        return adapter.readMemoryDomain(region, addr, len);
      }
      if (region === "sram") {
        const sram =
          typeof adapter.getSram === "function"
            ? adapter.getSram()
            : typeof adapter.getSramBytes === "function"
              ? adapter.getSramBytes()
              : null;
        if (sram instanceof Uint8Array && addr + len <= sram.length) {
          return sram.subarray(addr, addr + len);
        }
      }
    }
    if (typeof adapter.readMemory === "function") {
      return adapter.readMemory(addr, len);
    }
  } catch {
    return null;
  }
  return null;
}

function readStorageBytes(adapter, cache) {
  if (cache && cache.storage !== undefined) return cache.storage;
  let bytes = null;
  let elemBytes = 1;
  try {
    if (typeof adapter.getDiskBuffer === "function") {
      bytes = adapter.getDiskBuffer();
      elemBytes = 1;
    } else if (typeof adapter.getCartdata === "function") {
      const arr = adapter.getCartdata();
      if (ArrayBuffer.isView(arr)) {
        bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
        elemBytes = 4;
      }
    } else if (typeof adapter.getPmem === "function") {
      const arr = adapter.getPmem();
      if (ArrayBuffer.isView(arr)) {
        bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
        elemBytes = 4;
      }
    } else if (typeof adapter.getMemoryCard === "function") {
      const arr = adapter.getMemoryCard();
      if (ArrayBuffer.isView(arr)) {
        bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
        elemBytes = 4;
      }
    } else if (typeof adapter.getStorage === "function") {
      bytes = adapter.getStorage();
      elemBytes = 1;
    } else if (typeof adapter.getSram === "function") {
      bytes = adapter.getSram();
      elemBytes = 1;
    } else if (typeof adapter.getSramBytes === "function") {
      bytes = adapter.getSramBytes();
      elemBytes = 1;
    } else {
      const sysId = typeof adapter.describe === "function" ? adapter.describe()?.systemId : null;
      if ((sysId === "gb" || sysId === "gbc") && typeof adapter.readMemory === "function") {
        bytes = adapter.readMemory(0xa000, 0x2000);
        elemBytes = 1;
      }
    }
  } catch {
    bytes = null;
  }
  const res = bytes instanceof Uint8Array ? { bytes, elemBytes } : null;
  if (cache) cache.storage = res;
  return res;
}

function getCachedDebugState(adapter, cache) {
  if (cache && cache.debugState !== undefined) return cache.debugState;
  let dbg = null;
  if (typeof adapter.getDebugState === "function") {
    try {
      dbg = adapter.getDebugState();
    } catch {
      dbg = null;
    }
  }
  if (cache) cache.debugState = dbg;
  return dbg;
}

function unwrapVarValue(v) {
  if (v === undefined) return undefined;
  if (v === null || typeof v === "number" || typeof v === "boolean" || typeof v === "string") {
    if (typeof v === "number" && !Number.isFinite(v)) return null;
    return v;
  }
  if (isPlainObject(v) && typeof v.t === "string") {
    if (v.t === "num") return typeof v.v === "number" && Number.isFinite(v.v) ? v.v : null;
    if (v.t === "bool") return typeof v.v === "boolean" ? v.v : null;
    if (v.t === "str") return typeof v.v === "string" ? v.v : null;
    if (v.t === "none" || v.t === "nil") return null;
  }
  return undefined;
}

function traverseDotPath(obj, path) {
  if (!obj || typeof obj !== "object" || typeof path !== "string" || path.length === 0) {
    return undefined;
  }
  const parts = path.split(".");
  let cur = obj;
  for (const seg of parts) {
    if (!seg || FORBIDDEN_KEYS.has(seg)) return undefined;
    if (cur === null || cur === undefined || typeof cur !== "object") return undefined;
    if (!Object.hasOwn(cur, seg)) return undefined;
    cur = cur[seg];
  }
  return cur;
}

function readVariableValue(adapter, name, context) {
  if (typeof name !== "string" || name.length === 0 || FORBIDDEN_KEYS.has(name)) {
    return undefined;
  }
  const parts = name.split(".");
  for (const p of parts) {
    if (!p || FORBIDDEN_KEYS.has(p)) return undefined;
  }
  const cache = context?._cache;

  // 1. Fast direct readVariable(name)
  if (typeof adapter.readVariable === "function") {
    try {
      const v = adapter.readVariable(name);
      if (v !== undefined) return unwrapVarValue(v);
    } catch {
      // fall through
    }
  }

  // 2. Cached getVariables()
  if (typeof adapter.getVariables === "function") {
    let vars = cache?.variables;
    if (vars === undefined) {
      try {
        vars = adapter.getVariables();
      } catch {
        vars = null;
      }
      if (cache) cache.variables = vars;
    }
    if (vars && typeof vars === "object") {
      const found = traverseDotPath(vars, name);
      if (found !== undefined) return unwrapVarValue(found);
      const upper = name.toUpperCase();
      if (upper !== name) {
        const foundUpper = traverseDotPath(vars, upper);
        if (foundUpper !== undefined) return unwrapVarValue(foundUpper);
      }
    }
  }

  // 3. MakeCode Arcade getGameState()
  if (typeof adapter.getGameState === "function") {
    let gs = cache?.gameState;
    if (gs === undefined) {
      try {
        gs = adapter.getGameState();
      } catch {
        gs = null;
      }
      if (cache) cache.gameState = gs;
    }
    if (gs && typeof gs === "object") {
      if (gs.vars && typeof gs.vars === "object" && Object.hasOwn(gs.vars, name)) {
        return unwrapVarValue(gs.vars[name]);
      }
      if (Object.hasOwn(gs, name)) {
        return unwrapVarValue(gs[name]);
      }
    }
  }

  // 4. Optional snapshot() fallback
  if (context?.allowSnapshotFallback !== false && typeof adapter.snapshot === "function") {
    let snapPayload = cache?.snapPayload;
    if (snapPayload === undefined) {
      try {
        const res = adapter.snapshot();
        snapPayload = res && res.ok ? res.envelope?.payload ?? null : null;
      } catch {
        snapPayload = null;
      }
      if (cache) cache.snapPayload = snapPayload;
    }
    const vmState = snapPayload?.vmState;
    if (vmState && typeof vmState === "object") {
      const list = vmState.globals || vmState.userGlobals || vmState.vars;
      if (Array.isArray(list)) {
        const upper = name.toUpperCase();
        for (const entry of list) {
          if (Array.isArray(entry) && (entry[0] === name || entry[0] === upper)) {
            return unwrapVarValue(entry[1]);
          }
        }
      }
    }
  }

  return undefined;
}

function readTextSource(adapter, source, cache) {
  const key = source || "__auto__";
  if (cache && cache.textSources && Object.hasOwn(cache.textSources, key)) {
    return cache.textSources[key];
  }
  let text = null;
  try {
    if (source === "dos_vram") {
      if (typeof adapter.readMemory === "function") {
        const raw = adapter.readMemory(0xb8000, 4000);
        if (raw instanceof Uint8Array && raw.length >= 2) {
          const lines = [];
          for (let row = 0; row < 25; row++) {
            let line = "";
            for (let col = 0; col < 80; col++) {
              const off = (row * 80 + col) * 2;
              if (off >= raw.length) break;
              const ch = raw[off];
              line += ch >= 32 && ch < 127 ? String.fromCharCode(ch) : " ";
            }
            lines.push(line.trimEnd());
          }
          text = lines.join("\n");
        }
      }
    } else if (source === "output" || (!source && typeof adapter.getTextOutput === "function")) {
      const out = adapter.getTextOutput?.();
      if (typeof out === "string") text = out;
    } else if (source === "screen" || (!source && typeof adapter.getTextScreen === "function")) {
      const scr = adapter.getTextScreen?.();
      if (scr && Array.isArray(scr.lines)) {
        text = scr.lines.join("\n");
        if (Array.isArray(scr.dialog) && scr.dialog.length > 0) {
          text += `\n${scr.dialog.join("\n")}`;
        }
      }
    } else if (source === "trace" || (!source && typeof adapter.getTraceEntries === "function")) {
      const entries = adapter.getTraceEntries?.();
      if (Array.isArray(entries)) {
        text = entries.join("\n");
      }
    }
  } catch {
    text = null;
  }
  if (cache) {
    if (!cache.textSources) cache.textSources = Object.create(null);
    cache.textSources[key] = text;
  }
  return text;
}

/**
 * Inspect a single field from an adapter across the 5 supported read-only domains.
 * Always fail-closed (`{ ok: false, value: null, reason }`) on errors or OOB reads.
 */
export function inspectVmDomain(adapter, fieldSpec, context = {}) {
  if (!adapter || typeof adapter !== "object" || !isPlainObject(fieldSpec)) {
    return { ok: false, value: null, reason: "invalid_input" };
  }
  const cache = context._cache || null;

  // Derived expression field (no domain)
  if (fieldSpec.expr !== undefined && !fieldSpec.domain) {
    const val = evaluateWatchExpr(fieldSpec.expr, context);
    if (val === null || val === undefined) {
      if (Object.hasOwn(fieldSpec, "default")) {
        return { ok: true, value: fieldSpec.default };
      }
      return { ok: false, value: null, reason: "expr_null" };
    }
    return { ok: true, value: val };
  }

  const domain = fieldSpec.domain || "ram";

  if (domain === "ram") {
    const region = typeof fieldSpec.region === "string" ? fieldSpec.region : "";
    let addr;
    if (Array.isArray(fieldSpec.ptrChain)) {
      if (
        fieldSpec.ptrChain.length < 2 ||
        fieldSpec.ptrChain.length > MAX_PTR_CHAIN_DEPTH + 1
      ) {
        return { ok: false, value: null, reason: "invalid_ptr_chain" };
      }
      const ptrType = fieldSpec.ptrType || "u32le";
      if (!VALID_PTR_TYPES.has(ptrType)) {
        return { ok: false, value: null, reason: "invalid_ptr_type" };
      }
      const ptrWidth = ptrType.startsWith("u16") ? 2 : 4;
      const ptrMask =
        typeof fieldSpec.ptrMask === "number" && Number.isInteger(fieldSpec.ptrMask)
          ? fieldSpec.ptrMask >>> 0
          : null;
      const baseVal = evaluateWatchExpr(fieldSpec.ptrChain[0], context);
      if (typeof baseVal !== "number" || !Number.isInteger(baseVal) || baseVal < 0) {
        return { ok: false, value: null, reason: "invalid_base_addr" };
      }
      let curAddr = baseVal;
      for (let i = 1; i < fieldSpec.ptrChain.length; i++) {
        const ptrBytes = readRamSlice(adapter, region, curAddr, ptrWidth);
        if (!ptrBytes || ptrBytes.length < ptrWidth) {
          return { ok: false, value: null, reason: "ptr_oob" };
        }
        const dec = decodeBinaryScalar(ptrBytes, { type: ptrType });
        if (!dec.ok || typeof dec.value !== "number") {
          return { ok: false, value: null, reason: "ptr_decode_failed" };
        }
        let ptr = dec.value >>> 0;
        if (ptr === 0 && !fieldSpec.allowNullPtr) {
          return { ok: false, value: null, reason: "null_pointer" };
        }
        if (ptrMask !== null) {
          ptr = (ptr & ptrMask) >>> 0;
        }
        const offsetVal = evaluateWatchExpr(fieldSpec.ptrChain[i], context);
        if (typeof offsetVal !== "number" || !Number.isInteger(offsetVal)) {
          return { ok: false, value: null, reason: "invalid_ptr_offset" };
        }
        curAddr = ptr + offsetVal;
        if (curAddr < 0 || !Number.isSafeInteger(curAddr)) {
          return { ok: false, value: null, reason: "ptr_negative" };
        }
      }
      addr = curAddr;
    } else {
      const resolvedAddr = evaluateWatchExpr(fieldSpec.addr, context);
      if (typeof resolvedAddr !== "number" || !Number.isInteger(resolvedAddr) || resolvedAddr < 0) {
        return { ok: false, value: null, reason: "invalid_addr" };
      }
      addr = resolvedAddr;
    }
    const width = getScalarByteWidth(fieldSpec);
    if (width < 1) {
      return { ok: false, value: null, reason: "invalid_scalar_type" };
    }
    const bytes = readRamSlice(adapter, region, addr, width);
    if (!bytes || bytes.length < width) {
      return { ok: false, value: null, reason: "out_of_bounds" };
    }
    return decodeBinaryScalar(bytes, fieldSpec);
  }

  if (domain === "storage") {
    const sto = readStorageBytes(adapter, cache);
    if (!sto) {
      return { ok: false, value: null, reason: "storage_unavailable" };
    }
    const offset =
      fieldSpec.slot !== undefined
        ? Math.trunc(Number(fieldSpec.slot)) * sto.elemBytes
        : evaluateWatchExpr(fieldSpec.addr ?? 0, context);
    if (typeof offset !== "number" || !Number.isInteger(offset) || offset < 0) {
      return { ok: false, value: null, reason: "invalid_storage_offset" };
    }
    const width = getScalarByteWidth(fieldSpec);
    if (width < 1 || offset + width > sto.bytes.length) {
      return { ok: false, value: null, reason: "storage_oob" };
    }
    return decodeBinaryScalar(sto.bytes.subarray(offset, offset + width), fieldSpec);
  }

  if (domain === "register") {
    const name = fieldSpec.name;
    if (typeof name !== "string" || name.length === 0 || FORBIDDEN_KEYS.has(name)) {
      return { ok: false, value: null, reason: "invalid_register_name" };
    }
    const dbg = getCachedDebugState(adapter, cache);
    let val;
    if (dbg && typeof dbg === "object") {
      if (dbg.registers && typeof dbg.registers === "object" && Object.hasOwn(dbg.registers, name)) {
        val = dbg.registers[name];
      } else if (
        (name === "pc" || name === "sp" || name === "cycleCount" || name === "frameCount" || name === "memorySize") &&
        Object.hasOwn(dbg, name)
      ) {
        val = dbg[name];
      } else if (dbg.flags && typeof dbg.flags === "object" && Object.hasOwn(dbg.flags, name)) {
        val = dbg.flags[name];
      }
    }
    if (val === undefined && typeof adapter.getWorldState === "function") {
      try {
        const ws = adapter.getWorldState();
        if (ws && typeof ws === "object" && Object.hasOwn(ws, name)) val = ws[name];
      } catch {
        // ignore
      }
    }
    if (val === undefined && typeof adapter.getDiagnostics === "function") {
      try {
        const diag = adapter.getDiagnostics();
        if (diag && typeof diag === "object" && Object.hasOwn(diag, name)) val = diag[name];
      } catch {
        // ignore
      }
    }
    if (val === undefined) {
      if (Object.hasOwn(fieldSpec, "default")) return { ok: true, value: fieldSpec.default };
      return { ok: false, value: null, reason: "register_missing" };
    }
    if (typeof val === "number") {
      if (!Number.isFinite(val)) return { ok: false, value: null, reason: "register_non_finite" };
      let out = val;
      if (Number.isInteger(fieldSpec.bitIndex) && fieldSpec.bitIndex >= 0 && fieldSpec.bitIndex <= 31) {
        out = ((out >>> fieldSpec.bitIndex) & 1) >>> 0;
      } else {
        if (typeof fieldSpec.mask === "number") out = (out & fieldSpec.mask) >>> 0;
        if (Number.isInteger(fieldSpec.shift) && fieldSpec.shift >= 0 && fieldSpec.shift <= 31) {
          out = (out >>> fieldSpec.shift) >>> 0;
        }
      }
      return { ok: true, value: out };
    }
    if (!isJsonScalar(val)) {
      return { ok: false, value: null, reason: "register_invalid_type" };
    }
    return { ok: true, value: val };
  }

  if (domain === "variable") {
    const val = readVariableValue(adapter, fieldSpec.name, context);
    if (val === undefined || val === null) {
      if (Object.hasOwn(fieldSpec, "default")) {
        return { ok: true, value: fieldSpec.default };
      }
      return { ok: false, value: null, reason: "variable_missing" };
    }
    return { ok: true, value: val };
  }

  if (domain === "text") {
    const rawText = readTextSource(adapter, fieldSpec.source, cache);
    if (typeof rawText !== "string") {
      if (Object.hasOwn(fieldSpec, "default")) return { ok: true, value: fieldSpec.default };
      return { ok: false, value: null, reason: "text_unavailable" };
    }
    const tailLen = Math.min(
      Number.isInteger(fieldSpec.tailChars) && fieldSpec.tailChars > 0
        ? fieldSpec.tailChars
        : 1024,
      MAX_TEXT_TAIL_CHARS,
    );
    const slice = rawText.length > tailLen ? rawText.slice(-tailLen) : rawText;

    if (typeof fieldSpec.contains === "string") {
      return { ok: true, value: slice.includes(fieldSpec.contains) };
    }

    if (typeof fieldSpec.regex === "string") {
      const baseFlags = typeof fieldSpec.flags === "string" ? fieldSpec.flags : "";
      const safe = validateSafeRegex(fieldSpec.regex, baseFlags);
      if (!safe.ok) {
        return { ok: false, value: null, reason: `unsafe_regex:${safe.reason}` };
      }
      const parseMode = fieldSpec.parse || (fieldSpec.group === 0 ? "string" : "int");
      const wantGlobal =
        parseMode === "count" || fieldSpec.lastMatch === true || fieldSpec.matchAll === true;
      const flags = wantGlobal && !baseFlags.includes("g") ? `${baseFlags}g` : baseFlags;
      const re = new RegExp(fieldSpec.regex, flags);

      if (parseMode === "count") {
        let count = 0;
        let m;
        while ((m = re.exec(slice)) !== null && count < MAX_REGEX_MATCHES) {
          count += 1;
          if (m[0].length === 0) re.lastIndex += 1;
        }
        return { ok: true, value: count };
      }

      let match = null;
      if (wantGlobal) {
        let seen = 0;
        let m;
        while ((m = re.exec(slice)) !== null && seen < MAX_REGEX_MATCHES) {
          match = m;
          seen += 1;
          if (m[0].length === 0) re.lastIndex += 1;
        }
      } else {
        match = re.exec(slice);
      }

      if (!match) {
        if (parseMode === "bool") return { ok: true, value: false };
        if (Object.hasOwn(fieldSpec, "default")) return { ok: true, value: fieldSpec.default };
        return { ok: false, value: null, reason: "regex_no_match" };
      }
      if (parseMode === "bool") return { ok: true, value: true };
      const groupIdx = Number.isInteger(fieldSpec.group) && fieldSpec.group >= 0 ? fieldSpec.group : 1;
      const rawGroup = match[groupIdx] ?? match[0];
      if (parseMode === "string") return { ok: true, value: String(rawGroup) };
      const num = parseMode === "float" ? Number.parseFloat(rawGroup) : Number.parseInt(rawGroup, 10);
      if (!Number.isFinite(num)) {
        return { ok: false, value: null, reason: "regex_parse_nan" };
      }
      return { ok: true, value: num };
    }

    return { ok: false, value: null, reason: "text_spec_missing_matcher" };
  }

  return { ok: false, value: null, reason: "unknown_domain" };
}

const VALID_TEXT_SOURCES = new Set(["output", "screen", "trace", "dos_vram"]);

function isValidParamPlaceholder(v) {
  if (!isPlainObject(v)) return false;
  const rawKeys = Reflect.ownKeys(v);
  let enumCount = 0;
  for (let i = 0; i < rawKeys.length; i++) {
    const k = rawKeys[i];
    if (typeof k === "symbol" || FORBIDDEN_KEYS.has(k)) return false;
    if (!Object.prototype.propertyIsEnumerable.call(v, k)) continue;
    if (k !== "param" && k !== "default") return false;
    enumCount += 1;
  }
  if (enumCount === 0 || enumCount > 2 || !Object.hasOwn(v, "param")) return false;
  return typeof v.param === "string" && v.param.length > 0 && !FORBIDDEN_KEYS.has(v.param);
}

function isValidDottedName(name) {
  if (typeof name !== "string" || name.length === 0) return false;
  const parts = name.split(".");
  for (const seg of parts) {
    if (seg.length === 0 || FORBIDDEN_KEYS.has(seg)) return false;
  }
  return true;
}

function checkNoForbiddenOwnKeys(obj, path, errors) {
  const keys = Reflect.ownKeys(obj);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if (typeof k === "symbol") {
      errors.push(`${path}: forbidden symbol key`);
    } else if (FORBIDDEN_KEYS.has(k)) {
      errors.push(`${path}: forbidden key '${k}'`);
    }
  }
}

function validateAstNode(node, state, depth, path, errors, opts = { allowParams: true }) {
  state.nodes += 1;
  if (state.nodes > MAX_EXPR_NODES) {
    errors.push(`${path}: AST node count exceeds ${MAX_EXPR_NODES}`);
    return;
  }
  if (depth > MAX_EXPR_DEPTH) {
    errors.push(`${path}: AST depth exceeds ${MAX_EXPR_DEPTH}`);
    return;
  }
  if (node === null || node === undefined) return;
  const t = typeof node;
  if (t === "boolean" || t === "string") return;
  if (t === "number") {
    if (!Number.isFinite(node)) errors.push(`${path}: non-finite number`);
    return;
  }
  if (!isPlainObject(node)) {
    errors.push(`${path}: AST node must be primitive or plain object`);
    return;
  }
  const ownKeys = Reflect.ownKeys(node);
  for (let i = 0; i < ownKeys.length; i++) {
    const key = ownKeys[i];
    if (typeof key === "symbol") {
      errors.push(`${path}: forbidden symbol key`);
      return;
    }
    if (FORBIDDEN_KEYS.has(key)) {
      errors.push(`${path}: forbidden key '${key}'`);
      return;
    }
  }
  if (Object.hasOwn(node, "param")) {
    if (!opts.allowParams) {
      errors.push(`${path}: unresolved param placeholder`);
    }
    if (!isValidParamPlaceholder(node)) {
      errors.push(`${path}.param must be a valid non-forbidden parameter placeholder`);
    }
    if (Object.hasOwn(node, "default")) {
      validateAstNode(node.default, state, depth + 1, `${path}.default`, errors, opts);
    }
    return;
  }
  if (Object.hasOwn(node, "const")) {
    validateAstNode(node.const, state, depth + 1, `${path}.const`, errors, opts);
    return;
  }
  if (Object.hasOwn(node, "ref") && !Object.hasOwn(node, "op")) {
    if (typeof node.ref !== "string" || node.ref.length === 0 || FORBIDDEN_KEYS.has(node.ref)) {
      errors.push(`${path}.ref must be a valid field name`);
    }
    if (Object.hasOwn(node, "default")) {
      validateAstNode(node.default, state, depth + 1, `${path}.default`, errors, opts);
    }
    return;
  }
  if (Object.hasOwn(node, "prevRef")) {
    if (typeof node.prevRef !== "string" || node.prevRef.length === 0 || FORBIDDEN_KEYS.has(node.prevRef)) {
      errors.push(`${path}.prevRef must be a valid field name`);
    }
    if (Object.hasOwn(node, "default")) {
      validateAstNode(node.default, state, depth + 1, `${path}.default`, errors, opts);
    }
    return;
  }
  if (Object.hasOwn(node, "reg")) {
    if (typeof node.reg !== "string" || node.reg.length === 0 || FORBIDDEN_KEYS.has(node.reg)) {
      errors.push(`${path}.reg must be a valid register name`);
    }
    if (Object.hasOwn(node, "default")) {
      validateAstNode(node.default, state, depth + 1, `${path}.default`, errors, opts);
    }
    return;
  }
  if (Object.hasOwn(node, "flag") && !Object.hasOwn(node, "op")) {
    if (typeof node.flag !== "string" || node.flag.length === 0 || FORBIDDEN_KEYS.has(node.flag)) {
      errors.push(`${path}.flag must be a valid flag name`);
    }
    return;
  }
  if (Array.isArray(node.add)) {
    checkNoForbiddenOwnKeys(node.add, `${path}.add`, errors);
    for (let i = 0; i < node.add.length; i++) {
      validateAstNode(node.add[i], state, depth + 1, `${path}.add[${i}]`, errors, opts);
    }
    return;
  }
  if (typeof node.op !== "string" || !VALID_AST_OPS.has(node.op)) {
    errors.push(`${path}: unknown AST op '${String(node.op)}'`);
    return;
  }
  if (node.op === "exists") {
    if (typeof node.ref !== "string" || node.ref.length === 0 || FORBIDDEN_KEYS.has(node.ref)) {
      errors.push(`${path}.ref must be a valid field name`);
    }
  }
  if (node.op === "flag") {
    const flagKey = node.name ?? node.flag;
    if (typeof flagKey !== "string" || flagKey.length === 0 || FORBIDDEN_KEYS.has(flagKey)) {
      errors.push(`${path}: flag op requires a valid flag name`);
    }
    if (Object.hasOwn(node, "name") && (typeof node.name !== "string" || FORBIDDEN_KEYS.has(node.name))) {
      errors.push(`${path}.name is invalid`);
    }
    if (Object.hasOwn(node, "flag") && (typeof node.flag !== "string" || FORBIDDEN_KEYS.has(node.flag))) {
      errors.push(`${path}.flag is invalid`);
    }
  }
  if (node.args !== undefined && !Array.isArray(node.args)) {
    errors.push(`${path}.args must be an array`);
  } else if (Array.isArray(node.args)) {
    checkNoForbiddenOwnKeys(node.args, `${path}.args`, errors);
    for (let i = 0; i < node.args.length; i++) {
      validateAstNode(node.args[i], state, depth + 1, `${path}.args[${i}]`, errors, opts);
    }
  }
  for (const childKey of ["left", "right", "value", "arg", "min", "max", "cond", "then", "else", "kills", "deaths", "assists", "frames"]) {
    if (Object.hasOwn(node, childKey)) {
      validateAstNode(node[childKey], state, depth + 1, `${path}.${childKey}`, errors, opts);
    }
  }
}

/**
 * Validate a raw or resolved `id.vm-watch/v1` descriptor.
 */
export function validateWatchDescriptor(descriptor, options = {}) {
  const allowParams = options.allowParams !== false;
  const astOpts = { allowParams };
  const errors = [];
  if (!isPlainObject(descriptor)) {
    return { ok: false, errors: ["descriptor must be a plain object"] };
  }
  const topKeys = Reflect.ownKeys(descriptor);
  for (let i = 0; i < topKeys.length; i++) {
    const key = topKeys[i];
    if (typeof key === "symbol") {
      errors.push("forbidden top-level symbol key");
    } else if (FORBIDDEN_KEYS.has(key)) {
      errors.push(`forbidden top-level key '${key}'`);
    }
  }
  if (descriptor.schema !== VM_WATCH_SCHEMA) {
    errors.push(`schema must be '${VM_WATCH_SCHEMA}'`);
  }
  if (typeof descriptor.descriptorId !== "string" || !DESCRIPTOR_ID_RE.test(descriptor.descriptorId)) {
    errors.push("descriptorId must be a valid identifier (1..128 chars)");
  }
  if (descriptor.label !== undefined) {
    if (typeof descriptor.label !== "string" || descriptor.label.length > 256) {
      errors.push("label must be a string (max 256 chars)");
    }
  }
  if (typeof descriptor.systemId !== "string" || !SYSTEM_ID_RE.test(descriptor.systemId)) {
    errors.push("systemId must be a valid kebab-case VM id or '*'");
  }
  if (descriptor.systemIds !== undefined) {
    if (!Array.isArray(descriptor.systemIds) || descriptor.systemIds.length > 32) {
      errors.push("systemIds must be an array of at most 32 valid systemId strings");
    } else {
      checkNoForbiddenOwnKeys(descriptor.systemIds, "systemIds", errors);
      for (let i = 0; i < descriptor.systemIds.length; i++) {
        if (!Object.hasOwn(descriptor.systemIds, i)) {
          errors.push(`systemIds[${i}] must be a valid kebab-case VM id or '*'`);
          continue;
        }
        const sid = descriptor.systemIds[i];
        if (typeof sid !== "string" || !SYSTEM_ID_RE.test(sid)) {
          errors.push(`systemIds[${i}] must be a valid kebab-case VM id or '*'`);
        }
      }
    }
  }
  if (descriptor.cartridgeId !== undefined && descriptor.cartridgeId !== null) {
    if (
      typeof descriptor.cartridgeId !== "string" ||
      descriptor.cartridgeId.length === 0 ||
      descriptor.cartridgeId.length > 256
    ) {
      errors.push("cartridgeId must be a non-empty string (max 256 chars)");
    }
  }
  if (descriptor.cartridgeSha256 !== undefined && descriptor.cartridgeSha256 !== null) {
    if (typeof descriptor.cartridgeSha256 !== "string" || !SHA256_RE.test(descriptor.cartridgeSha256)) {
      errors.push("cartridgeSha256 must be 64 lowercase hex characters");
    }
  }
  if (descriptor.autoMatchSystem !== undefined && typeof descriptor.autoMatchSystem !== "boolean") {
    errors.push("autoMatchSystem must be a boolean");
  }
  if (descriptor.matchTier !== undefined) {
    if (typeof descriptor.matchTier !== "string" || !VALID_MATCH_TIERS.has(descriptor.matchTier)) {
      errors.push(
        `matchTier must be one of: ${WATCH_MATCH_TIERS.join(", ")}`,
      );
    }
  }
  if (descriptor.descriptorSha256 !== undefined) {
    if (typeof descriptor.descriptorSha256 !== "string" || !SHA256_RE.test(descriptor.descriptorSha256)) {
      errors.push("descriptorSha256 must be 64 lowercase hex characters");
    }
  }
  if (descriptor.targetHz !== undefined) {
    if (typeof descriptor.targetHz !== "number" || !Number.isFinite(descriptor.targetHz) || descriptor.targetHz <= 0 || descriptor.targetHz > 240) {
      errors.push("targetHz must be a finite number in (0, 240]");
    }
  }
  if (descriptor.params !== undefined) {
    if (!isPlainObject(descriptor.params)) {
      errors.push("params must be a plain object");
    } else {
      checkNoForbiddenOwnKeys(descriptor.params, "params", errors);
      try {
        clonePlain(descriptor.params, 0, { nodes: 0 });
      } catch (err) {
        errors.push(`params: ${err?.message || "invalid params value"}`);
      }
    }
  }

  // Validate fields (may be empty if extending a parent)
  const hasExtends = typeof descriptor.extends === "string" && descriptor.extends.length > 0;
  if (descriptor.fields !== undefined) {
    if (!isPlainObject(descriptor.fields)) {
      errors.push("fields must be a plain object");
    } else {
      checkNoForbiddenOwnKeys(descriptor.fields, "fields", errors);
      for (const [fname, fspec] of Object.entries(descriptor.fields)) {
        if (FORBIDDEN_KEYS.has(fname)) {
          errors.push(`fields.${fname}: forbidden key`);
          continue;
        }
        if (!isPlainObject(fspec)) {
          errors.push(`fields.${fname}: must be a plain object`);
          continue;
        }
        checkNoForbiddenOwnKeys(fspec, `fields.${fname}`, errors);
        if (Object.hasOwn(fspec, "default") && fspec.default !== undefined) {
          if (allowParams && isValidParamPlaceholder(fspec.default)) {
            if (
              Object.hasOwn(fspec.default, "default") &&
              fspec.default.default !== undefined &&
              !isJsonScalar(fspec.default.default)
            ) {
              errors.push(`fields.${fname}.default.default must be null, boolean, string, or finite number`);
            }
          } else if (!isJsonScalar(fspec.default)) {
            errors.push(`fields.${fname}.default must be null, boolean, string, or finite number`);
          }
        }
        if (fspec.expr !== undefined && !fspec.domain) {
          validateAstNode(fspec.expr, { nodes: 0 }, 0, `fields.${fname}.expr`, errors, astOpts);
          continue;
        }
        const dom = fspec.domain || "ram";
        if (!VALID_DOMAINS.has(dom)) {
          errors.push(`fields.${fname}.domain: unknown domain '${String(dom)}'`);
          continue;
        }
        if (dom === "ram" || dom === "storage") {
          const typeVal = fspec.type === undefined ? "u8" : fspec.type;
          if (allowParams && isValidParamPlaceholder(typeVal)) {
            if (Object.hasOwn(typeVal, "default") && !VALID_SCALAR_TYPES.has(typeVal.default)) {
              errors.push(`fields.${fname}.type.default: unsupported scalar type '${String(typeVal.default)}'`);
            }
          } else if (typeof typeVal !== "string" || !VALID_SCALAR_TYPES.has(typeVal)) {
            errors.push(`fields.${fname}.type: unsupported scalar type '${String(typeVal)}'`);
          }
          if (fspec.region !== undefined) {
            if (allowParams && isValidParamPlaceholder(fspec.region)) {
              if (
                Object.hasOwn(fspec.region, "default") &&
                fspec.region.default !== null &&
                (typeof fspec.region.default !== "string" || FORBIDDEN_KEYS.has(fspec.region.default))
              ) {
                errors.push(`fields.${fname}.region.default must be a valid region string`);
              }
            } else if (
              fspec.region !== null &&
              (typeof fspec.region !== "string" || FORBIDDEN_KEYS.has(fspec.region))
            ) {
              errors.push(`fields.${fname}.region must be a valid region string`);
            }
          }
          if (fspec.bytes !== undefined) {
            if (allowParams && isValidParamPlaceholder(fspec.bytes)) {
              if (
                Object.hasOwn(fspec.bytes, "default") &&
                (!Number.isInteger(fspec.bytes.default) || fspec.bytes.default < 1 || fspec.bytes.default > 8)
              ) {
                errors.push(`fields.${fname}.bytes.default must be an integer in 1..8`);
              }
            } else if (!Number.isInteger(fspec.bytes) || fspec.bytes < 1 || fspec.bytes > 8) {
              errors.push(`fields.${fname}.bytes must be an integer in 1..8`);
            }
          }
          if (fspec.ptrChain !== undefined) {
            if (!Array.isArray(fspec.ptrChain) || fspec.ptrChain.length < 2 || fspec.ptrChain.length > MAX_PTR_CHAIN_DEPTH + 1) {
              errors.push(`fields.${fname}.ptrChain: must have 2..${MAX_PTR_CHAIN_DEPTH + 1} entries (max depth ${MAX_PTR_CHAIN_DEPTH})`);
            } else {
              checkNoForbiddenOwnKeys(fspec.ptrChain, `fields.${fname}.ptrChain`, errors);
              for (let i = 0; i < fspec.ptrChain.length; i++) {
                if (fspec.ptrChain[i] === null || fspec.ptrChain[i] === undefined) {
                  errors.push(`fields.${fname}.ptrChain[${i}] must be a non-null address/offset expression`);
                } else {
                  validateAstNode(fspec.ptrChain[i], { nodes: 0 }, 0, `fields.${fname}.ptrChain[${i}]`, errors, astOpts);
                }
              }
            }
            if (fspec.ptrType !== undefined) {
              if (allowParams && isValidParamPlaceholder(fspec.ptrType)) {
                if (Object.hasOwn(fspec.ptrType, "default") && !VALID_PTR_TYPES.has(fspec.ptrType.default)) {
                  errors.push(`fields.${fname}.ptrType.default: unsupported pointer type '${String(fspec.ptrType.default)}'`);
                }
              } else if (!VALID_PTR_TYPES.has(fspec.ptrType)) {
                errors.push(`fields.${fname}.ptrType: unsupported pointer type '${String(fspec.ptrType)}'`);
              }
            }
          } else if (fspec.addr === null) {
            errors.push(`fields.${fname}.addr must be non-null`);
          } else if (fspec.addr !== undefined) {
            validateAstNode(fspec.addr, { nodes: 0 }, 0, `fields.${fname}.addr`, errors, astOpts);
          } else if (dom === "ram") {
            errors.push(`fields.${fname}: ram field requires addr or ptrChain`);
          }
        } else if (dom === "register" || dom === "variable") {
          if (allowParams && isValidParamPlaceholder(fspec.name)) {
            if (Object.hasOwn(fspec.name, "default") && !isValidDottedName(fspec.name.default)) {
              errors.push(`fields.${fname}.name.default: must be a valid non-forbidden identifier`);
            }
          } else if (!isValidDottedName(fspec.name)) {
            errors.push(`fields.${fname}.name: must be a valid non-forbidden identifier`);
          }
        } else if (dom === "text") {
          if (fspec.source !== undefined) {
            if (allowParams && isValidParamPlaceholder(fspec.source)) {
              if (Object.hasOwn(fspec.source, "default") && !VALID_TEXT_SOURCES.has(fspec.source.default)) {
                errors.push(`fields.${fname}.source.default: unsupported text source '${String(fspec.source.default)}'`);
              }
            } else if (!VALID_TEXT_SOURCES.has(fspec.source)) {
              errors.push(`fields.${fname}.source: unsupported text source '${String(fspec.source)}'`);
            }
          }
          if (fspec.regex !== undefined) {
            if (allowParams && isValidParamPlaceholder(fspec.regex)) {
              if (Object.hasOwn(fspec.regex, "default")) {
                const safeDef = validateSafeRegex(fspec.regex.default, fspec.flags || "");
                if (!safeDef.ok) {
                  errors.push(`fields.${fname}.regex.default: ${safeDef.reason}`);
                }
              }
            } else {
              const safe = validateSafeRegex(fspec.regex, fspec.flags || "");
              if (!safe.ok) {
                errors.push(`fields.${fname}.regex: ${safe.reason}`);
              }
            }
          } else if (fspec.contains !== undefined) {
            if (allowParams && isValidParamPlaceholder(fspec.contains)) {
              if (Object.hasOwn(fspec.contains, "default") && typeof fspec.contains.default !== "string") {
                errors.push(`fields.${fname}.contains.default must be a string`);
              }
            } else if (typeof fspec.contains !== "string") {
              errors.push(`fields.${fname}.contains must be a string`);
            }
          } else {
            errors.push(`fields.${fname}: text field requires regex or contains`);
          }
        }
      }
    }
  } else if (!hasExtends) {
    errors.push("fields is required when descriptor does not extend a pattern");
  }

  // Validate boards
  if (descriptor.boards !== undefined) {
    if (!Array.isArray(descriptor.boards)) {
      errors.push("boards must be an array");
    } else {
      checkNoForbiddenOwnKeys(descriptor.boards, "boards", errors);
      const seenBoards = new Set();
      for (let i = 0; i < descriptor.boards.length; i++) {
        const b = descriptor.boards[i];
        if (!isPlainObject(b)) {
          errors.push(`boards[${i}] must be a plain object`);
          continue;
        }
        checkNoForbiddenOwnKeys(b, `boards[${i}]`, errors);
        if (typeof b.boardId !== "string" || !BOARD_ID_RE.test(b.boardId)) {
          errors.push(`boards[${i}].boardId is invalid`);
        } else if (seenBoards.has(b.boardId)) {
          errors.push(`boards[${i}].boardId '${b.boardId}' is duplicated`);
        } else {
          seenBoards.add(b.boardId);
        }
        if (b.label !== undefined) {
          if (allowParams && isValidParamPlaceholder(b.label)) {
            if (Object.hasOwn(b.label, "default") && typeof b.label.default !== "string") {
              errors.push(`boards[${i}].label.default must be a string`);
            }
          } else if (typeof b.label !== "string") {
            errors.push(`boards[${i}].label must be a string`);
          }
        }
        if (b.kind !== undefined) {
          if (allowParams && isValidParamPlaceholder(b.kind)) {
            if (
              Object.hasOwn(b.kind, "default") &&
              (typeof b.kind.default !== "string" || b.kind.default.length === 0 || b.kind.default.length > 64)
            ) {
              errors.push(`boards[${i}].kind.default must be a non-empty string (max 64 chars)`);
            }
          } else if (typeof b.kind !== "string" || b.kind.length === 0 || b.kind.length > 64) {
            errors.push(`boards[${i}].kind must be a non-empty string (max 64 chars)`);
          }
        }
        if (b.metric !== undefined) {
          if (allowParams && isValidParamPlaceholder(b.metric)) {
            if (Object.hasOwn(b.metric, "default") && typeof b.metric.default !== "string") {
              errors.push(`boards[${i}].metric.default must be a string`);
            }
          } else if (typeof b.metric !== "string") {
            errors.push(`boards[${i}].metric must be a string`);
          }
        }
        if (b.sort !== "asc" && b.sort !== "desc") {
          errors.push(`boards[${i}].sort must be 'asc' or 'desc'`);
        }
        if (b.value === undefined || b.value === null) {
          errors.push(`boards[${i}].value is required and must be non-null`);
        } else {
          validateAstNode(b.value, { nodes: 0 }, 0, `boards[${i}].value`, errors, astOpts);
        }
        if (b.eligibleWhen !== undefined) {
          validateAstNode(b.eligibleWhen, { nodes: 0 }, 0, `boards[${i}].eligibleWhen`, errors, astOpts);
        }
        if (b.tieBreakers !== undefined && !Array.isArray(b.tieBreakers)) {
          errors.push(`boards[${i}].tieBreakers must be an array`);
        } else if (Array.isArray(b.tieBreakers)) {
          checkNoForbiddenOwnKeys(b.tieBreakers, `boards[${i}].tieBreakers`, errors);
          for (let j = 0; j < b.tieBreakers.length; j++) {
            const tb = b.tieBreakers[j];
            if (!isPlainObject(tb)) {
              errors.push(`boards[${i}].tieBreakers[${j}] must be a plain object`);
              continue;
            }
            checkNoForbiddenOwnKeys(tb, `boards[${i}].tieBreakers[${j}]`, errors);
            if (typeof tb.metric !== "string" || tb.metric.length === 0 || FORBIDDEN_KEYS.has(tb.metric)) {
              errors.push(`boards[${i}].tieBreakers[${j}].metric is invalid`);
            }
            if (tb.sort !== "asc" && tb.sort !== "desc") {
              errors.push(`boards[${i}].tieBreakers[${j}].sort must be 'asc' or 'desc'`);
            }
            if (tb.value === undefined || tb.value === null) {
              errors.push(`boards[${i}].tieBreakers[${j}].value is required and must be non-null`);
            } else {
              validateAstNode(tb.value, { nodes: 0 }, 0, `boards[${i}].tieBreakers[${j}].value`, errors, astOpts);
            }
          }
        }
        if (b.metrics !== undefined && !isPlainObject(b.metrics)) {
          errors.push(`boards[${i}].metrics must be a plain object`);
        } else if (isPlainObject(b.metrics)) {
          checkNoForbiddenOwnKeys(b.metrics, `boards[${i}].metrics`, errors);
          for (const [mk, mv] of Object.entries(b.metrics)) {
            if (FORBIDDEN_KEYS.has(mk)) errors.push(`boards[${i}].metrics.${mk}: forbidden key`);
            else validateAstNode(mv, { nodes: 0 }, 0, `boards[${i}].metrics.${mk}`, errors, astOpts);
          }
        }
      }
    }
  } else if (!hasExtends) {
    errors.push("boards is required when descriptor does not extend a pattern");
  }

  // Validate lifecycle
  if (descriptor.lifecycle !== undefined) {
    if (!isPlainObject(descriptor.lifecycle)) {
      errors.push("lifecycle must be a plain object");
    } else {
      checkNoForbiddenOwnKeys(descriptor.lifecycle, "lifecycle", errors);
      for (const lk of ["startWhen", "levelKey", "lapKey", "terminalWhen", "resetWhen"]) {
        if (descriptor.lifecycle[lk] !== undefined) {
          validateAstNode(descriptor.lifecycle[lk], { nodes: 0 }, 0, `lifecycle.${lk}`, errors, astOpts);
        }
      }
    }
  }

  // Validate invariants
  if (descriptor.invariants !== undefined) {
    if (!Array.isArray(descriptor.invariants)) {
      errors.push("invariants must be an array");
    } else {
      checkNoForbiddenOwnKeys(descriptor.invariants, "invariants", errors);
      for (let i = 0; i < descriptor.invariants.length; i++) {
        const inv = descriptor.invariants[i];
        if (!isPlainObject(inv) || !VALID_INVARIANT_KINDS.has(inv.kind)) {
          errors.push(`invariants[${i}].kind is invalid`);
          continue;
        }
        checkNoForbiddenOwnKeys(inv, `invariants[${i}]`, errors);
        if (typeof inv.ref !== "string" || inv.ref.length === 0 || FORBIDDEN_KEYS.has(inv.ref)) {
          errors.push(`invariants[${i}].ref is invalid`);
        }
        if (inv.kind === "monotonic" && !VALID_MONOTONIC_DIRS.has(inv.direction)) {
          errors.push(`invariants[${i}].direction is invalid`);
        }
        if (inv.kind === "deltaMax" && inv.maxDelta !== undefined) {
          if (allowParams && isValidParamPlaceholder(inv.maxDelta)) {
            if (
              Object.hasOwn(inv.maxDelta, "default") &&
              (typeof inv.maxDelta.default !== "number" || !Number.isFinite(inv.maxDelta.default) || inv.maxDelta.default < 0)
            ) {
              errors.push(`invariants[${i}].maxDelta.default must be a finite non-negative number`);
            }
          } else if (typeof inv.maxDelta !== "number" || !Number.isFinite(inv.maxDelta) || inv.maxDelta < 0) {
            errors.push(`invariants[${i}].maxDelta must be a finite non-negative number`);
          }
        }
        if (inv.kind === "range") {
          for (const bk of ["min", "max"]) {
            if (inv[bk] !== undefined) {
              if (allowParams && isValidParamPlaceholder(inv[bk])) {
                if (
                  Object.hasOwn(inv[bk], "default") &&
                  (typeof inv[bk].default !== "number" || !Number.isFinite(inv[bk].default))
                ) {
                  errors.push(`invariants[${i}].${bk}.default must be a finite number`);
                }
              } else if (typeof inv[bk] !== "number" || !Number.isFinite(inv[bk])) {
                errors.push(`invariants[${i}].${bk} must be a finite number`);
              }
            }
          }
        }
      }
    }
  }

  // Validate combat
  if (descriptor.combat !== undefined) {
    if (!isPlainObject(descriptor.combat)) {
      errors.push("combat must be a plain object");
    } else {
      checkNoForbiddenOwnKeys(descriptor.combat, "combat", errors);
      for (const ck of ["wins", "losses", "draws", "kills", "deaths", "assists"]) {
        if (descriptor.combat[ck] !== undefined) {
          validateAstNode(descriptor.combat[ck], { nodes: 0 }, 0, `combat.${ck}`, errors, astOpts);
        }
      }
    }
  }

  return { ok: errors.length === 0, errors };
}

function substituteParams(node, params, depth = 0, budget = { nodes: 0 }) {
  budget.nodes += 1;
  if (budget.nodes > MAX_CLONE_NODES) {
    throw new RangeError("watch clone exceeds maximum node budget");
  }
  if (depth > 24) throw new RangeError("parameter substitution depth exceeded");
  if (node === null || node === undefined || typeof node !== "object") return node;
  if (Array.isArray(node)) {
    const out = new Array(node.length);
    for (let i = 0; i < node.length; i++) {
      out[i] = substituteParams(node[i], params, depth + 1, budget);
    }
    return out;
  }
  const rawKeys = assertNoForbiddenOrSymbolKeys(node, "watch descriptor");
  if (
    Object.hasOwn(node, "param") &&
    rawKeys.every((k) => !Object.prototype.propertyIsEnumerable.call(node, k) || k === "param" || k === "default")
  ) {
    const key = node.param;
    if (typeof key !== "string" || key.length === 0 || FORBIDDEN_KEYS.has(key)) {
      throw new Error(`Invalid watch parameter placeholder '${String(key)}'`);
    }
    if (Object.hasOwn(params, key) && params[key] !== undefined) {
      return clonePlain(params[key], depth + 1, budget);
    }
    if (Object.hasOwn(node, "default") && node.default !== undefined) {
      return substituteParams(node.default, params, depth + 1, budget);
    }
    throw new Error(`Unresolved watch parameter "${key}" has no value or default`);
  }
  const out = {};
  for (let i = 0; i < rawKeys.length; i++) {
    const k = rawKeys[i];
    if (!Object.prototype.propertyIsEnumerable.call(node, k)) continue;
    Object.defineProperty(out, k, {
      value: substituteParams(node[k], params, depth + 1, budget),
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  return out;
}

/**
 * Create a watch registry holding patterns & cartridge descriptors.
 */
export function createWatchRegistry({
  patterns = BUILTIN_WATCH_PATTERNS,
  descriptors = BUILTIN_WATCH_DESCRIPTORS,
} = {}) {
  const patternMap = new Map();
  const descriptorMap = new Map();
  const bySystemSha = new Map();
  const bySystemCartId = new Map();
  const autoMatchBySystem = new Map();

  for (const p of patterns) {
    patternMap.set(p.descriptorId, p);
    if (p.autoMatchSystem && typeof p.systemId === "string" && p.systemId !== "*") {
      autoMatchBySystem.set(p.systemId, p);
    }
  }
  for (const d of descriptors) {
    descriptorMap.set(d.descriptorId, d);
    if (typeof d.systemId === "string" && typeof d.cartridgeSha256 === "string") {
      bySystemSha.set(`${d.systemId}:${d.cartridgeSha256.toLowerCase()}`, d);
    }
    if (typeof d.systemId === "string" && typeof d.cartridgeId === "string") {
      bySystemCartId.set(`${d.systemId}:${d.cartridgeId}`, d);
    }
  }

  return Object.freeze({
    patterns: patternMap,
    descriptors: descriptorMap,
    bySystemSha,
    bySystemCartId,
    autoMatchBySystem,
  });
}

const DEFAULT_REGISTRY = createWatchRegistry();
const RESOLVED_DESCRIPTORS = new WeakSet();
const MATCH_TIER_CACHE = new WeakMap();

function annotateMatchTier(resolved, matchTier) {
  let byTier = MATCH_TIER_CACHE.get(resolved);
  if (!byTier) {
    byTier = Object.create(null);
    MATCH_TIER_CACHE.set(resolved, byTier);
  }
  if (byTier[matchTier]) {
    return byTier[matchTier];
  }
  const annotated = Object.freeze({
    ...resolved,
    matchTier,
  });
  RESOLVED_DESCRIPTORS.add(annotated);
  byTier[matchTier] = annotated;
  return annotated;
}

/**
 * Resolve a descriptor object or ID through its `extends` inheritance chain,
 * substitute `{ param }` placeholders structurally, validate, and attach `descriptorSha256`.
 */
export function resolveWatchDescriptor(descriptorOrId, registry = DEFAULT_REGISTRY) {
  if (RESOLVED_DESCRIPTORS.has(descriptorOrId)) {
    return descriptorOrId;
  }
  let raw = descriptorOrId;
  if (typeof descriptorOrId === "string") {
    raw =
      registry.descriptors.get(descriptorOrId) ||
      registry.patterns.get(descriptorOrId) ||
      null;
    if (!raw) {
      throw new Error(`Unknown watch descriptor '${descriptorOrId}'`);
    }
  }
  if (!isPlainObject(raw)) {
    throw new Error("Watch descriptor must be a plain object or known descriptorId");
  }

  const chain = [];
  const seen = new Set();
  let cur = raw;
  while (cur) {
    if (!isPlainObject(cur)) {
      throw new Error("Watch descriptor layer must be a plain object");
    }
    assertNoForbiddenOrSymbolKeys(cur, "watch descriptor");
    const layerDescriptorId = cur.descriptorId;
    const id = typeof layerDescriptorId === "string" ? layerDescriptorId : `__anon_${chain.length}`;
    if (seen.has(id)) {
      throw new Error(`Circular watch descriptor inheritance involving '${id}'`);
    }
    seen.add(id);
    chain.push({ layer: cur, descriptorId: layerDescriptorId });
    if (chain.length > MAX_INHERITANCE_DEPTH + 1) {
      throw new Error(`Watch descriptor inheritance depth exceeds ${MAX_INHERITANCE_DEPTH}`);
    }
    const layerExtends = cur.extends;
    if (typeof layerExtends === "string" && layerExtends.length > 0) {
      const parent =
        registry.descriptors.get(layerExtends) ||
        registry.patterns.get(layerExtends) ||
        null;
      if (!parent) {
        throw new Error(`Watch descriptor '${id}' extends unknown parent '${layerExtends}'`);
      }
      cur = parent;
    } else if (layerExtends !== undefined && layerExtends !== null && layerExtends !== "") {
      throw new Error(`Watch descriptor '${id}' has invalid extends value`);
    } else {
      cur = null;
    }
  }

  // Merge base -> child (each layer property read strictly once into a local variable)
  chain.reverse();
  const cloneBudget = { nodes: 0 };
  let mergedParams = {};
  let mergedFields = {};
  let mergedBoards = [];
  let mergedLifecycle = {};
  let mergedInvariants = [];
  let mergedCombat = undefined;
  const meta = {};

  for (const { layer, descriptorId: layerDescriptorId } of chain) {
    const layerSchema = layer.schema;
    if (layerSchema !== undefined) meta.schema = layerSchema;
    if (layerDescriptorId !== undefined) meta.descriptorId = layerDescriptorId;

    const layerLabel = layer.label;
    if (layerLabel !== undefined) {
      if (typeof layerLabel !== "string" || layerLabel.length > 256) {
        throw new Error("Watch descriptor label must be a string (max 256 chars)");
      }
      meta.label = layerLabel;
    }

    const layerSystemId = layer.systemId;
    if (layerSystemId !== undefined) {
      if (typeof layerSystemId !== "string" || !SYSTEM_ID_RE.test(layerSystemId)) {
        throw new Error("Watch descriptor systemId must be a valid kebab-case VM id or '*'");
      }
      if (layerSystemId !== "*" || meta.systemId === undefined) {
        meta.systemId = layerSystemId;
      }
    }

    const layerSystemIds = layer.systemIds;
    if (layerSystemIds !== undefined) {
      if (!Array.isArray(layerSystemIds)) {
        throw new Error("Watch descriptor systemIds must be an array of valid systemId strings");
      }
      const clonedSystemIds = clonePlain(layerSystemIds, 0, cloneBudget);
      if (clonedSystemIds.length > 32) {
        throw new Error("Watch descriptor systemIds must contain at most 32 entries");
      }
      for (let i = 0; i < clonedSystemIds.length; i++) {
        if (typeof clonedSystemIds[i] !== "string" || !SYSTEM_ID_RE.test(clonedSystemIds[i])) {
          throw new Error(`Watch descriptor systemIds[${i}] must be a valid kebab-case VM id or '*'`);
        }
      }
      meta.systemIds = clonedSystemIds;
    }

    const layerCartridgeId = layer.cartridgeId;
    if (layerCartridgeId !== undefined) {
      if (layerCartridgeId === null) {
        meta.cartridgeId = undefined;
      } else if (
        typeof layerCartridgeId !== "string" ||
        layerCartridgeId.length === 0 ||
        layerCartridgeId.length > 256
      ) {
        throw new Error("Watch descriptor cartridgeId must be a non-empty string (max 256 chars)");
      } else {
        meta.cartridgeId = layerCartridgeId;
      }
    }

    const layerCartridgeSha256 = layer.cartridgeSha256;
    if (layerCartridgeSha256 !== undefined) {
      if (layerCartridgeSha256 === null) {
        meta.cartridgeSha256 = undefined;
      } else if (typeof layerCartridgeSha256 !== "string") {
        throw new Error("Watch descriptor cartridgeSha256 must be a 64-hex string");
      } else {
        const lowerSha = layerCartridgeSha256.toLowerCase();
        if (!SHA256_RE.test(lowerSha)) {
          throw new Error("Watch descriptor cartridgeSha256 must be 64 hex characters");
        }
        meta.cartridgeSha256 = lowerSha;
      }
    }

    const layerAutoMatchSystem = layer.autoMatchSystem;
    if (layerAutoMatchSystem !== undefined) {
      if (typeof layerAutoMatchSystem !== "boolean") {
        throw new Error("Watch descriptor autoMatchSystem must be a boolean");
      }
      meta.autoMatchSystem = layerAutoMatchSystem;
    }

    const layerMatchTier = layer.matchTier;
    if (layerMatchTier !== undefined) {
      if (typeof layerMatchTier !== "string" || !VALID_MATCH_TIERS.has(layerMatchTier)) {
        throw new Error(`Watch descriptor matchTier must be one of: ${WATCH_MATCH_TIERS.join(", ")}`);
      }
      meta.matchTier = layerMatchTier;
    }

    const layerTargetHz = layer.targetHz;
    if (layerTargetHz !== undefined) meta.targetHz = layerTargetHz;

    const layerParams = layer.params;
    if (layerParams !== undefined) {
      if (!isPlainObject(layerParams)) {
        throw new Error("Watch descriptor params must be a plain object");
      }
      mergedParams = { ...mergedParams, ...clonePlain(layerParams, 0, cloneBudget) };
    }

    const layerFields = layer.fields;
    if (layerFields !== undefined) {
      if (!isPlainObject(layerFields)) {
        throw new Error("Watch descriptor fields must be a plain object");
      }
      mergedFields = { ...mergedFields, ...clonePlain(layerFields, 0, cloneBudget) };
    }

    const layerBoards = layer.boards;
    if (layerBoards !== undefined) {
      if (!Array.isArray(layerBoards)) {
        throw new Error("Watch descriptor boards must be an array");
      }
      const clonedBoards = clonePlain(layerBoards, 0, cloneBudget);
      if (clonedBoards.length > 0) {
        mergedBoards = clonedBoards;
      }
    }

    const layerAppendBoards = layer.appendBoards;
    if (layerAppendBoards !== undefined) {
      if (!Array.isArray(layerAppendBoards)) {
        throw new Error("Watch descriptor appendBoards must be an array");
      }
      const clonedAppend = clonePlain(layerAppendBoards, 0, cloneBudget);
      if (clonedAppend.length > 0) {
        mergedBoards = [...mergedBoards, ...clonedAppend];
      }
    }

    const layerLifecycle = layer.lifecycle;
    if (layerLifecycle !== undefined) {
      if (!isPlainObject(layerLifecycle)) {
        throw new Error("Watch descriptor lifecycle must be a plain object");
      }
      mergedLifecycle = { ...mergedLifecycle, ...clonePlain(layerLifecycle, 0, cloneBudget) };
    }

    const layerInvariants = layer.invariants;
    if (layerInvariants !== undefined) {
      if (!Array.isArray(layerInvariants)) {
        throw new Error("Watch descriptor invariants must be an array");
      }
      const clonedInvariants = clonePlain(layerInvariants, 0, cloneBudget);
      if (clonedInvariants.length > 0) {
        mergedInvariants = [...mergedInvariants, ...clonedInvariants];
      }
    }

    const layerCombat = layer.combat;
    if (layerCombat !== undefined) {
      if (!isPlainObject(layerCombat)) {
        throw new Error("Watch descriptor combat must be a plain object");
      }
      mergedCombat = { ...(mergedCombat || {}), ...clonePlain(layerCombat, 0, cloneBudget) };
    }
  }

  const substBudget = { nodes: 0 };
  const resolvedCore = {
    schema: meta.schema === undefined ? VM_WATCH_SCHEMA : meta.schema,
    descriptorId: meta.descriptorId,
    ...(meta.label ? { label: meta.label } : {}),
    systemId: meta.systemId,
    ...(meta.systemIds ? { systemIds: meta.systemIds } : {}),
    ...(meta.cartridgeId ? { cartridgeId: meta.cartridgeId } : {}),
    ...(meta.cartridgeSha256 ? { cartridgeSha256: meta.cartridgeSha256 } : {}),
    ...(meta.autoMatchSystem ? { autoMatchSystem: true } : {}),
    ...(meta.targetHz !== undefined ? { targetHz: meta.targetHz } : {}),
    ...(Object.keys(mergedParams).length > 0 ? { params: mergedParams } : {}),
    fields: substituteParams(mergedFields, mergedParams, 0, substBudget),
    boards: substituteParams(mergedBoards, mergedParams, 0, substBudget),
    ...(Object.keys(mergedLifecycle).length > 0
      ? { lifecycle: substituteParams(mergedLifecycle, mergedParams, 0, substBudget) }
      : {}),
    ...(mergedInvariants.length > 0
      ? { invariants: substituteParams(mergedInvariants, mergedParams, 0, substBudget) }
      : {}),
    ...(mergedCombat ? { combat: substituteParams(mergedCombat, mergedParams, 0, substBudget) } : {}),
  };

  const valid = validateWatchDescriptor(resolvedCore, { allowParams: false });
  if (!valid.ok) {
    throw new Error(
      `Invalid resolved watch descriptor '${resolvedCore.descriptorId}': ${valid.errors.join("; ")}`,
    );
  }

  const descriptorSha256 = computeDescriptorSha256(resolvedCore);
  const frozen = deepFreezeValue({
    ...resolvedCore,
    ...(meta.matchTier ? { matchTier: meta.matchTier } : {}),
    descriptorSha256,
  });
  RESOLVED_DESCRIPTORS.add(frozen);
  return frozen;
}

/**
 * Find the best matching watch descriptor for `(systemId, cartridgeSha256, cartridgeId)`.
 * Precedence (strict):
 *   1. Exact `(systemId, cartridgeSha256)` cryptographic pin -> `matchTier: "exact-sha"`
 *   2. Exact `(systemId, cartridgeId)` (fail-closed on caller SHA mismatch) -> `matchTier: "cartridge-id"`
 *   3. System-wide `autoMatchSystem` engine-convention pattern -> `matchTier: "system-convention"` (or `"session-only"`)
 *   4. `null`
 */
export function findWatchDescriptor(params = {}, registry = DEFAULT_REGISTRY) {
  if (!params || typeof params !== "object") return null;
  const { systemId, cartridgeSha256, cartridgeId } = params;
  if (typeof systemId !== "string" || systemId.length === 0) return null;

  if (
    cartridgeSha256 !== undefined &&
    cartridgeSha256 !== null &&
    typeof cartridgeSha256 !== "string"
  ) {
    return null;
  }

  const hasCallerSha = typeof cartridgeSha256 === "string" && cartridgeSha256.trim().length > 0;
  const normalizedSha =
    hasCallerSha && SHA256_RE.test(cartridgeSha256.trim().toLowerCase())
      ? cartridgeSha256.trim().toLowerCase()
      : null;

  if (normalizedSha) {
    const bySha = registry.bySystemSha.get(`${systemId}:${normalizedSha}`);
    if (bySha) {
      const resolved = resolveWatchDescriptor(bySha, registry);
      const tier = resolved.matchTier === "session-only" ? "session-only" : "exact-sha";
      return annotateMatchTier(resolved, tier);
    }
  }

  if (typeof cartridgeId === "string" && cartridgeId.length > 0) {
    const byCart = registry.bySystemCartId.get(`${systemId}:${cartridgeId}`);
    if (byCart) {
      const resolved = resolveWatchDescriptor(byCart, registry);
      if (
        hasCallerSha &&
        resolved.cartridgeSha256 &&
        (!normalizedSha || resolved.cartridgeSha256.toLowerCase() !== normalizedSha)
      ) {
        return null;
      }
      const tier = resolved.matchTier === "session-only" ? "session-only" : "cartridge-id";
      return annotateMatchTier(resolved, tier);
    }
  }

  const autoPattern = registry.autoMatchBySystem.get(systemId);
  if (autoPattern) {
    const resolved = resolveWatchDescriptor(autoPattern, registry);
    const tier = resolved.matchTier === "session-only" ? "session-only" : "system-convention";
    return annotateMatchTier(resolved, tier);
  }

  return null;
}

/**
 * List summaries of all registered reusable watch pattern families.
 */
export function listWatchPatterns(registry = DEFAULT_REGISTRY) {
  const out = [];
  for (const p of registry.patterns.values()) {
    const resolved = resolveWatchDescriptor(p, registry);
    out.push(
      Object.freeze({
        descriptorId: resolved.descriptorId,
        label: resolved.label || resolved.descriptorId,
        systemId: resolved.systemId,
        systemIds: resolved.systemIds || [resolved.systemId],
        autoMatchSystem: Boolean(resolved.autoMatchSystem),
        boardIds: Object.freeze(resolved.boards.map((b) => b.boardId)),
        descriptorSha256: resolved.descriptorSha256,
      }),
    );
  }
  return Object.freeze(out);
}

/**
 * List summaries of all registered cartridge watch descriptors.
 */
export function listWatchDescriptors(registry = DEFAULT_REGISTRY) {
  const out = [];
  for (const d of registry.descriptors.values()) {
    const resolved = resolveWatchDescriptor(d, registry);
    out.push(
      Object.freeze({
        descriptorId: resolved.descriptorId,
        systemId: resolved.systemId,
        cartridgeId: resolved.cartridgeId || null,
        cartridgeSha256: resolved.cartridgeSha256 || null,
        boardIds: Object.freeze(resolved.boards.map((b) => b.boardId)),
        descriptorSha256: resolved.descriptorSha256,
      }),
    );
  }
  return Object.freeze(out);
}

/**
 * Create a stateful per-run watch evaluator (Contract #1).
 */
export function createWatchEvaluator(descriptorOrId, adapter, options = {}) {
  const registry = options.registry || DEFAULT_REGISTRY;
  const resolved = RESOLVED_DESCRIPTORS.has(descriptorOrId)
    ? descriptorOrId
    : resolveWatchDescriptor(descriptorOrId, registry);

  const allowSnapshotFallback = options.allowSnapshotFallback !== false;
  const descHz =
    resolved.targetHz ??
    (typeof adapter?.describe === "function" ? adapter.describe()?.display?.refreshHz : null);
  const targetHz = typeof descHz === "number" && Number.isFinite(descHz) && descHz > 0 ? descHz : 60;

  let canonicalBoardId = null;
  if (typeof adapter?.getCanonicalBoardId === "function") {
    const rawCart =
      typeof options.cartSlug === "string" && options.cartSlug.trim()
        ? options.cartSlug.trim()
        : typeof resolved.cartridgeId === "string" && resolved.cartridgeId.trim()
          ? resolved.cartridgeId.trim()
          : null;
    if (rawCart) {
      const slashIdx = rawCart.lastIndexOf("/");
      const slug = slashIdx >= 0 ? rawCart.slice(slashIdx + 1) : rawCart;
      if (/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug)) {
        try {
          const resolvedBoard = adapter.getCanonicalBoardId(slug);
          if (
            typeof resolvedBoard === "string" &&
            resolvedBoard.length > 0 &&
            resolvedBoard.length <= 64 &&
            CANONICAL_BOARD_ID_RE.test(resolvedBoard) &&
            BOARD_ID_RE.test(resolvedBoard)
          ) {
            canonicalBoardId = resolvedBoard;
          }
        } catch {
          canonicalBoardId = null;
        }
      }
    }
  }

  let replayMetadata = null;
  if (typeof adapter?.getReplayMetadata === "function") {
    try {
      const meta = adapter.getReplayMetadata();
      if (isPlainObject(meta)) {
        replayMetadata = deepFreezeValue(clonePlain(meta));
      }
    } catch {
      replayMetadata = null;
    }
  }

  const lifecycle = resolved.lifecycle || {};
  const invariants = resolved.invariants || [];
  const fieldEntries = Object.entries(resolved.fields || {});

  let started = lifecycle.startWhen === undefined;
  let startFrame = started ? 0 : null;
  let terminal = false;
  let terminalFrame = null;
  let totalFrames = 0;
  let lastFrameIndex = 0;
  let valid = true;
  const invariantViolations = [];

  let prevFields = null;
  let lastFields = {};
  let lastBoards = [];
  let lastCombat = null;

  const levels = [];
  let activeLevelIdx = -1;
  let activeLevelKey = null;

  const splitsMs = [];
  let lastLapKey = null;
  let lapStartFrame = 0;
  let bestLapMs = null;
  let lapsCompleted = 0;

  function addViolation(msg) {
    valid = false;
    if (invariantViolations.length < MAX_VIOLATIONS) {
      invariantViolations.push(msg);
    }
  }

  function safeElapsedMs(framesDelta, hz) {
    const raw = Math.round((Math.max(0, framesDelta) * 1000) / hz);
    return Number.isFinite(raw) ? Math.min(Number.MAX_SAFE_INTEGER, Math.max(0, raw)) : Number.MAX_SAFE_INTEGER;
  }

  function buildRuntimeRegs(frameIndex) {
    const elapsedFrames = startFrame !== null ? Math.max(0, frameIndex - startFrame) : frameIndex;
    return {
      __bestLapMs: bestLapMs,
      __lapsCompleted: lapsCompleted,
      __elapsedMs: safeElapsedMs(elapsedFrames, targetHz),
      __frameCount: frameIndex,
      __targetHz: targetHz,
    };
  }

  function evaluateOutputs(frameIndex, ctx) {
    const boardsOut = [];
    for (const bSpec of resolved.boards) {
      const val = evaluateWatchExpr(bSpec.value, ctx);
      const numericVal = typeof val === "number" && Number.isFinite(val) ? val : null;
      const eligCond =
        bSpec.eligibleWhen !== undefined ? Boolean(evaluateWatchExpr(bSpec.eligibleWhen, ctx)) : true;
      const eligible = valid && eligCond && numericVal !== null;

      const tieBreakers = [];
      if (Array.isArray(bSpec.tieBreakers)) {
        for (const tb of bSpec.tieBreakers) {
          const tv = evaluateWatchExpr(tb.value, ctx);
          tieBreakers.push({
            metric: tb.metric,
            sort: tb.sort,
            value: typeof tv === "number" && Number.isFinite(tv) ? tv : null,
          });
        }
      }

      const metrics = {};
      if (isPlainObject(bSpec.metrics)) {
        for (const [mk, mv] of Object.entries(bSpec.metrics)) {
          metrics[mk] = evaluateWatchExpr(mv, ctx);
        }
      }
      if (splitsMs.length > 0 && (bSpec.kind === "time_trial" || bSpec.kind === "lap_time")) {
        metrics.splitsMs = splitsMs.slice();
      }

      boardsOut.push({
        boardId: bSpec.boardId,
        label: bSpec.label || bSpec.boardId,
        kind: bSpec.kind || "score",
        metric: bSpec.metric || "points",
        sort: bSpec.sort,
        value: numericVal,
        eligible,
        tieBreakers,
        metrics,
      });
    }

    let combatOut = null;
    if (isPlainObject(resolved.combat)) {
      const readInt = (e) => {
        const v = e !== undefined ? toFiniteNumber(evaluateWatchExpr(e, ctx)) : 0;
        return v !== null && Number.isFinite(v) && v >= 0
          ? Math.min(Number.MAX_SAFE_INTEGER, Math.trunc(v))
          : 0;
      };
      const wins = readInt(resolved.combat.wins);
      const losses = readInt(resolved.combat.losses);
      const draws = readInt(resolved.combat.draws);
      const kills = readInt(resolved.combat.kills);
      const deaths = readInt(resolved.combat.deaths);
      const assists = readInt(resolved.combat.assists);
      const rawKda = Math.round(((kills + assists) / Math.max(1, deaths)) * 1000) / 1000;
      const kda = Number.isFinite(rawKda) ? rawKda : 0;
      combatOut = { wins, losses, draws, kills, deaths, assists, kda };
    }

    lastBoards = boardsOut;
    lastCombat = combatOut;
  }

  function sample(frameIndex = totalFrames, extra = {}) {
    const fIdx = Number.isSafeInteger(frameIndex) && frameIndex >= 0 ? frameIndex : totalFrames;
    lastFrameIndex = fIdx;
    totalFrames = Math.max(totalFrames, fIdx);

    const cache = {};
    const dbg = getCachedDebugState(adapter, cache);
    const registers = (dbg && isPlainObject(dbg.registers) ? dbg.registers : {}) || {};
    const flags = (dbg && isPlainObject(dbg.flags) ? dbg.flags : {}) || {};
    const curFields = {};
    const fieldErrors = [];

    const ctx = {
      adapter,
      fields: curFields,
      prevFields: prevFields || {},
      registers,
      flags,
      runtimeRegs: buildRuntimeRegs(fIdx),
      frameCount: fIdx,
      targetHz,
      allowSnapshotFallback,
      _cache: cache,
      ...extra,
    };

    // Pass 1: domain fields
    for (const [fname, fspec] of fieldEntries) {
      if (fspec.expr !== undefined && !fspec.domain) continue;
      const res = inspectVmDomain(adapter, fspec, ctx);
      if (res.ok) {
        curFields[fname] = res.value;
      } else {
        curFields[fname] = Object.hasOwn(fspec, "default") ? fspec.default : null;
        if (!fspec.optional) {
          fieldErrors.push({ fname, reason: res.reason });
        }
      }
    }

    // Pass 2: derived expression fields
    for (const [fname, fspec] of fieldEntries) {
      if (!(fspec.expr !== undefined && !fspec.domain)) continue;
      const res = inspectVmDomain(adapter, fspec, ctx);
      curFields[fname] =
        res.ok && isJsonScalar(res.value)
          ? res.value
          : Object.hasOwn(fspec, "default")
            ? fspec.default
            : null;
    }

    // Lifecycle startWhen
    let justStarted = false;
    if (!started && lifecycle.startWhen !== undefined) {
      if (evaluateWatchExpr(lifecycle.startWhen, ctx)) {
        started = true;
        startFrame = fIdx;
        lapStartFrame = fIdx;
        justStarted = true;
        ctx.runtimeRegs = buildRuntimeRegs(fIdx);
      }
    }

    // Lifecycle resetWhen
    let resetThisTick = false;
    if (started && !justStarted && lifecycle.resetWhen !== undefined) {
      if (evaluateWatchExpr(lifecycle.resetWhen, ctx)) {
        resetThisTick = true;
        prevFields = { ...curFields };
        lapStartFrame = fIdx;
        lastLapKey = null;
      }
    }

    // Fail-closed field read errors & invariants on ALL active ticks (including
    // justStarted and resetWhen). Only cross-tick transition checks (monotonic,
    // deltaMax) are suppressed across a start or reset boundary.
    if (started) {
      for (const fe of fieldErrors) {
        if (
          fe.reason === "invalid_bcd_nibble" ||
          fe.reason === "invalid_bcd_digit" ||
          fe.reason === "non_finite_float"
        ) {
          addViolation(`field_invalid:${fe.fname}:${fe.reason}`);
        }
      }

      const checkTransitions = !justStarted && !resetThisTick;
      for (const inv of invariants) {
        const curVal = toFiniteNumber(curFields[inv.ref]);
        if (curVal === null) {
          addViolation(`field_invalid:${inv.ref}:null`);
          continue;
        }
        if (inv.kind === "range") {
          if (
            (typeof inv.min === "number" && curVal < inv.min) ||
            (typeof inv.max === "number" && curVal > inv.max)
          ) {
            addViolation(`range:${inv.ref}:${curVal}`);
          }
        } else if (checkTransitions && prevFields && Object.hasOwn(prevFields, inv.ref)) {
          const prevVal = toFiniteNumber(prevFields[inv.ref]);
          if (prevVal !== null) {
            if (inv.kind === "monotonic") {
              if (inv.direction === "non_decreasing" && curVal < prevVal) {
                addViolation(`monotonic:${inv.ref}:${prevVal}->${curVal}`);
              } else if (inv.direction === "non_increasing" && curVal > prevVal) {
                addViolation(`monotonic:${inv.ref}:${prevVal}->${curVal}`);
              } else if (inv.direction === "strictly_increasing" && curVal <= prevVal) {
                addViolation(`monotonic:${inv.ref}:${prevVal}->${curVal}`);
              }
            } else if (inv.kind === "deltaMax") {
              const delta = inv.abs !== false ? Math.abs(curVal - prevVal) : curVal - prevVal;
              if (typeof inv.maxDelta === "number" && delta > inv.maxDelta) {
                addViolation(`deltaMax:${inv.ref}:${delta}>${inv.maxDelta}`);
              }
            }
          }
        }
      }
    }

    // Level & lap progression while started
    if (started) {
      const primaryScore =
        resolved.boards.length > 0
          ? toFiniteNumber(evaluateWatchExpr(resolved.boards[0].value, ctx)) ?? 0
          : 0;

      if (lifecycle.levelKey !== undefined) {
        const rawLvl = evaluateWatchExpr(lifecycle.levelKey, ctx);
        if (rawLvl !== null && rawLvl !== undefined) {
          const lvlStr = String(rawLvl);
          if (activeLevelKey === null) {
            activeLevelKey = lvlStr;
            if (levels.length < MAX_LEVEL_RECORDS) {
              levels.push({
                levelId: lvlStr,
                enteredFrame: fIdx,
                completedFrame: null,
                elapsedMs: 0,
                _startScore: primaryScore,
                scoreDelta: 0,
                bestLapMs: null,
              });
              activeLevelIdx = levels.length - 1;
            }
          } else if (lvlStr !== activeLevelKey) {
            if (activeLevelIdx >= 0 && activeLevelIdx < levels.length) {
              const prevLvl = levels[activeLevelIdx];
              prevLvl.completedFrame = fIdx;
              prevLvl.elapsedMs = safeElapsedMs(fIdx - prevLvl.enteredFrame, targetHz);
              const rawDelta = primaryScore - prevLvl._startScore;
              prevLvl.scoreDelta = Number.isFinite(rawDelta) ? rawDelta : 0;
            }
            activeLevelKey = lvlStr;
            if (levels.length < MAX_LEVEL_RECORDS) {
              levels.push({
                levelId: lvlStr,
                enteredFrame: fIdx,
                completedFrame: null,
                elapsedMs: 0,
                _startScore: primaryScore,
                scoreDelta: 0,
                bestLapMs: null,
              });
              activeLevelIdx = levels.length - 1;
            }
          } else if (activeLevelIdx >= 0 && activeLevelIdx < levels.length) {
            const curLvl = levels[activeLevelIdx];
            curLvl.elapsedMs = safeElapsedMs(fIdx - curLvl.enteredFrame, targetHz);
            const rawDelta = primaryScore - curLvl._startScore;
            curLvl.scoreDelta = Number.isFinite(rawDelta) ? rawDelta : 0;
          }
        }
      }

      if (lifecycle.lapKey !== undefined) {
        const rawLap = toFiniteNumber(evaluateWatchExpr(lifecycle.lapKey, ctx));
        if (rawLap !== null) {
          if (lastLapKey === null) {
            lastLapKey = rawLap;
            lapStartFrame = fIdx;
          } else if (rawLap > lastLapKey) {
            const lapMs = safeElapsedMs(fIdx - lapStartFrame, targetHz);
            if (splitsMs.length < MAX_LAP_SPLITS) {
              splitsMs.push(lapMs);
            }
            lapsCompleted += 1;
            if (bestLapMs === null || lapMs < bestLapMs) {
              bestLapMs = lapMs;
            }
            if (activeLevelIdx >= 0 && activeLevelIdx < levels.length) {
              const curLvl = levels[activeLevelIdx];
              if (curLvl.bestLapMs === null || lapMs < curLvl.bestLapMs) {
                curLvl.bestLapMs = lapMs;
              }
            }
            lastLapKey = rawLap;
            lapStartFrame = fIdx;
          }
        }
      }

      if (!terminal && lifecycle.terminalWhen !== undefined) {
        if (evaluateWatchExpr(lifecycle.terminalWhen, ctx)) {
          terminal = true;
          terminalFrame = fIdx;
        }
      }
    }

    ctx.runtimeRegs = buildRuntimeRegs(fIdx);
    evaluateOutputs(fIdx, ctx);

    lastFields = curFields;
    if (started) {
      prevFields = { ...curFields };
    }
    return getLiveHud();
  }

  function getLiveHud() {
    const primaryBoard = lastBoards.length > 0 ? lastBoards[0] : null;
    const currentLevel = activeLevelIdx >= 0 && activeLevelIdx < levels.length
      ? levels[activeLevelIdx].levelId
      : null;
    return deepFreezeValue({
      descriptorId: resolved.descriptorId,
      ...(canonicalBoardId ? { canonicalBoardId } : {}),
      valid,
      terminal,
      started,
      frameIndex: lastFrameIndex,
      primaryBoard,
      boards: lastBoards,
      currentLevel,
      combat: lastCombat,
      fields: { ...lastFields },
      violationsCount: invariantViolations.length,
    });
  }

  function finalize() {
    const cleanLevels = levels.map((lvl) => ({
      levelId: lvl.levelId,
      enteredFrame: lvl.enteredFrame,
      completedFrame: lvl.completedFrame,
      elapsedMs: lvl.elapsedMs,
      scoreDelta: lvl.scoreDelta,
      ...(lvl.bestLapMs !== null ? { bestLapMs: lvl.bestLapMs } : {}),
    }));
    return deepFreezeValue({
      descriptorId: resolved.descriptorId,
      descriptorSha256: resolved.descriptorSha256,
      systemId: resolved.systemId,
      ...(canonicalBoardId ? { canonicalBoardId } : {}),
      ...(replayMetadata ? { replayMetadata } : {}),
      valid,
      invariantViolations: invariantViolations.slice(),
      terminal,
      started,
      totalFrames,
      ...(terminalFrame !== null ? { terminalFrame } : {}),
      boards: lastBoards,
      levels: cleanLevels,
      combat: lastCombat,
      fields: { ...lastFields },
    });
  }

  function exportState() {
    return {
      descriptorSha256: resolved.descriptorSha256,
      started,
      startFrame,
      terminal,
      terminalFrame,
      totalFrames,
      lastFrameIndex,
      valid,
      invariantViolations: invariantViolations.slice(),
      prevFields: prevFields === null ? null : { ...prevFields },
      lastFields: { ...lastFields },
      lastBoards: clonePlain(lastBoards),
      lastCombat: lastCombat === null ? null : clonePlain(lastCombat),
      levels: levels.map((lvl) => ({ ...lvl })),
      activeLevelIdx,
      activeLevelKey,
      splitsMs: splitsMs.slice(),
      lastLapKey,
      lapStartFrame,
      bestLapMs,
      lapsCompleted,
    };
  }

  function importState(snap) {
    if (!isPlainObject(snap)) {
      throw new Error("watch evaluator state snapshot must be a plain object");
    }
    assertNoForbiddenOrSymbolKeys(snap, "watch evaluator state snapshot");
    const nextDescriptorSha256 = snap.descriptorSha256;
    if (nextDescriptorSha256 !== resolved.descriptorSha256) {
      throw new Error("watch evaluator state snapshot descriptorSha256 mismatch");
    }

    const cloneBudget = { nodes: 0 };
    const isNonNegSafeInt = (v) => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;

    const requireBool = (name) => {
      const v = snap[name];
      if (typeof v !== "boolean") {
        throw new Error(`watch evaluator snapshot field '${name}' must be a boolean`);
      }
      return v;
    };
    const requireNonNegSafeInt = (name) => {
      const v = snap[name];
      if (typeof v !== "number" || !Number.isSafeInteger(v) || v < 0) {
        throw new Error(`watch evaluator snapshot field '${name}' must be a non-negative safe integer`);
      }
      return v;
    };
    const requireNullableNonNegSafeInt = (name) => {
      const v = snap[name];
      if (v === null) return null;
      if (typeof v !== "number" || !Number.isSafeInteger(v) || v < 0) {
        throw new Error(`watch evaluator snapshot field '${name}' must be null or a non-negative safe integer`);
      }
      return v;
    };

    const nextStarted = requireBool("started");
    const nextStartFrame = requireNullableNonNegSafeInt("startFrame");
    const nextTerminal = requireBool("terminal");
    const nextTerminalFrame = requireNullableNonNegSafeInt("terminalFrame");
    const nextTotalFrames = requireNonNegSafeInt("totalFrames");
    const nextLastFrameIndex = requireNonNegSafeInt("lastFrameIndex");
    const nextValid = requireBool("valid");

    const rawViolations = snap.invariantViolations;
    if (!Array.isArray(rawViolations)) {
      throw new Error(
        `watch evaluator snapshot field 'invariantViolations' must be an array of at most ${MAX_VIOLATIONS} strings`,
      );
    }
    const violationsLen = rawViolations.length;
    if (
      typeof violationsLen !== "number" ||
      !Number.isSafeInteger(violationsLen) ||
      violationsLen < 0 ||
      violationsLen > MAX_VIOLATIONS
    ) {
      throw new Error(
        `watch evaluator snapshot field 'invariantViolations' must be an array of at most ${MAX_VIOLATIONS} strings`,
      );
    }
    assertNoForbiddenOrSymbolKeys(rawViolations, "watch evaluator snapshot 'invariantViolations'");
    const nextViolations = [];
    for (let i = 0; i < violationsLen; i++) {
      if (!Object.hasOwn(rawViolations, i)) {
        throw new Error(`watch evaluator snapshot 'invariantViolations[${i}]' must be a string`);
      }
      const entry = rawViolations[i];
      if (typeof entry !== "string") {
        throw new Error(`watch evaluator snapshot 'invariantViolations[${i}]' must be a string`);
      }
      nextViolations.push(entry);
    }

    const rawPrevFields = snap.prevFields;
    let nextPrevFields = null;
    if (rawPrevFields !== null) {
      nextPrevFields = cloneScalarRecord(rawPrevFields, "prevFields", cloneBudget);
    }

    const rawLastFields = snap.lastFields;
    const nextLastFields = cloneScalarRecord(rawLastFields, "lastFields", cloneBudget);

    const rawLastBoards = snap.lastBoards;
    const maxLastBoards = Math.max(resolved.boards.length, 64);
    if (!Array.isArray(rawLastBoards)) {
      throw new Error(
        `watch evaluator snapshot field 'lastBoards' must be an array of at most ${maxLastBoards} plain objects`,
      );
    }
    const boardsLen = rawLastBoards.length;
    if (
      typeof boardsLen !== "number" ||
      !Number.isSafeInteger(boardsLen) ||
      boardsLen < 0 ||
      boardsLen > maxLastBoards
    ) {
      throw new Error(
        `watch evaluator snapshot field 'lastBoards' must be an array of at most ${maxLastBoards} plain objects`,
      );
    }
    assertNoForbiddenOrSymbolKeys(rawLastBoards, "watch evaluator snapshot 'lastBoards'");
    const nextLastBoards = [];
    for (let i = 0; i < boardsLen; i++) {
      if (!Object.hasOwn(rawLastBoards, i)) {
        throw new Error(`watch evaluator snapshot 'lastBoards[${i}]' must be a plain object`);
      }
      const boardObj = rawLastBoards[i];
      if (!isPlainObject(boardObj)) {
        throw new Error(`watch evaluator snapshot 'lastBoards[${i}]' must be a plain object`);
      }
      nextLastBoards.push(clonePlainStrict(boardObj, 0, cloneBudget));
    }

    const rawLastCombat = snap.lastCombat;
    let nextLastCombat = null;
    if (rawLastCombat !== null) {
      if (!isPlainObject(rawLastCombat)) {
        throw new Error("watch evaluator snapshot field 'lastCombat' must be null or a plain object");
      }
      const lc = clonePlainStrict(rawLastCombat, 0, cloneBudget);
      const combatKeys = Object.keys(lc);
      for (let i = 0; i < combatKeys.length; i++) {
        if (!ALLOWED_COMBAT_KEYS.has(combatKeys[i])) {
          throw new Error(`watch evaluator snapshot 'lastCombat.${combatKeys[i]}' is not an allowed combat field`);
        }
      }
      for (const ck of ["wins", "losses", "draws", "kills", "deaths", "assists"]) {
        if (!isNonNegSafeInt(lc[ck])) {
          throw new Error(`watch evaluator snapshot 'lastCombat.${ck}' must be a non-negative safe integer`);
        }
      }
      if (typeof lc.kda !== "number" || !Number.isFinite(lc.kda) || lc.kda < 0) {
        throw new Error("watch evaluator snapshot 'lastCombat.kda' must be a non-negative finite number");
      }
      nextLastCombat = {
        wins: lc.wins,
        losses: lc.losses,
        draws: lc.draws,
        kills: lc.kills,
        deaths: lc.deaths,
        assists: lc.assists,
        kda: lc.kda,
      };
    }

    const rawLevels = snap.levels;
    if (!Array.isArray(rawLevels)) {
      throw new Error(
        `watch evaluator snapshot field 'levels' must be an array of at most ${MAX_LEVEL_RECORDS} plain objects`,
      );
    }
    const levelsLen = rawLevels.length;
    if (
      typeof levelsLen !== "number" ||
      !Number.isSafeInteger(levelsLen) ||
      levelsLen < 0 ||
      levelsLen > MAX_LEVEL_RECORDS
    ) {
      throw new Error(
        `watch evaluator snapshot field 'levels' must be an array of at most ${MAX_LEVEL_RECORDS} plain objects`,
      );
    }
    assertNoForbiddenOrSymbolKeys(rawLevels, "watch evaluator snapshot 'levels'");
    const nextLevels = [];
    for (let i = 0; i < levelsLen; i++) {
      if (!Object.hasOwn(rawLevels, i)) {
        throw new Error(`watch evaluator snapshot 'levels[${i}]' must be a plain object`);
      }
      const levelObj = rawLevels[i];
      if (!isPlainObject(levelObj)) {
        throw new Error(`watch evaluator snapshot 'levels[${i}]' must be a plain object`);
      }
      const lv = clonePlainStrict(levelObj, 0, cloneBudget);
      if (typeof lv.levelId !== "string") {
        throw new Error(`watch evaluator snapshot 'levels[${i}].levelId' must be a string`);
      }
      if (!isNonNegSafeInt(lv.enteredFrame)) {
        throw new Error(`watch evaluator snapshot 'levels[${i}].enteredFrame' must be a non-negative safe integer`);
      }
      if (lv.completedFrame !== null && !isNonNegSafeInt(lv.completedFrame)) {
        throw new Error(
          `watch evaluator snapshot 'levels[${i}].completedFrame' must be null or a non-negative safe integer`,
        );
      }
      if (typeof lv.elapsedMs !== "number" || !Number.isFinite(lv.elapsedMs) || lv.elapsedMs < 0) {
        throw new Error(`watch evaluator snapshot 'levels[${i}].elapsedMs' must be a non-negative finite number`);
      }
      if (typeof lv._startScore !== "number" || !Number.isFinite(lv._startScore)) {
        throw new Error(`watch evaluator snapshot 'levels[${i}]._startScore' must be a finite number`);
      }
      if (typeof lv.scoreDelta !== "number" || !Number.isFinite(lv.scoreDelta)) {
        throw new Error(`watch evaluator snapshot 'levels[${i}].scoreDelta' must be a finite number`);
      }
      if (
        lv.bestLapMs !== null &&
        (typeof lv.bestLapMs !== "number" || !Number.isFinite(lv.bestLapMs) || lv.bestLapMs < 0)
      ) {
        throw new Error(
          `watch evaluator snapshot 'levels[${i}].bestLapMs' must be null or a non-negative finite number`,
        );
      }
      nextLevels.push({
        levelId: lv.levelId,
        enteredFrame: lv.enteredFrame,
        completedFrame: lv.completedFrame,
        elapsedMs: lv.elapsedMs,
        _startScore: lv._startScore,
        scoreDelta: lv.scoreDelta,
        bestLapMs: lv.bestLapMs,
      });
    }

    const nextActiveLevelIdx = snap.activeLevelIdx;
    if (
      typeof nextActiveLevelIdx !== "number" ||
      !Number.isSafeInteger(nextActiveLevelIdx) ||
      nextActiveLevelIdx < -1 ||
      nextActiveLevelIdx >= nextLevels.length
    ) {
      throw new Error("watch evaluator snapshot field 'activeLevelIdx' out of range");
    }

    const nextActiveLevelKey = snap.activeLevelKey;
    if (nextActiveLevelKey !== null && typeof nextActiveLevelKey !== "string") {
      throw new Error("watch evaluator snapshot field 'activeLevelKey' must be null or a string");
    }

    const rawSplitsMs = snap.splitsMs;
    if (!Array.isArray(rawSplitsMs)) {
      throw new Error(
        `watch evaluator snapshot field 'splitsMs' must be an array of at most ${MAX_LAP_SPLITS} non-negative finite numbers`,
      );
    }
    const splitsLen = rawSplitsMs.length;
    if (
      typeof splitsLen !== "number" ||
      !Number.isSafeInteger(splitsLen) ||
      splitsLen < 0 ||
      splitsLen > MAX_LAP_SPLITS
    ) {
      throw new Error(
        `watch evaluator snapshot field 'splitsMs' must be an array of at most ${MAX_LAP_SPLITS} non-negative finite numbers`,
      );
    }
    assertNoForbiddenOrSymbolKeys(rawSplitsMs, "watch evaluator snapshot 'splitsMs'");
    const nextSplitsMs = [];
    for (let i = 0; i < splitsLen; i++) {
      if (!Object.hasOwn(rawSplitsMs, i)) {
        throw new Error(`watch evaluator snapshot 'splitsMs[${i}]' must be a non-negative finite number`);
      }
      const sv = rawSplitsMs[i];
      if (typeof sv !== "number" || !Number.isFinite(sv) || sv < 0) {
        throw new Error(`watch evaluator snapshot 'splitsMs[${i}]' must be a non-negative finite number`);
      }
      nextSplitsMs.push(sv);
    }

    const nextLastLapKey = snap.lastLapKey;
    if (
      nextLastLapKey !== null &&
      typeof nextLastLapKey !== "string" &&
      !(typeof nextLastLapKey === "number" && Number.isFinite(nextLastLapKey))
    ) {
      throw new Error(
        "watch evaluator snapshot field 'lastLapKey' must be null, a finite number, or a string",
      );
    }

    const nextLapStartFrame = requireNonNegSafeInt("lapStartFrame");
    const nextBestLapMs = requireNullableNonNegSafeInt("bestLapMs");
    const nextLapsCompleted = requireNonNegSafeInt("lapsCompleted");

    // Atomic commit: all 20 fields are validated and deep-cloned before any mutation.
    started = nextStarted;
    startFrame = nextStartFrame;
    terminal = nextTerminal;
    terminalFrame = nextTerminalFrame;
    totalFrames = nextTotalFrames;
    lastFrameIndex = nextLastFrameIndex;
    valid = nextValid;
    invariantViolations.length = 0;
    for (let i = 0; i < nextViolations.length; i++) {
      invariantViolations.push(nextViolations[i]);
    }
    prevFields = nextPrevFields;
    lastFields = nextLastFields;
    lastBoards = nextLastBoards;
    lastCombat = nextLastCombat;
    levels.length = 0;
    for (let i = 0; i < nextLevels.length; i++) {
      levels.push(nextLevels[i]);
    }
    activeLevelIdx = nextActiveLevelIdx;
    activeLevelKey = nextActiveLevelKey;
    splitsMs.length = 0;
    for (let i = 0; i < nextSplitsMs.length; i++) {
      splitsMs.push(nextSplitsMs[i]);
    }
    lastLapKey = nextLastLapKey;
    lapStartFrame = nextLapStartFrame;
    bestLapMs = nextBestLapMs;
    lapsCompleted = nextLapsCompleted;
  }

  return Object.freeze({
    descriptor: resolved,
    canonicalBoardId,
    replayMetadata,
    sample,
    finalize,
    getLiveHud,
    exportState,
    importState,
  });
}
