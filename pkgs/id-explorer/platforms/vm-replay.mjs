/**
 * Option 2: Universal Per-VM Deterministic Input-Log Recording, Adaptive
 * Size-Tiered Periodic State Snapshots/Keyframes, Timeline Seeking, Headless
 * Verification, and `id.run/v1` Wire Interop (`id.vm-replay/v1`, Contract #2).
 *
 * Portable pure ESM (Node 22, Browser, Cloudflare Workers `workerd` — ZERO
 * `node:*` imports, ZERO `eval`, ZERO ambient randomness).
 *
 * Exports (Contract #2):
 *   - `createRecordedAdapter(adapter, opts)` — transparent Contract #3 wrapper
 *     exposing `.getReplayRecording()`, `.exportReplayJson()`,
 *     `.listCheckpoints()`, `.seekToFrame(frameIndex)`, `.getLiveWatchHud()`,
 *     `.getTelemetryEvents()`, plus `.stopRecording()`, `.getRecordingPreview()`,
 *     `.getLiveHud()`, `.getKeyframeStats()`, `.unwrap()`.
 *   - `replayVmRecording(opts)` — deterministic headless verifier checking
 *     periodic checkpoints, final state & framebuffer hashes, Option 1 watch
 *     descriptors, and Option 3 telemetry events.
 *   - `encodeVmReplayToRunFrames(recording, opts)` -> `{ header, frames }`
 *     strictly conforming to `id.run/v1` (`src/runs.mjs` & `live-session.mjs`).
 *   - `decodeRunFramesToVmReplay(header, frames)` -> deep-frozen `VmReplayV1`.
 *   - `validateVmReplayRecording(recording, opts)` — single-read TOCTOU-safe
 *     fail-closed validator.
 *   - `computeRecordingSha256(recording)` — canonical SHA-256 digest.
 */

import { sha256Hex } from "./sha256.mjs";
import {
  canonicalWatchJson,
  createWatchEvaluator,
  findWatchDescriptor,
  resolveWatchDescriptor,
} from "./vm-watch.mjs";
import { collectAdapterTelemetryEvents } from "./vm-telemetry.mjs";

export const VM_REPLAY_SCHEMA = "id.vm-replay/v1";
export const RUN_FORMAT = "id.run/v1";
export const RUN_FRAMES_CODEC_VERSION = 1;
export const VM_REPLAY_DEFAULT_MAX_FRAMES = 60 * 60 * 5; // 18,000 frames (~5 min @ 60Hz)
export const VM_REPLAY_MAX_FRAMES_CAP = 60 * 60 * 60; // 216,000 frames (1 hr @ 60Hz)
export const VM_REPLAY_MAX_EVENTS = 100_000;
export const VM_REPLAY_MAX_CHECKPOINTS = 4_096;
export const VM_REPLAY_MAX_KEYFRAMES = 256;
export const VM_REPLAY_MAX_TEXT_LEN = 256;
export const VM_REPLAY_MAX_STEPS_PER_FRAME = 10_000;
export const VM_REPLAY_MAX_TOTAL_STEPS = 100_000;
export const RUN_MAX_FRAMES = 32_768;

export const SNAPSHOT_TIERS = Object.freeze({
  S: Object.freeze({ tier: "S", maxBytes: 131_072, defaultInterval: 60, defaultMaxKeyframes: 60 }),
  M: Object.freeze({ tier: "M", maxBytes: 1_048_576, defaultInterval: 300, defaultMaxKeyframes: 24 }),
  L: Object.freeze({ tier: "L", maxBytes: Infinity, defaultInterval: 600, defaultMaxKeyframes: 8 }),
});

const SHA256_RE = /^[0-9a-f]{64}$/;
const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const APP_ID_RE = /^[a-z0-9][a-z0-9_-]{0,79}$/;
const MODE_ROOT_RE = /^[a-z0-9_-]{1,32}$/;
const RUN_ID_RE = /^[a-zA-Z0-9_-]{8,128}$/;
const BOARD_ID_RE = /^[a-z0-9][a-z0-9_.:-]{0,63}$/;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const HEADER_ALLOWED_KEYS = new Set([
  "format",
  "runId",
  "appId",
  "appVersion",
  "buildSha256",
  "modeRoot",
  "worldId",
  "cabinetId",
  "instanceId",
  "seed",
  "settings",
  "settingsHash",
  "startedAt",
  "participants",
  "offline",
  "consent",
]);
const CONSENT_ALLOWED_KEYS = new Set(["privateArchive", "publicGraph", "replicate"]);
const FRAME_ALLOWED_KEYS = new Set([
  "seq",
  "kind",
  "mode",
  "dtMs",
  "nowMs",
  "seat",
  "playerId",
  "offline",
  "payload",
  "stateHash",
  "snapshot",
]);
const VALID_EVENT_KINDS = new Set(["keyDown", "keyUp", "setInput", "inputDelta", "sendText", "step", "tickTimer", "pause", "resume"]);
const CHIP8_FAMILY_SYSTEMS = Object.freeze(new Set(["chip8", "superchip", "xochip"]));
const TURN_BASED_SEND_TEXT_SYSTEMS = Object.freeze(
  new Set(["zmachine", "zmachine-v3-v5-v8", "glulx", "glulx-v3"]),
);
const CHIP8_SEND_TEXT_KIND_FIRST_RE =
  /^[ \t\r\n]*\{[ \t\r\n]*"kind"[ \t\r\n]*:[ \t\r\n]*"(KeyDown|KeyUp)"[ \t\r\n]*,[ \t\r\n]*"key"[ \t\r\n]*:[ \t\r\n]*(?:(1[0-5]|[0-9])|"([0-9a-fA-F])")[ \t\r\n]*\}[ \t\r\n]*$/;
const CHIP8_SEND_TEXT_KEY_FIRST_RE =
  /^[ \t\r\n]*\{[ \t\r\n]*"key"[ \t\r\n]*:[ \t\r\n]*(?:(1[0-5]|[0-9])|"([0-9a-fA-F])")[ \t\r\n]*,[ \t\r\n]*"kind"[ \t\r\n]*:[ \t\r\n]*"(KeyDown|KeyUp)"[ \t\r\n]*\}[ \t\r\n]*$/;
const NON_INSTRUCTION_STEP_SYSTEMS = Object.freeze(
  new Set([
    "zzt",
    "tic80",
    "pico8",
    "liko12",
    "pyxel",
    "lowres-nx",
    "makecode-arcade",
    "zmachine",
    "glulx",
    "wasm4",
    "microw8",
  ]),
);
const TIER_L_SYSTEMS = new Set(["dos", "vircon32", "psx", "n64"]);
const TIER_S_SYSTEMS = new Set([
  "zmachine",
  "glulx",
  "zzt",
  "makecode-arcade",
  "pyxel",
  "lowres-nx",
  "liko12",
  "wasm4",
  "pico8",
]);
const POOL_EXCLUDED_IDS = new Set([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);

function isChip8System(systemId) {
  return CHIP8_FAMILY_SYSTEMS.has(systemId);
}

/**
 * Strictly validate CHIP-8-family (`chip8`, `superchip`, `xochip`) `sendText`
 * commands against a duplicate-key-free, escape-free flat 2-member JSON grammar:
 * ONLY pure keypad input (`{"kind":"KeyDown"|"KeyUp","key":0..15|"0".."f"}` in
 * either member order, RFC 8259 whitespace only). Rejects duplicate JSON keys,
 * unicode escapes, non-canonical numeric/string lexemes (`-0`, `5.0`, `1e1`,
 * `" 5 "`), `LoadHex`, `Eject`, `Reset`, `RunFrame`, `Step`, `Tick`, `Pause`,
 * `Resume`, `Challenge`, and any malformed/unknown payloads.
 */
function parseAllowedChip8SendText(text) {
  if (typeof text !== "string" || text.length === 0 || text.length > VM_REPLAY_MAX_TEXT_LEN) {
    return null;
  }
  let kind;
  let numKey;
  let hexStr;
  const mKindFirst = CHIP8_SEND_TEXT_KIND_FIRST_RE.exec(text);
  if (mKindFirst) {
    kind = mKindFirst[1];
    numKey = mKindFirst[2];
    hexStr = mKindFirst[3];
  } else {
    const mKeyFirst = CHIP8_SEND_TEXT_KEY_FIRST_RE.exec(text);
    if (!mKeyFirst) {
      return null;
    }
    numKey = mKeyFirst[1];
    hexStr = mKeyFirst[2];
    kind = mKeyFirst[3];
  }
  const keyCode = numKey !== undefined ? Number(numKey) : parseInt(hexStr, 16);
  if (!Number.isInteger(keyCode) || keyCode < 0 || keyCode > 15) {
    return null;
  }
  const hexKey = keyCode.toString(16);
  const canonicalText = JSON.stringify({ kind, key: keyCode });
  return { kind, keyCode, hexKey, canonicalText };
}

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

function makeCodedError(code, message) {
  const err = new Error(message);
  err.code = code;
  return err;
}

function isPlainObject(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v) || ArrayBuffer.isView(v)) {
    return false;
  }
  const proto = Object.getPrototypeOf(v);
  return proto === Object.prototype || proto === null;
}

function isPoolAppId(appId) {
  const raw = String(appId ?? "")
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[\s_./\\:\-+]+/g, "-")
    .replace(/^-+|-+$/g, "");
  if (POOL_EXCLUDED_IDS.has(raw)) return true;
  const flat = raw.replace(/-/g, "");
  for (const id of POOL_EXCLUDED_IDS) {
    if (id.replace(/-/g, "") === flat) return true;
  }
  return false;
}

/**
 * Canonical deterministic JSON serializer matching `live-session.mjs` `canonicalRunJson`:
 * sorted own property names, plain objects only, dense arrays, finite numbers.
 */
function canonicalRunJsonCompat(value) {
  let budget = 500_000;
  function visit(v, depth) {
    if (depth >= 32 || --budget <= 0) {
      throw makeCodedError("json_too_complex", "JSON value exceeds depth or node budget");
    }
    if (v === null || typeof v === "boolean") return v;
    if (typeof v === "number") {
      if (!Number.isFinite(v)) {
        throw makeCodedError("non_finite_number", "Expected finite JSON number");
      }
      return Object.is(v, -0) ? 0 : v;
    }
    if (typeof v === "string") {
      if (v.length > 1_048_576) {
        throw makeCodedError("string_too_large", "JSON string exceeds 1 MiB limit");
      }
      return v;
    }
    if (Array.isArray(v)) {
      const len = v.length;
      if (typeof len !== "number" || !Number.isSafeInteger(len) || len < 0) {
        throw makeCodedError("invalid_json_type", "Expected JSON array with valid length");
      }
      if (len > budget) {
        throw makeCodedError("json_too_complex", "JSON array exceeds budget");
      }
      const rawOwnKeys = Reflect.ownKeys(v);
      for (let i = 0; i < rawOwnKeys.length; i++) {
        const k = rawOwnKeys[i];
        if (typeof k === "symbol") {
          throw makeCodedError("forbidden_key", "Forbidden symbol key in JSON");
        }
        if (FORBIDDEN_KEYS.has(k)) {
          throw makeCodedError("forbidden_key", `Forbidden JSON key '${k}'`);
        }
      }
      const arr = new Array(len);
      for (let i = 0; i < len; i++) {
        if (!Object.hasOwn(v, i)) {
          throw makeCodedError("sparse_array", "Expected dense JSON array");
        }
        const elem = v[i];
        if (elem === undefined) {
          throw makeCodedError("sparse_array", "Expected dense JSON array");
        }
        arr[i] = visit(elem, depth + 1);
      }
      return arr;
    }
    if (!isPlainObject(v)) {
      throw makeCodedError("invalid_json_type", "Expected plain JSON data");
    }
    const rawOwnKeys = Reflect.ownKeys(v);
    for (let i = 0; i < rawOwnKeys.length; i++) {
      const k = rawOwnKeys[i];
      if (typeof k === "symbol") {
        throw makeCodedError("forbidden_key", "Forbidden symbol key in JSON");
      }
      if (FORBIDDEN_KEYS.has(k)) {
        throw makeCodedError("forbidden_key", `Forbidden JSON key '${k}'`);
      }
    }
    const sortedKeys = rawOwnKeys.slice().sort();
    const out = Object.create(null);
    for (let i = 0; i < sortedKeys.length; i++) {
      const k = sortedKeys[i];
      if (!Object.prototype.propertyIsEnumerable.call(v, k)) continue;
      const prop = v[k];
      if (prop === undefined) {
        throw makeCodedError("undefined_json_value", `Undefined JSON value for '${k}'`);
      }
      Object.defineProperty(out, k, {
        value: visit(prop, depth + 1),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    return out;
  }
  return JSON.stringify(visit(value, 0));
}

/**
 * Single-read TOCTOU-safe snapshot of an untrusted JSON-compatible value.
 * Reads every own property EXACTLY ONCE, rejects forbidden keys at EVERY depth,
 * rejects non-plain objects, symbol keys, circular references, sparse arrays,
 * non-finite numbers, and catches throwing getters / revoked Proxies cleanly.
 */
function snapshotUntrustedJsonOnce(root, { maxDepth = 12, maxNodes = 500_000 } = {}) {
  let nodes = 0;
  const active = new Set();

  function visit(v, depth) {
    nodes += 1;
    if (nodes > maxNodes) {
      return { ok: false, code: "payload_too_complex", reason: "recording exceeds node budget" };
    }
    if (depth > maxDepth) {
      return { ok: false, code: "payload_too_complex", reason: "recording exceeds nesting depth" };
    }
    if (v === null) return { ok: true, value: null };
    const t = typeof v;
    if (t === "boolean" || t === "string") return { ok: true, value: v };
    if (t === "number") {
      if (!Number.isFinite(v)) {
        return { ok: false, code: "non_finite_number", reason: "recording contains non-finite number" };
      }
      return { ok: true, value: Object.is(v, -0) ? 0 : v };
    }
    if (t !== "object") {
      return { ok: false, code: "invalid_type", reason: `unsupported value type '${t}'` };
    }
    if (active.has(v)) {
      return { ok: false, code: "circular_reference", reason: "recording contains circular reference" };
    }
    if (ArrayBuffer.isView(v)) {
      return { ok: false, code: "invalid_type", reason: "TypedArray is not valid JSON data" };
    }
    if (Array.isArray(v)) {
      const len = v.length;
      if (typeof len !== "number" || !Number.isSafeInteger(len) || len < 0) {
        return { ok: false, code: "invalid_type", reason: "array has invalid length" };
      }
      if (len > maxNodes) {
        return { ok: false, code: "payload_too_complex", reason: "array exceeds node budget" };
      }
      const ownKeys = Reflect.ownKeys(v);
      if (ownKeys.length > maxNodes + 1) {
        return { ok: false, code: "payload_too_complex", reason: "array exceeds key budget" };
      }
      for (let i = 0; i < ownKeys.length; i++) {
        const k = ownKeys[i];
        if (typeof k === "symbol") {
          return { ok: false, code: "forbidden_key", reason: "symbol keys are forbidden" };
        }
        if (FORBIDDEN_KEYS.has(k)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${k}'` };
        }
      }
      active.add(v);
      const out = new Array(len);
      for (let i = 0; i < len; i++) {
        if (!Object.prototype.hasOwnProperty.call(v, i)) {
          active.delete(v);
          return { ok: false, code: "sparse_array", reason: "recording contains sparse array" };
        }
        const elem = v[i];
        if (elem === undefined) {
          active.delete(v);
          return { ok: false, code: "invalid_type", reason: "array contains undefined element" };
        }
        const res = visit(elem, depth + 1);
        if (!res.ok) {
          active.delete(v);
          return res;
        }
        out[i] = res.value;
      }
      active.delete(v);
      return { ok: true, value: out };
    }
    if (!isPlainObject(v)) {
      return { ok: false, code: "invalid_type", reason: "expected plain object" };
    }
    const ownKeys = Reflect.ownKeys(v);
    if (ownKeys.length > maxNodes) {
      return { ok: false, code: "payload_too_complex", reason: "object exceeds key budget" };
    }
    for (let i = 0; i < ownKeys.length; i++) {
      const k = ownKeys[i];
      if (typeof k === "symbol") {
        return { ok: false, code: "forbidden_key", reason: "symbol keys are forbidden" };
      }
      if (FORBIDDEN_KEYS.has(k)) {
        return { ok: false, code: "forbidden_key", reason: `forbidden key '${k}'` };
      }
    }
    active.add(v);
    const out = {};
    for (let i = 0; i < ownKeys.length; i++) {
      const k = ownKeys[i];
      if (!Object.prototype.propertyIsEnumerable.call(v, k)) continue;
      const val = v[k]; // Single read!
      if (val === undefined) continue;
      const res = visit(val, depth + 1);
      if (!res.ok) {
        active.delete(v);
        return res;
      }
      Object.defineProperty(out, k, {
        value: res.value,
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    active.delete(v);
    return { ok: true, value: out };
  }

  try {
    return visit(root, 0);
  } catch {
    return {
      ok: false,
      code: "unreadable_recording",
      reason: "recording contains unreadable property, throwing getter, or revoked proxy",
    };
  }
}

function cloneSafeJson(val, depth = 0) {
  if (depth > 8) return null;
  if (val === null || val === undefined) return null;
  const t = typeof val;
  if (t === "boolean" || t === "string") return val;
  if (t === "number") return Number.isFinite(val) ? (Object.is(val, -0) ? 0 : val) : null;
  if (Array.isArray(val)) {
    const rawLen = val.length;
    const len =
      typeof rawLen === "number" && Number.isSafeInteger(rawLen) && rawLen >= 0
        ? Math.min(rawLen, 256)
        : 0;
    const out = new Array(len);
    for (let i = 0; i < len; i++) out[i] = cloneSafeJson(val[i], depth + 1);
    return out;
  }
  if (isPlainObject(val)) {
    const out = {};
    const rawKeys = Reflect.ownKeys(val);
    for (let i = 0; i < rawKeys.length; i++) {
      const k = rawKeys[i];
      if (typeof k === "symbol" || FORBIDDEN_KEYS.has(k)) continue;
      if (!Object.prototype.propertyIsEnumerable.call(val, k)) continue;
      const v = val[k];
      if (v !== undefined) {
        Object.defineProperty(out, k, {
          value: cloneSafeJson(v, depth + 1),
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
    }
    return out;
  }
  return null;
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

function classifySnapshotTier(approxBytes, isTurnBased) {
  if (approxBytes <= SNAPSHOT_TIERS.S.maxBytes) {
    return {
      tier: "S",
      defaultInterval: isTurnBased ? 1 : SNAPSHOT_TIERS.S.defaultInterval,
      defaultMaxKeyframes: SNAPSHOT_TIERS.S.defaultMaxKeyframes,
    };
  }
  if (approxBytes <= SNAPSHOT_TIERS.M.maxBytes) {
    return {
      tier: "M",
      defaultInterval: SNAPSHOT_TIERS.M.defaultInterval,
      defaultMaxKeyframes: SNAPSHOT_TIERS.M.defaultMaxKeyframes,
    };
  }
  return {
    tier: "L",
    defaultInterval: SNAPSHOT_TIERS.L.defaultInterval,
    defaultMaxKeyframes: SNAPSHOT_TIERS.L.defaultMaxKeyframes,
  };
}

function estimateInitialTier(systemId, isTurnBased) {
  if (isTurnBased || TIER_S_SYSTEMS.has(systemId)) {
    return {
      tier: "S",
      defaultInterval: isTurnBased ? 1 : SNAPSHOT_TIERS.S.defaultInterval,
      defaultMaxKeyframes: SNAPSHOT_TIERS.S.defaultMaxKeyframes,
    };
  }
  if (TIER_L_SYSTEMS.has(systemId)) {
    return {
      tier: "L",
      defaultInterval: SNAPSHOT_TIERS.L.defaultInterval,
      defaultMaxKeyframes: SNAPSHOT_TIERS.L.defaultMaxKeyframes,
    };
  }
  return {
    tier: "M",
    defaultInterval: SNAPSHOT_TIERS.M.defaultInterval,
    defaultMaxKeyframes: SNAPSHOT_TIERS.M.defaultMaxKeyframes,
  };
}

/**
 * Hash a save-envelope's VM payload deterministically, stripping only the
 * transient host UI `paused` boolean at top-level so pausing before export
 * never causes false hash mismatches against headless replay.
 */
function hashSnapshotEnvelope(envelope) {
  if (!envelope || typeof envelope !== "object" || envelope.payload === undefined) {
    return { stateSha256: null, approxBytes: 0 };
  }
  const payload = envelope.payload;
  let target = payload;
  if (isPlainObject(payload) && Object.hasOwn(payload, "paused")) {
    const clean = {};
    for (const k of Object.keys(payload)) {
      if (k !== "paused") clean[k] = payload[k];
    }
    target = clean;
  }
  const json = canonicalWatchJson(target);
  return {
    stateSha256: sha256Hex(json),
    approxBytes: json.length,
  };
}

function captureAdapterState(adapter) {
  if (!adapter || typeof adapter.snapshot !== "function") {
    return { stateSha256: null, envelope: null, approxBytes: 0 };
  }
  try {
    const snap = adapter.snapshot();
    if (!snap || !snap.ok || !snap.envelope) {
      return { stateSha256: null, envelope: null, approxBytes: 0 };
    }
    const { stateSha256, approxBytes } = hashSnapshotEnvelope(snap.envelope);
    return { stateSha256, envelope: snap.envelope, approxBytes };
  } catch {
    return { stateSha256: null, envelope: null, approxBytes: 0 };
  }
}

function hashAdapterFrame(adapter, onDirty = null) {
  if (!adapter || typeof adapter.getFrame !== "function") return null;
  try {
    const fr = adapter.getFrame();
    if (fr && fr.dirty === true && typeof onDirty === "function") {
      onDirty();
    }
    if (fr && fr.rgba instanceof Uint8Array && fr.rgba.length > 0) {
      return sha256Hex(fr.rgba);
    }
  } catch {
    return null;
  }
  return null;
}

function resolveAutoWatchDescriptor({
  systemId,
  profileId,
  cartridgeSha256,
  cartridgeId,
  watchDescriptor,
  registry,
}) {
  if (watchDescriptor) {
    return resolveWatchDescriptor(watchDescriptor, registry);
  }
  const primary = findWatchDescriptor({ systemId, cartridgeSha256, cartridgeId }, registry);
  if (primary) return primary;
  if (typeof profileId === "string" && profileId.length > 0 && profileId !== systemId) {
    return findWatchDescriptor({ systemId: profileId, cartridgeSha256, cartridgeId }, registry);
  }
  return null;
}

function getCoreBodyForHash(rec) {
  const checkpoints = Array.isArray(rec.checkpoints)
    ? rec.checkpoints.map((cp) => ({
        frame: cp.frame,
        stateSha256: cp.stateSha256 ?? null,
        fbSha256: cp.fbSha256 ?? cp.frameSha256 ?? null,
      }))
    : [];
  return {
    schema: rec.schema,
    systemId: rec.systemId,
    profileId: rec.profileId,
    ...(rec.chip8Tickrate !== undefined ? { chip8Tickrate: rec.chip8Tickrate } : {}),
    cartridgeId: rec.cartridgeId,
    cartridgeSha256: rec.cartridgeSha256,
    coreWasmSha256: rec.coreWasmSha256 ?? null,
    seed: rec.seed ?? 0,
    enableTelemetry: Boolean(rec.enableTelemetry),
    ...(rec.startPaused === true ? { startPaused: true } : {}),
    totalFrames: rec.totalFrames,
    events: rec.events,
    checkpoints,
    finalStateSha256: rec.finalStateSha256 ?? null,
    finalFbSha256: rec.finalFbSha256 ?? rec.finalFrameSha256 ?? null,
    descriptorSha256: rec.descriptorSha256 ?? null,
  };
}

/**
 * Compute canonical SHA-256 digest of a replay recording's deterministic body.
 */
export function computeRecordingSha256(recording) {
  return sha256Hex(canonicalWatchJson(getCoreBodyForHash(recording)));
}

/**
 * Strictly validate an `id.vm-replay/v1` recording artifact (single-read,
 * TOCTOU-safe, prototype-pollution-safe, fail-closed).
 */
export function validateVmReplayRecording(
  recording,
  { maxFrames = VM_REPLAY_MAX_FRAMES_CAP, maxEvents = VM_REPLAY_MAX_EVENTS, maxSteps = undefined } = {},
) {
  try {
    const snapRes = snapshotUntrustedJsonOnce(recording);
    if (!snapRes.ok) {
      return snapRes;
    }
    const snap = snapRes.value;
    if (!isPlainObject(snap)) {
      return { ok: false, code: "invalid_recording", reason: "recording must be a plain object" };
    }
    if (snap.schema !== VM_REPLAY_SCHEMA) {
      return {
        ok: false,
        code: "schema_mismatch",
        reason: `expected schema '${VM_REPLAY_SCHEMA}', got '${String(snap.schema)}'`,
      };
    }
    if (typeof snap.systemId !== "string" || !KEBAB_RE.test(snap.systemId)) {
      return { ok: false, code: "invalid_system_id", reason: "recording.systemId is invalid" };
    }
    if (typeof snap.profileId !== "string" || !KEBAB_RE.test(snap.profileId)) {
      return { ok: false, code: "invalid_profile_id", reason: "recording.profileId is invalid" };
    }
    if (typeof snap.cartridgeSha256 !== "string" || !SHA256_RE.test(snap.cartridgeSha256)) {
      return {
        ok: false,
        code: "invalid_cartridge_sha256",
        reason: "recording.cartridgeSha256 must be 64 lowercase hex chars",
      };
    }
    let cartridgeId = `${snap.systemId}/custom`;
    if (snap.cartridgeId !== undefined && snap.cartridgeId !== null) {
      if (typeof snap.cartridgeId !== "string" || snap.cartridgeId.length === 0 || snap.cartridgeId.length > 256) {
        return { ok: false, code: "invalid_cartridge_id", reason: "recording.cartridgeId is invalid" };
      }
      cartridgeId = snap.cartridgeId;
    }
    let coreWasmSha256 = null;
    if (snap.coreWasmSha256 !== undefined && snap.coreWasmSha256 !== null) {
      if (typeof snap.coreWasmSha256 !== "string" || !SHA256_RE.test(snap.coreWasmSha256)) {
        return {
          ok: false,
          code: "invalid_core_wasm_sha256",
          reason: "recording.coreWasmSha256 must be null or 64 lowercase hex chars",
        };
      }
      coreWasmSha256 = snap.coreWasmSha256;
    }
    const seed = snap.seed === undefined ? 0 : snap.seed;
    if (!Number.isSafeInteger(seed) || seed < 0) {
      return { ok: false, code: "invalid_seed", reason: "recording.seed must be a non-negative safe integer" };
    }
    const enableTelemetry = snap.enableTelemetry === undefined ? false : snap.enableTelemetry;
    if (typeof enableTelemetry !== "boolean") {
      return { ok: false, code: "invalid_enable_telemetry", reason: "recording.enableTelemetry must be boolean" };
    }
    const startPaused = snap.startPaused === undefined ? false : snap.startPaused;
    if (typeof startPaused !== "boolean") {
      return { ok: false, code: "invalid_start_paused", reason: "recording.startPaused must be boolean" };
    }
    const frameCap =
      typeof maxFrames === "number" && Number.isSafeInteger(maxFrames) && maxFrames >= 0
        ? Math.min(maxFrames, VM_REPLAY_MAX_FRAMES_CAP)
        : VM_REPLAY_DEFAULT_MAX_FRAMES;
    if (!Number.isSafeInteger(snap.totalFrames) || snap.totalFrames < 0 || snap.totalFrames > frameCap) {
      return {
        ok: false,
        code: "invalid_total_frames",
        reason: `recording.totalFrames (${String(snap.totalFrames)}) outside [0, ${frameCap}]`,
      };
    }
    if (!Array.isArray(snap.events)) {
      return { ok: false, code: "invalid_events", reason: "recording.events must be an array" };
    }
    const eventCap =
      typeof maxEvents === "number" && Number.isSafeInteger(maxEvents) && maxEvents >= 0
        ? Math.min(maxEvents, VM_REPLAY_MAX_EVENTS)
        : VM_REPLAY_MAX_EVENTS;
    if (snap.events.length > eventCap) {
      return {
        ok: false,
        code: "too_many_events",
        reason: `recording.events length ${snap.events.length} exceeds cap ${eventCap}`,
      };
    }

    const isChip8Rec = isChip8System(snap.systemId) || isChip8System(snap.profileId);
    const chip8Timing = isChip8System(snap.systemId) && isChip8System(snap.profileId);
    if (snap.chip8Tickrate !== undefined && (!chip8Timing ||
        !Number.isInteger(snap.chip8Tickrate) || snap.chip8Tickrate < 1 || snap.chip8Tickrate > 1000)) {
      return { ok: false, code: "invalid_tickrate", reason: "CHIP-8 tickrate must be an integer in 1..1000" };
    }
    const isTurnBasedSendText =
      TURN_BASED_SEND_TEXT_SYSTEMS.has(snap.systemId) ||
      TURN_BASED_SEND_TEXT_SYSTEMS.has(snap.profileId);
    const isNonInstructionStepRec =
      NON_INSTRUCTION_STEP_SYSTEMS.has(snap.systemId) || NON_INSTRUCTION_STEP_SYSTEMS.has(snap.profileId);
    const defaultMaxSteps = Math.min(
      VM_REPLAY_MAX_TOTAL_STEPS,
      Math.max(1, frameCap) * VM_REPLAY_MAX_STEPS_PER_FRAME,
    );
    const stepCap =
      typeof maxSteps === "number" && Number.isSafeInteger(maxSteps) && maxSteps >= 0
        ? Math.min(maxSteps, defaultMaxSteps)
        : defaultMaxSteps;

    let prevFrame = 0;
    let totalSteps = 0;
    let turnSendTextCount = 0;
    const cleanEvents = [];
    for (let i = 0; i < snap.events.length; i++) {
      const ev = snap.events[i];
      if (!isPlainObject(ev)) {
        return { ok: false, code: "invalid_event", reason: `events[${i}] must be a plain object` };
      }
      if (!Number.isSafeInteger(ev.frame) || ev.frame < 0 || ev.frame > snap.totalFrames) {
        return {
          ok: false,
          code: "event_frame_out_of_range",
          reason: `events[${i}].frame (${String(ev.frame)}) out of range`,
        };
      }
      if (ev.frame < prevFrame) {
        return {
          ok: false,
          code: "events_not_monotonic",
          reason: `events[${i}].frame (${ev.frame}) < previous (${prevFrame})`,
        };
      }
      prevFrame = ev.frame;
      if (!VALID_EVENT_KINDS.has(ev.kind)) {
        return { ok: false, code: "invalid_event_kind", reason: `events[${i}].kind '${String(ev.kind)}' is unsupported` };
      }
      if (ev.kind === "keyDown" || ev.kind === "keyUp") {
        if (typeof ev.key !== "string" || ev.key.length === 0 || ev.key.length > 64) {
          return { ok: false, code: "invalid_event_payload", reason: `events[${i}].key must be a non-empty string` };
        }
        cleanEvents.push({ frame: ev.frame, kind: ev.kind, key: ev.key });
      } else if (ev.kind === "sendText") {
        if (typeof ev.text !== "string" || ev.text.length > VM_REPLAY_MAX_TEXT_LEN) {
          return { ok: false, code: "invalid_event_payload", reason: `events[${i}].text invalid or too long` };
        }
        if (isChip8Rec && parseAllowedChip8SendText(ev.text) === null) {
          return {
            ok: false,
            code: "disallowed_send_text",
            reason: `events[${i}].text is disallowed for ${snap.systemId}: only KeyDown and KeyUp commands are permitted`,
          };
        }
        if (isTurnBasedSendText) {
          turnSendTextCount += 1;
          if (snap.totalFrames + turnSendTextCount > frameCap) {
            return {
              ok: false,
              code: "max_frames_exceeded",
              reason: `turn-based sendText count (${turnSendTextCount}) + totalFrames (${snap.totalFrames}) exceeds maxFrames (${frameCap})`,
            };
          }
        }
        cleanEvents.push({ frame: ev.frame, kind: "sendText", text: ev.text });
      } else if (ev.kind === "setInput") {
        cleanEvents.push({ frame: ev.frame, kind: "setInput", input: cloneSafeJson(ev.input) });
      } else if (ev.kind === "inputDelta") {
        if (!isPlainObject(ev.delta) || Object.keys(ev.delta).length === 0) {
          return { ok: false, code: "invalid_event_payload", reason: `events[${i}].delta must be a non-empty plain object` };
        }
        cleanEvents.push({ frame: ev.frame, kind: "inputDelta", delta: cloneSafeJson(ev.delta) });
      } else if (ev.kind === "step" || ev.kind === "tickTimer") {
        if (ev.kind === "tickTimer" && !chip8Timing) {
          return { ok: false, code: "unsupported_timer_event", reason: "Timer ticks require a CHIP-8 profile" };
        }
        if (isNonInstructionStepRec) {
          return {
            ok: false,
            code: "unsupported_step_event",
            reason: `events[${i}].kind 'step' is not supported for non-instructionStep system '${snap.systemId}'`,
          };
        }
        let stepCount = 1;
        if (ev.count !== undefined) {
          const maxCount = ev.kind === "tickTimer" ? 600 : 10_000;
          if (!Number.isSafeInteger(ev.count) || ev.count < 1 || ev.count > maxCount) {
            return { ok: false, code: "invalid_event_payload", reason: `events[${i}].count must be an integer in 1..${maxCount}` };
          }
          stepCount = ev.count;
        }
        totalSteps += stepCount;
        if (totalSteps > stepCap) {
          return {
            ok: false,
            code: "step_budget_exceeded",
            reason: `recording total instruction steps (${totalSteps}) exceed budget (${stepCap})`,
          };
        }
        cleanEvents.push({ frame: ev.frame, kind: ev.kind, ...(stepCount === 1 ? {} : { count: stepCount }) });
      } else if (ev.kind === "pause" || ev.kind === "resume") {
        cleanEvents.push({ frame: ev.frame, kind: ev.kind });
      }
    }

    const rawCheckpoints = snap.checkpoints ?? [];
    if (!Array.isArray(rawCheckpoints) || rawCheckpoints.length > VM_REPLAY_MAX_CHECKPOINTS) {
      return { ok: false, code: "invalid_checkpoints", reason: "recording.checkpoints invalid or exceeds cap" };
    }
    let prevCpFrame = -1;
    const cleanCheckpoints = [];
    for (let i = 0; i < rawCheckpoints.length; i++) {
      const cp = rawCheckpoints[i];
      if (
        !isPlainObject(cp) ||
        !Number.isSafeInteger(cp.frame) ||
        cp.frame < 0 ||
        cp.frame > snap.totalFrames ||
        cp.frame <= prevCpFrame
      ) {
        return { ok: false, code: "invalid_checkpoint", reason: `checkpoints[${i}] frame is invalid` };
      }
      const hasFb = Object.hasOwn(cp, "fbSha256") && cp.fbSha256 !== null;
      const hasLegacyFb = Object.hasOwn(cp, "frameSha256") && cp.frameSha256 !== null;
      if (hasFb && hasLegacyFb && cp.fbSha256 !== cp.frameSha256) {
        return {
          ok: false,
          code: "conflicting_checkpoint_fb_sha256",
          reason: `checkpoints[${i}].fbSha256 disagrees with frameSha256`,
        };
      }
      const fbSha256 = hasFb ? cp.fbSha256 : hasLegacyFb ? cp.frameSha256 : null;
      const stateSha256 = Object.hasOwn(cp, "stateSha256") && cp.stateSha256 !== null ? cp.stateSha256 : null;
      if (stateSha256 !== null && (typeof stateSha256 !== "string" || !SHA256_RE.test(stateSha256))) {
        return { ok: false, code: "invalid_checkpoint", reason: `checkpoints[${i}].stateSha256 is invalid` };
      }
      if (fbSha256 !== null && (typeof fbSha256 !== "string" || !SHA256_RE.test(fbSha256))) {
        return { ok: false, code: "invalid_checkpoint", reason: `checkpoints[${i}].fbSha256 is invalid` };
      }
      if (stateSha256 === null && fbSha256 === null) {
        return {
          ok: false,
          code: "invalid_checkpoint",
          reason: `checkpoints[${i}] must include stateSha256 and/or fbSha256`,
        };
      }
      prevCpFrame = cp.frame;
      cleanCheckpoints.push({ frame: cp.frame, stateSha256, fbSha256 });
    }

    let finalStateSha256 = null;
    if (snap.finalStateSha256 !== undefined && snap.finalStateSha256 !== null) {
      if (typeof snap.finalStateSha256 !== "string" || !SHA256_RE.test(snap.finalStateSha256)) {
        return { ok: false, code: "invalid_final_state_sha256", reason: "recording.finalStateSha256 is invalid" };
      }
      finalStateSha256 = snap.finalStateSha256;
    }

    const hasFinalFb = Object.hasOwn(snap, "finalFbSha256") && snap.finalFbSha256 !== null;
    const hasFinalLegacy = Object.hasOwn(snap, "finalFrameSha256") && snap.finalFrameSha256 !== null;
    if (hasFinalFb && hasFinalLegacy && snap.finalFbSha256 !== snap.finalFrameSha256) {
      return {
        ok: false,
        code: "conflicting_final_fb_sha256",
        reason: "recording.finalFbSha256 disagrees with recording.finalFrameSha256",
      };
    }
    const finalFbSha256 = hasFinalFb ? snap.finalFbSha256 : hasFinalLegacy ? snap.finalFrameSha256 : null;
    if (finalFbSha256 !== null && (typeof finalFbSha256 !== "string" || !SHA256_RE.test(finalFbSha256))) {
      return { ok: false, code: "invalid_final_frame_sha256", reason: "recording.finalFbSha256 is invalid" };
    }

    let descriptorSha256 = null;
    if (snap.descriptorSha256 !== undefined && snap.descriptorSha256 !== null) {
      if (typeof snap.descriptorSha256 !== "string" || !SHA256_RE.test(snap.descriptorSha256)) {
        return { ok: false, code: "invalid_descriptor_sha256", reason: "recording.descriptorSha256 is invalid" };
      }
      descriptorSha256 = snap.descriptorSha256;
    }

    const normalized = {
      schema: VM_REPLAY_SCHEMA,
      systemId: snap.systemId,
      profileId: snap.profileId,
      ...(snap.chip8Tickrate !== undefined ? { chip8Tickrate: snap.chip8Tickrate } : {}),
      cartridgeId,
      cartridgeSha256: snap.cartridgeSha256,
      coreWasmSha256,
      seed,
      enableTelemetry,
      ...(startPaused ? { startPaused: true } : {}),
      totalFrames: snap.totalFrames,
      events: cleanEvents,
      checkpoints: cleanCheckpoints,
      finalStateSha256,
      finalFbSha256,
      descriptorSha256,
    };

    const expectedHash = computeRecordingSha256(normalized);
    if (snap.recordingSha256 !== undefined && snap.recordingSha256 !== null) {
      if (typeof snap.recordingSha256 !== "string" || snap.recordingSha256 !== expectedHash) {
        return {
          ok: false,
          code: "recording_digest_mismatch",
          reason: "recordingSha256 does not match canonical recording contents",
          mismatch: {
            frame: normalized.totalFrames,
            kind: "recording_digest",
            expected: typeof snap.recordingSha256 === "string" ? snap.recordingSha256 : null,
            actual: expectedHash,
          },
        };
      }
    }

    return {
      ok: true,
      value: deepFreezeValue({
        ...normalized,
        finalFrameSha256: normalized.finalFbSha256,
        recordingSha256: expectedHash,
      }),
    };
  } catch {
    return {
      ok: false,
      code: "unreadable_recording",
      reason: "recording contains unreadable property, throwing getter, or revoked proxy",
    };
  }
}

export function decodeEventKeyForAdapter(adapter, key) {
  if (typeof key === "string" && key.startsWith("pyxel:")) {
    const numStr = key.slice(6);
    if (/^-?\d+$/.test(numStr)) {
      const n = Number(numStr);
      if (Number.isSafeInteger(n)) {
        const sysId = typeof adapter.describe === "function" ? adapter.describe()?.systemId : null;
        if (sysId === "pyxel") return n;
      }
    }
  }
  return key;
}

function applyInputEventToAdapter(adapter, ev, inputStateBox, opts = {}) {
  const isChip8Family = Boolean(opts?.isChip8Family);
  const wallDeadlineMs =
    Number.isFinite(opts?.wallDeadlineMs) && opts.wallDeadlineMs > 0 ? opts.wallDeadlineMs : 0;
  if (ev.kind === "keyDown" && typeof adapter.keyDown === "function") {
    if (inputStateBox) inputStateBox.lastObj = null;
    adapter.keyDown(decodeEventKeyForAdapter(adapter, ev.key));
  } else if (ev.kind === "keyUp" && typeof adapter.keyUp === "function") {
    if (inputStateBox) inputStateBox.lastObj = null;
    adapter.keyUp(decodeEventKeyForAdapter(adapter, ev.key));
  } else if (ev.kind === "setInput" && typeof adapter.setInput === "function") {
    const cloned = cloneSafeJson(ev.input);
    if (inputStateBox) inputStateBox.lastObj = isPlainObject(cloned) ? cloned : null;
    adapter.setInput(cloned);
  } else if (ev.kind === "inputDelta" && typeof adapter.setInput === "function") {
    const base = isPlainObject(inputStateBox?.lastObj) ? { ...inputStateBox.lastObj } : {};
    for (const [k, v] of Object.entries(ev.delta)) {
      if (!FORBIDDEN_KEYS.has(k)) base[k] = cloneSafeJson(v);
    }
    if (inputStateBox) inputStateBox.lastObj = base;
    adapter.setInput(cloneSafeJson(base));
  } else if (ev.kind === "sendText") {
    const adapterDesc = typeof adapter.describe === "function" ? adapter.describe() : null;
    const chip8 =
      isChip8Family ||
      isChip8System(adapterDesc?.systemId) ||
      isChip8System(adapterDesc?.profileId);
    let textToSend = ev.text;
    if (chip8) {
      const parsed = parseAllowedChip8SendText(ev.text);
      if (parsed === null) {
        return {
          ok: false,
          code: "disallowed_send_text",
          reason: "CHIP-8 replay sendText only permits KeyDown and KeyUp commands",
        };
      }
      textToSend = parsed.canonicalText;
    }
    if (inputStateBox) inputStateBox.lastObj = null;
    if (typeof adapter.sendText === "function") {
      adapter.sendText(textToSend);
    }
  } else if (ev.kind === "tickTimer") {
    if (!isChip8Family || typeof adapter.tickTimer !== "function") {
      return { ok: false, code: "unsupported_timer_event", reason: "Replay adapter has no CHIP-8 timer" };
    }
    const count = ev.count ?? 1;
    const result = adapter.tickTimer(count);
    if (result?.ok !== true || result.ticked !== count) {
      return { ok: false, code: "timer_event_failed", reason: "CHIP-8 timer tick count mismatch" };
    }
  } else if (ev.kind === "step" && typeof adapter.step === "function") {
    const count = ev.count ?? 1;
    for (let s = 0; s < count; s++) {
      if (wallDeadlineMs > 0 && (s & 15) === 0 && nowMs() > wallDeadlineMs) {
        return {
          ok: false,
          code: "replay_wall_timeout",
          reason: "replay exceeded wall budget during step execution",
        };
      }
      adapter.step();
    }
    if (wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
      return {
        ok: false,
        code: "replay_wall_timeout",
        reason: "replay exceeded wall budget during step execution",
      };
    }
  } else if (ev.kind === "pause" && typeof adapter.pause === "function") {
    adapter.pause();
  } else if (ev.kind === "resume" && typeof adapter.resume === "function") {
    adapter.resume();
  }
  return { ok: true };
}

/**
 * Wrap any Contract #3 VM adapter to record deterministic RLE/delta inputs,
 * adaptive size-tiered periodic state snapshots/keyframes (`Tier S/M/L`),
 * O(1)+fast-forward timeline seeking (`seekToFrame`), live Option 1 RAM-watch
 * evaluation, and Option 3 telemetry collection.
 */
export function createRecordedAdapter(
  adapter,
  {
    systemId: optSystemId = null,
    profileId: optProfileId = null,
    cartridgeId: optCartridgeId = null,
    cartridgeSha256: optCartridgeSha256 = null,
    coreWasmSha256: optCoreWasmSha256 = null,
    seed = 0,
    watchDescriptor = null,
    keyframeInterval = undefined,
    maxKeyframes = undefined,
    enableTelemetry = undefined,
    registry = undefined,
    maxFrames = VM_REPLAY_DEFAULT_MAX_FRAMES,
    maxEvents = VM_REPLAY_MAX_EVENTS,
    includeCheckpoints = true,
    checkpointInterval = undefined,
  } = {},
) {
  if (!adapter || typeof adapter.describe !== "function") {
    throw new Error("createRecordedAdapter requires a valid Contract #3 VM adapter");
  }
  const desc = adapter.describe();
  const baseSystemId = optSystemId || desc.systemId;
  const baseProfileId = optProfileId || desc.profileId || baseSystemId;
  let adapterReplayMetadata = null;
  if (typeof adapter.getReplayMetadata === "function") {
    try {
      const meta = adapter.getReplayMetadata();
      if (isPlainObject(meta)) {
        adapterReplayMetadata = deepFreezeValue(cloneSafeJson(meta));
      }
    } catch {
      adapterReplayMetadata = null;
    }
  }
  const resolveAdapterCanonicalBoardId = (cartIdOrSlug) => {
    if (typeof adapter.getCanonicalBoardId !== "function" || typeof cartIdOrSlug !== "string") {
      return null;
    }
    const trimmed = cartIdOrSlug.trim();
    if (!trimmed) return null;
    const slashIdx = trimmed.lastIndexOf("/");
    const slug = slashIdx >= 0 ? trimmed.slice(slashIdx + 1) : trimmed;
    if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug)) return null;
    try {
      const resolved = adapter.getCanonicalBoardId(slug);
      return typeof resolved === "string" && BOARD_ID_RE.test(resolved) ? resolved : null;
    } catch {
      return null;
    }
  };
  const isTurnBased =
    desc.capabilities?.stepMode === "turn" || desc.execution?.stepMode === "turn";
  const frameCap =
    typeof maxFrames === "number" && Number.isFinite(maxFrames)
      ? Math.max(0, Math.min(Math.trunc(maxFrames), VM_REPLAY_MAX_FRAMES_CAP))
      : VM_REPLAY_DEFAULT_MAX_FRAMES;
  const eventCap =
    typeof maxEvents === "number" && Number.isFinite(maxEvents)
      ? Math.max(0, Math.min(Math.trunc(maxEvents), VM_REPLAY_MAX_EVENTS))
      : VM_REPLAY_MAX_EVENTS;
  const cleanCoreWasmSha256 =
    typeof optCoreWasmSha256 === "string" && SHA256_RE.test(optCoreWasmSha256)
      ? optCoreWasmSha256
      : null;

  // Caller explicit interval/maxKeyframes override adaptive tier defaults (guarding NaN/Infinity)
  const explicitRawInterval = keyframeInterval !== undefined ? keyframeInterval : checkpointInterval;
  const hasExplicitInterval =
    typeof explicitRawInterval === "number" && Number.isFinite(explicitRawInterval);
  const hasExplicitMaxKeyframes =
    typeof maxKeyframes === "number" && Number.isFinite(maxKeyframes);
  const checkpointsEnabled =
    includeCheckpoints !== false && !(hasExplicitInterval && Math.trunc(explicitRawInterval) <= 0);

  let currentTierInfo = estimateInitialTier(baseSystemId, isTurnBased);
  let effectiveInterval = hasExplicitInterval
    ? Math.max(0, Math.trunc(explicitRawInterval))
    : currentTierInfo.defaultInterval;
  let effectiveMaxKeyframes = hasExplicitMaxKeyframes
    ? Math.max(0, Math.min(VM_REPLAY_MAX_KEYFRAMES, Math.trunc(maxKeyframes)))
    : currentTierInfo.defaultMaxKeyframes;

  let activeCartridgeSha256 = optCartridgeSha256;
  let activeCartridgeId = optCartridgeId;
  let activeEnableTelemetry = Boolean(enableTelemetry);
  let telemetryExplicitlyDisabled = enableTelemetry === false;
  let recordedFrameCount = 0;
  let currentFrame = 0;
  let active = true;
  let truncated = false;
  let pendingFrameDirty = false;
  let isScrubbed = false;
  let firstFrameExecuted = false;
  let startedPaused = false;
  let replayPausedState = false;
  let chip8Tickrate;
  let activeProfileId = baseProfileId;
  const isOneShotInput = baseSystemId === "zzt";
  const isEdgeTriggeredKeyDown = baseSystemId === "uxn";
  const isChip8Family =
    isChip8System(baseSystemId) ||
    isChip8System(baseProfileId) ||
    isChip8System(desc?.systemId) ||
    isChip8System(desc?.profileId);
  const UXN_BUTTON_KEYS = new Set([
    "Control",
    "z",
    "Z",
    "Alt",
    "x",
    "X",
    "Shift",
    "Enter",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
  ]);
  let cachedEndState = null;
  let stoppedSnapshot = null;

  let events = [];
  let checkpoints = [];
  let keyframes = [];
  let keyframeByFrame = new Map();
  let frame0Envelope = null;
  let frame0StateSha256 = null;
  let frame0FbSha256 = null;
  let frame0WatchState = null;
  let evictedKeyframes = 0;
  let lastSnapshotBytes = 0;

  // Input deduplication / RLE-delta state
  let heldKeys = new Set();
  let releasedSinceSetInput = new Set();
  let unknownHeldKeys = false;
  let lastInputJson = null;
  let lastInputObj = null;

  let evaluator = null;
  let resolvedWatch = null;

  function initWatchIfAvailable() {
    evaluator = null;
    resolvedWatch = null;
    frame0WatchState = null;
    if (!activeCartridgeSha256 && !watchDescriptor) return;
    try {
      resolvedWatch = resolveAutoWatchDescriptor({
        systemId: baseSystemId,
        profileId: activeProfileId,
        cartridgeSha256: activeCartridgeSha256,
        cartridgeId: activeCartridgeId,
        watchDescriptor,
        registry,
      });
      if (resolvedWatch) {
        evaluator = createWatchEvaluator(resolvedWatch, adapter, {
          registry,
          cartSlug: activeCartridgeId,
        });
        evaluator.sample(0);
        frame0WatchState = evaluator.exportState();
      }
    } catch {
      evaluator = null;
      resolvedWatch = null;
      frame0WatchState = null;
    }
  }

  function resetRecordingSession({ sha256, cartId, telemetryEnabled }) {
    activeCartridgeSha256 = sha256 ?? activeCartridgeSha256;
    activeCartridgeId = cartId ?? activeCartridgeId;
    if (telemetryEnabled !== undefined) {
      activeEnableTelemetry = Boolean(telemetryEnabled);
    }
    recordedFrameCount = 0;
    currentFrame = 0;
    active = true;
    truncated = false;
    pendingFrameDirty = true;
    isScrubbed = false;
    firstFrameExecuted = false;
    startedPaused = false;
    replayPausedState = false;
    cachedEndState = null;
    stoppedSnapshot = null;
    events = [];
    checkpoints = [];
    keyframes = [];
    keyframeByFrame = new Map();
    frame0Envelope = null;
    frame0StateSha256 = null;
    frame0FbSha256 = null;
    frame0WatchState = null;
    evictedKeyframes = 0;
    lastSnapshotBytes = 0;
    heldKeys = new Set();
    releasedSinceSetInput = new Set();
    unknownHeldKeys = false;
    lastInputJson = null;
    lastInputObj = null;
    currentTierInfo = estimateInitialTier(baseSystemId, isTurnBased);
    effectiveInterval = hasExplicitInterval
      ? Math.max(0, Math.trunc(explicitRawInterval))
      : currentTierInfo.defaultInterval;
    effectiveMaxKeyframes = hasExplicitMaxKeyframes
      ? Math.max(0, Math.min(VM_REPLAY_MAX_KEYFRAMES, Math.trunc(maxKeyframes)))
      : currentTierInfo.defaultMaxKeyframes;
    captureFrame0Baseline();
    initWatchIfAvailable();
  }

  function captureFrame0Baseline() {
    const f0 = captureAdapterState(adapter);
    frame0StateSha256 = f0.stateSha256;
    frame0FbSha256 = hashAdapterFrame(adapter, latchDirty);
    if (f0.envelope) {
      frame0Envelope = f0.envelope;
      if (checkpointsEnabled && f0.approxBytes > 0) {
        lastSnapshotBytes = f0.approxBytes;
        const measuredTier = classifySnapshotTier(f0.approxBytes, isTurnBased);
        currentTierInfo = measuredTier;
        if (!hasExplicitInterval) effectiveInterval = measuredTier.defaultInterval;
        if (!hasExplicitMaxKeyframes) effectiveMaxKeyframes = measuredTier.defaultMaxKeyframes;
      }
    }
  }

  // If adapter is already loaded before wrapping, attach watch & frame-0 baseline immediately
  const initialDiag = typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
  if (initialDiag?.loaded) {
    if (!activeCartridgeSha256 && typeof initialDiag.cartSha256 === "string" && SHA256_RE.test(initialDiag.cartSha256)) {
      activeCartridgeSha256 = initialDiag.cartSha256;
    }
    if (!activeCartridgeId && typeof initialDiag.cartId === "string") {
      activeCartridgeId = initialDiag.cartId;
    }
    captureFrame0Baseline();
    initWatchIfAvailable();
  }

  function latchDirty() {
    pendingFrameDirty = true;
  }

  function countEventsBeforeFrame(frameNum) {
    let n = 0;
    for (let i = 0; i < events.length; i++) {
      if (events[i].frame < frameNum) n += 1;
    }
    return n;
  }

  function pausedStateAtFrame(frameNum) {
    if (frameNum <= 0) return null;
    let state = startedPaused;
    for (let i = 0; i < events.length; i++) {
      const ev = events[i];
      if (ev.frame < frameNum) {
        if (ev.kind === "pause") state = true;
        else if (ev.kind === "resume") state = false;
      }
    }
    return state;
  }

  function isAtInputCap(neededSlots = 1) {
    if (!active) return true;
    if (!isScrubbed) {
      return recordedFrameCount >= frameCap || events.length + neededSlots > eventCap;
    }
    return currentFrame >= frameCap || countEventsBeforeFrame(currentFrame) + neededSlots > eventCap;
  }

  function capturePreCapEndStateIfAtCap(neededSlots = 1) {
    if (!active || !isAtInputCap(neededSlots)) return null;
    // Capture the exact pre-call live end state (at recordedFrameCount when
    // unscrubbed, or at scrubbed currentFrame when isScrubbed) without mutating
    // recording state yet; only consumed if the adapter accepts the call and an
    // event will actually be pushed.
    return captureLiveEndState();
  }

  function freezeAtCap(overrideEndState = null) {
    if (!active) return;
    truncated = true;
    stoppedSnapshot = buildCoreRecordingObject(overrideEndState);
    cachedEndState = stoppedSnapshot.endState;
    active = false;
  }

  function pushEvent(ev) {
    if (!active) return;
    if (events.length >= eventCap) {
      freezeAtCap();
      return;
    }
    events.push(ev);
  }

  function capturePeriodicCheckpoint(frameNum) {
    if (!checkpointsEnabled || effectiveInterval <= 0) return;
    if (frameNum <= 0 || frameNum % effectiveInterval !== 0) return;
    if (checkpoints.length >= VM_REPLAY_MAX_CHECKPOINTS) return;
    if (checkpoints.length > 0 && checkpoints[checkpoints.length - 1].frame === frameNum) return;

    const { stateSha256, envelope, approxBytes } = captureAdapterState(adapter);
    if (approxBytes > 0) {
      lastSnapshotBytes = approxBytes;
      const measuredTier = classifySnapshotTier(approxBytes, isTurnBased);
      currentTierInfo = measuredTier;
      if (!hasExplicitInterval) {
        effectiveInterval = measuredTier.defaultInterval;
      }
      if (!hasExplicitMaxKeyframes) {
        effectiveMaxKeyframes = measuredTier.defaultMaxKeyframes;
      }
    }
    const fbSha256 = hashAdapterFrame(adapter, latchDirty);
    if (!stateSha256 && !fbSha256) return;

    const cpMeta = {
      frame: frameNum,
      stateSha256,
      fbSha256,
      tier: currentTierInfo.tier,
      approxBytes,
    };
    checkpoints.push(cpMeta);
    if (effectiveMaxKeyframes > 0) {
      while (checkpoints.length > effectiveMaxKeyframes) {
        checkpoints.shift();
      }
    }

    if (effectiveMaxKeyframes > 0 && envelope) {
      const kfEntry = {
        frame: frameNum,
        stateSha256,
        fbSha256,
        tier: currentTierInfo.tier,
        approxBytes,
        envelope,
        watchState: evaluator ? evaluator.exportState() : null,
      };
      keyframes.push(kfEntry);
      keyframeByFrame.set(frameNum, kfEntry);
      while (keyframes.length > effectiveMaxKeyframes) {
        const evicted = keyframes.shift();
        keyframeByFrame.delete(evicted.frame);
        evictedKeyframes += 1;
      }
    }
  }

  function collectCurrentTelemetry() {
    if (!activeEnableTelemetry || enableTelemetry === false || telemetryExplicitlyDisabled) {
      return Object.freeze([]);
    }
    return collectAdapterTelemetryEvents(adapter, {
      defaultFrame: currentFrame,
      includeTrace: true,
    });
  }

  function captureLiveEndState() {
    const { stateSha256 } = captureAdapterState(adapter);
    const fbSha256 = hashAdapterFrame(adapter, latchDirty);
    const watchResult = evaluator ? evaluator.finalize() : null;
    const telemetryEvents = collectCurrentTelemetry();
    return {
      finalStateSha256: stateSha256,
      finalFbSha256: fbSha256,
      watchResult,
      telemetryEvents,
    };
  }

  function reconstructInputState(eventList, maxFrameExclusive = currentFrame) {
    const recHeld = new Set();
    const recReleased = new Set();
    let recUnknown = false;
    let recLastJson = null;
    let recLastObj = null;
    const effectiveMaxFrame =
      Number.isSafeInteger(maxFrameExclusive) && maxFrameExclusive >= 0
        ? maxFrameExclusive
        : currentFrame;
    if (isOneShotInput) {
      let curFrame = 0;
      let curPaused = startedPaused;
      const advanceOneShotFramesTo = (nextFrame) => {
        if (curFrame < nextFrame) {
          if (!curPaused) {
            recHeld.clear();
            recReleased.clear();
            recUnknown = false;
            recLastJson = null;
            recLastObj = null;
          }
          curFrame = nextFrame;
        }
      };
      for (let i = 0; i < eventList.length; i++) {
        const ev = eventList[i];
        if (ev.frame >= effectiveMaxFrame) break;
        advanceOneShotFramesTo(ev.frame);
        if (ev.kind === "pause") {
          curPaused = true;
        } else if (ev.kind === "resume") {
          curPaused = false;
        } else if (ev.kind === "keyDown") {
          recHeld.clear();
          recReleased.clear();
          recHeld.add(ev.key);
          recLastJson = null;
          recLastObj = null;
        } else if (ev.kind === "setInput") {
          recHeld.clear();
          recReleased.clear();
          recUnknown = true;
          const clean = cloneSafeJson(ev.input);
          recLastObj = clean;
          recLastJson = canonicalWatchJson(clean);
        } else if (ev.kind === "inputDelta") {
          recHeld.clear();
          recReleased.clear();
          recUnknown = true;
          const base = isPlainObject(recLastObj) ? { ...recLastObj } : {};
          for (const [k, v] of Object.entries(ev.delta)) {
            if (!FORBIDDEN_KEYS.has(k)) base[k] = cloneSafeJson(v);
          }
          recLastObj = base;
          recLastJson = canonicalWatchJson(base);
        } else if (ev.kind === "sendText") {
          recHeld.clear();
          recReleased.clear();
          recLastJson = null;
          recLastObj = null;
        }
      }
      advanceOneShotFramesTo(effectiveMaxFrame);
    } else {
      for (let i = 0; i < eventList.length; i++) {
        const ev = eventList[i];
        if (ev.frame >= effectiveMaxFrame) continue;
        if (ev.kind === "keyDown") {
          recLastJson = null;
          recLastObj = null;
          recReleased.delete(heldKeyTrackId(baseSystemId, ev.key));
          if (!isEdgeTriggeredKeyDown || UXN_BUTTON_KEYS.has(ev.key)) {
            recHeld.add(ev.key);
          }
        } else if (ev.kind === "keyUp") {
          recLastJson = null;
          recLastObj = null;
          const tid = heldKeyTrackId(baseSystemId, ev.key);
          let matchedHeld = false;
          for (const held of Array.from(recHeld)) {
            if (held === ev.key || heldKeyTrackId(baseSystemId, held) === tid) {
              recHeld.delete(held);
              matchedHeld = true;
            }
          }
          if (matchedHeld) {
            if (recUnknown) recReleased.add(tid);
          } else if (recUnknown && !recReleased.has(tid)) {
            recReleased.add(tid);
          }
        } else if (ev.kind === "setInput") {
          recHeld.clear();
          recReleased.clear();
          recUnknown = true;
          const clean = cloneSafeJson(ev.input);
          recLastObj = clean;
          recLastJson = canonicalWatchJson(clean);
        } else if (ev.kind === "inputDelta") {
          recHeld.clear();
          recReleased.clear();
          recUnknown = true;
          const base = isPlainObject(recLastObj) ? { ...recLastObj } : {};
          for (const [k, v] of Object.entries(ev.delta)) {
            if (!FORBIDDEN_KEYS.has(k)) base[k] = cloneSafeJson(v);
          }
          recLastObj = base;
          recLastJson = canonicalWatchJson(base);
        } else if (ev.kind === "sendText") {
          recLastJson = null;
          recLastObj = null;
          if (isChip8Family) {
            recHeld.clear();
            recReleased.clear();
            recUnknown = true;
          }
        }
      }
    }
    return {
      heldKeys: recHeld,
      releasedSinceSetInput: recReleased,
      unknownHeldKeys: recUnknown,
      lastInputJson: recLastJson,
      lastInputObj: recLastObj,
    };
  }

  function truncateRecordingToCurrentFrame() {
    // Discard future events/checkpoints/keyframes past the scrubbed frame so
    // resuming recording from `currentFrame` produces a deterministic timeline.
    events = events.filter((ev) => ev.frame < currentFrame);
    checkpoints = checkpoints.filter((cp) => cp.frame <= currentFrame);
    keyframes = keyframes.filter((kf) => kf.frame <= currentFrame);
    keyframeByFrame = new Map();
    for (const kf of keyframes) {
      keyframeByFrame.set(kf.frame, kf);
    }
    recordedFrameCount = currentFrame;
    truncated = false;
    isScrubbed = false;
    cachedEndState = null;

    // Reconstruct paused-state tracking from retained events
    firstFrameExecuted = currentFrame > 0;
    if (currentFrame === 0) {
      startedPaused = false;
      replayPausedState = false;
    } else {
      replayPausedState = pausedStateAtFrame(currentFrame);
    }

    // Reconstruct held-key & setInput deduplication state from retained events
    const restoredInput = reconstructInputState(events, currentFrame);
    heldKeys = restoredInput.heldKeys;
    releasedSinceSetInput = restoredInput.releasedSinceSetInput;
    unknownHeldKeys = restoredInput.unknownHeldKeys;
    lastInputJson = restoredInput.lastInputJson;
    lastInputObj = restoredInput.lastInputObj;

    // Note: `seekToFrame(currentFrame)` already synced `evaluator` to exact
    // `currentFrame` (preserving 100% of frames `0..currentFrame` watch history),
    // so truncation intentionally preserves `evaluator` untouched!
  }

  function buildCoreRecordingObject(overrideEndState = null) {
    if (!active && stoppedSnapshot) {
      return stoppedSnapshot;
    }
    const endState =
      overrideEndState ?? (isScrubbed && cachedEndState ? cachedEndState : captureLiveEndState());
    const core = {
      schema: VM_REPLAY_SCHEMA,
      systemId: baseSystemId,
      profileId: activeProfileId,
      ...(chip8Tickrate !== undefined ? { chip8Tickrate } : {}),
      cartridgeId: activeCartridgeId || `${baseSystemId}/custom`,
      cartridgeSha256: activeCartridgeSha256 || "0".repeat(64),
      coreWasmSha256: cleanCoreWasmSha256,
      seed: Number.isSafeInteger(seed) && seed >= 0 ? seed : 0,
      enableTelemetry: activeEnableTelemetry,
      ...(startedPaused ? { startPaused: true } : {}),
      totalFrames: recordedFrameCount,
      events: events.map((e) => ({ ...e })),
      checkpoints: checkpoints.map((c) => ({
        frame: c.frame,
        stateSha256: c.stateSha256,
        fbSha256: c.fbSha256,
      })),
      finalStateSha256: endState.finalStateSha256,
      finalFbSha256: endState.finalFbSha256,
      descriptorSha256: resolvedWatch ? resolvedWatch.descriptorSha256 : null,
    };
    const recordingSha256 = computeRecordingSha256(core);
    return { core, recordingSha256, endState };
  }

  function buildRecordingResult() {
    const { core, recordingSha256, endState } = buildCoreRecordingObject();
    return deepFreezeValue({
      ...core,
      finalFrameSha256: core.finalFbSha256,
      recordingSha256,
      truncated,
      watchResult: endState.watchResult,
      telemetryEvents: endState.telemetryEvents,
    });
  }

  function seekToFrame(targetFrame) {
    if (!Number.isSafeInteger(targetFrame) || targetFrame < 0 || targetFrame > recordedFrameCount) {
      return {
        ok: false,
        code: "frame_out_of_range",
        reason: `frameIndex (${String(targetFrame)}) outside [0, ${recordedFrameCount}]`,
      };
    }

    // Preserve true end-of-recording hashes/watch/telemetry before scrubbing away from tip
    if (!isScrubbed) {
      if (active) {
        cachedEndState = captureLiveEndState();
      }
      isScrubbed = true;
    }

    const wasPaused = Boolean(
      typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics()?.paused : false,
    );

    // Binary/reverse scan for nearest retained keyframe <= targetFrame
    let bestKf = null;
    for (let i = keyframes.length - 1; i >= 0; i--) {
      if (keyframes[i].frame <= targetFrame) {
        bestKf = keyframes[i];
        break;
      }
    }

    let startFrame = 0;
    let keyframeUsed = null;
    let restoredOk = false;

    if (bestKf && typeof adapter.restore === "function") {
      try {
        const rRes = adapter.restore(bestKf.envelope);
        if (rRes && rRes.ok) {
          startFrame = bestKf.frame;
          keyframeUsed = bestKf.frame;
          restoredOk = true;
        }
      } catch {
        restoredOk = false;
      }
    }

    if (!restoredOk && typeof adapter.resetSameRom === "function") {
      try {
        const rRes = adapter.resetSameRom({ preserveDisk: false });
        if (rRes && rRes.ok) {
          let matchesBaseline = true;
          if (frame0Envelope && typeof adapter.restore === "function") {
            if (frame0StateSha256) {
              const { stateSha256: postResetState } = captureAdapterState(adapter);
              if (postResetState !== frame0StateSha256) matchesBaseline = false;
            }
            if (matchesBaseline && frame0FbSha256) {
              const postResetFb = hashAdapterFrame(adapter, latchDirty);
              if (postResetFb !== frame0FbSha256) matchesBaseline = false;
            }
          }
          if (matchesBaseline) {
            restoredOk = true;
            startFrame = 0;
            keyframeUsed = null;
          }
        }
      } catch {
        restoredOk = false;
      }
    }

    if (!restoredOk && frame0Envelope && typeof adapter.restore === "function") {
      try {
        const r0 = adapter.restore(frame0Envelope);
        if (r0 && r0.ok) {
          restoredOk = true;
          startFrame = 0;
          keyframeUsed = null;
        }
      } catch {
        restoredOk = false;
      }
    }

    if (!restoredOk) {
      return {
        ok: false,
        code: typeof adapter.resetSameRom === "function" ? "reset_failed" : "reset_unavailable",
        reason:
          typeof adapter.resetSameRom === "function"
            ? "adapter.resetSameRom() failed during seek"
            : "adapter does not support resetSameRom() for frame-0 seek",
      };
    }

    // Reconstruct inputDelta baseline & held-key state for events strictly before startFrame (pure JS)
    const inputStateBox = { lastObj: null };
    const heldAtStart = new Set();
    let sawSetInputBeforeStart = false;
    let pausedAtStart = startedPaused;
    let evIdx = 0;
    while (evIdx < events.length && events[evIdx].frame < startFrame) {
      const ev = events[evIdx++];
      if (ev.kind === "pause") {
        pausedAtStart = true;
      } else if (ev.kind === "resume") {
        pausedAtStart = false;
      } else if (ev.kind === "setInput") {
        sawSetInputBeforeStart = true;
        heldAtStart.clear();
        const c = cloneSafeJson(ev.input);
        inputStateBox.lastObj = isPlainObject(c) ? c : null;
        if (isChip8Family && Array.isArray(inputStateBox.lastObj?.keys)) {
          for (let k = 0; k < 16 && k < inputStateBox.lastObj.keys.length; k++) {
            if (inputStateBox.lastObj.keys[k]) {
              heldAtStart.add(k.toString(16));
            }
          }
        }
      } else if (ev.kind === "inputDelta") {
        sawSetInputBeforeStart = true;
        heldAtStart.clear();
        const base = isPlainObject(inputStateBox.lastObj) ? { ...inputStateBox.lastObj } : {};
        for (const [k, v] of Object.entries(ev.delta)) {
          if (!FORBIDDEN_KEYS.has(k)) base[k] = cloneSafeJson(v);
        }
        inputStateBox.lastObj = base;
        if (isChip8Family && Array.isArray(inputStateBox.lastObj?.keys)) {
          for (let k = 0; k < 16 && k < inputStateBox.lastObj.keys.length; k++) {
            if (inputStateBox.lastObj.keys[k]) {
              heldAtStart.add(k.toString(16));
            }
          }
        }
      } else if (ev.kind === "keyDown") {
        sawSetInputBeforeStart = false;
        inputStateBox.lastObj = null;
        heldAtStart.add(isChip8Family ? String(ev.key).trim().toLowerCase() : ev.key);
      } else if (ev.kind === "keyUp") {
        sawSetInputBeforeStart = false;
        inputStateBox.lastObj = null;
        heldAtStart.delete(isChip8Family ? String(ev.key).trim().toLowerCase() : ev.key);
      } else if (ev.kind === "sendText") {
        sawSetInputBeforeStart = false;
        inputStateBox.lastObj = null;
        if (isChip8Family && typeof ev.text === "string") {
          const parsed = parseAllowedChip8SendText(ev.text);
          if (parsed?.kind === "KeyDown") {
            heldAtStart.add(parsed.hexKey);
          } else if (parsed?.kind === "KeyUp") {
            heldAtStart.delete(parsed.hexKey);
          }
        }
      }
    }

    // Sync CHIP-8 adapter JS key mask after keyframe restore (restore() reloads WASM
    // keys but leaves adapter-local wasmKeyMask stale across keyframe boundaries).
    if (
      keyframeUsed !== null &&
      isChip8Family &&
      typeof adapter.setInput === "function"
    ) {
      if (sawSetInputBeforeStart && Array.isArray(inputStateBox.lastObj?.keys)) {
        adapter.setInput(cloneSafeJson(inputStateBox.lastObj));
      } else {
        const keys = new Array(16).fill(false);
        for (const k of heldAtStart) {
          if (typeof k === "string" && /^[0-9a-fA-F]$/.test(k.trim())) {
            keys[parseInt(k.trim(), 16)] = true;
          }
        }
        adapter.setInput({ keys });
      }
    }

    // Sync watch evaluator to exact startFrame state (from keyframe or frame 0 baseline)
    if (resolvedWatch) {
      try {
        if (!evaluator) {
          evaluator = createWatchEvaluator(resolvedWatch, adapter, {
            registry,
            cartSlug: activeCartridgeId,
          });
        }
        if (keyframeUsed !== null && bestKf?.watchState) {
          evaluator.importState(bestKf.watchState);
        } else if (startFrame === 0 && frame0WatchState) {
          evaluator.importState(frame0WatchState);
        } else {
          evaluator = createWatchEvaluator(resolvedWatch, adapter, {
            registry,
            cartSlug: activeCartridgeId,
          });
          evaluator.sample(startFrame);
        }
      } catch {
        evaluator = null;
      }
    }

    // Synchronize adapter pause state at startFrame to match recorded timeline during fast-forward
    // or when replaying trailing events at the recorded tip.
    if (
      startFrame < targetFrame ||
      (targetFrame === recordedFrameCount &&
        evIdx < events.length &&
        events[evIdx].frame === recordedFrameCount)
    ) {
      const postRestoreDiag =
        typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
      if (pausedAtStart) {
        if (postRestoreDiag?.paused !== true && typeof adapter.pause === "function") {
          adapter.pause();
        }
      } else if (postRestoreDiag?.paused === true && typeof adapter.resume === "function") {
        adapter.resume();
      }
    }

    let fastForwardedFrames = 0;
    for (let f = startFrame; f < targetFrame; f++) {
      while (evIdx < events.length && events[evIdx].frame === f) {
        const ev = events[evIdx++];
        const applyRes = applyInputEventToAdapter(adapter, ev, inputStateBox, { isChip8Family });
        if (applyRes && applyRes.ok === false) {
          return applyRes;
        }
        if (ev.kind === "sendText" && evaluator) {
          evaluator.sample(ev.frame);
        }
      }
      const fr = adapter.runFrame();
      if (fr && fr.ok === false) {
        return {
          ok: false,
          code: fr.code || "seek_frame_failed",
          reason: fr.reason || `adapter.runFrame() failed at frame ${f}`,
        };
      }
      if (evaluator) {
        evaluator.sample(f + 1);
      }
      fastForwardedFrames += 1;
    }

    // If seeking back to the recorded tip, replay any trailing events stamped at recordedFrameCount
    if (targetFrame === recordedFrameCount) {
      while (evIdx < events.length && events[evIdx].frame === recordedFrameCount) {
        const ev = events[evIdx++];
        const applyRes = applyInputEventToAdapter(adapter, ev, inputStateBox, { isChip8Family });
        if (applyRes && applyRes.ok === false) {
          return applyRes;
        }
        if (ev.kind === "sendText" && evaluator) {
          evaluator.sample(ev.frame);
        }
      }
    }

    if (wasPaused && typeof adapter.pause === "function") {
      adapter.pause();
    } else if (!wasPaused && typeof adapter.resume === "function") {
      const endDiag =
        typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
      if (endDiag?.paused === true) {
        adapter.resume();
      }
    }

    currentFrame = targetFrame;
    pendingFrameDirty = true;
    if (targetFrame === recordedFrameCount) {
      isScrubbed = false;
    }

    const { stateSha256 } = captureAdapterState(adapter);
    const fbSha256 = hashAdapterFrame(adapter, latchDirty);
    return {
      ok: true,
      frame: targetFrame,
      frameIndex: targetFrame,
      keyframeUsed,
      restoredFromKeyframe: keyframeUsed,
      fastForwardedFrames,
      stateSha256,
      fbSha256,
    };
  }

  const wrapped = Object.create(null);
  for (const key of Object.keys(adapter)) {
    const val = adapter[key];
    wrapped[key] = typeof val === "function" ? (...args) => val.apply(adapter, args) : val;
  }

  wrapped.load = (bytes, meta) => {
    const metaObj = meta && typeof meta === "object" ? meta : null;
    const explicitDisable = enableTelemetry === false || metaObj?.enableTelemetry === false;
    let mergedMeta = meta;
    if (explicitDisable) {
      mergedMeta = {
        ...(metaObj || {}),
        enableTelemetry: false,
        ...(metaObj && metaObj.quirks && typeof metaObj.quirks === "object"
          ? { quirks: { ...metaObj.quirks, idTelemetryV1: false } }
          : {}),
      };
    } else if (enableTelemetry === true) {
      mergedMeta = { ...(metaObj || {}), enableTelemetry: true };
    }
    const res = adapter.load(bytes, mergedMeta);
    if (res && res.ok) {
      const digest =
        typeof res.digest === "string" && SHA256_RE.test(res.digest)
          ? res.digest
          : bytes instanceof Uint8Array
            ? sha256Hex(bytes)
            : optCartridgeSha256;
      const cartId =
        (mergedMeta && typeof mergedMeta === "object" && typeof mergedMeta.cartId === "string" && mergedMeta.cartId) ||
        optCartridgeId ||
        `${baseSystemId}/${(digest || "00000000").slice(0, 12)}`;
      const metaQuirkTel = Boolean(
        mergedMeta &&
          typeof mergedMeta === "object" &&
          mergedMeta.quirks &&
          typeof mergedMeta.quirks === "object" &&
          mergedMeta.quirks.idTelemetryV1 === true,
      );
      const telOn =
        enableTelemetry === false || mergedMeta?.enableTelemetry === false
          ? false
          : mergedMeta?.enableTelemetry !== undefined
            ? Boolean(mergedMeta.enableTelemetry)
            : Boolean(enableTelemetry || metaQuirkTel);
      telemetryExplicitlyDisabled = explicitDisable;
      // A shared CHIP-8 adapter can change profile on each accepted load.
      // A rejected load must leave the previous recording untouched.
      activeProfileId = isChip8Family && isChip8System(res.profileId) ? res.profileId : baseProfileId;
      // Existing v1 recordings without an explicit cartridge rate keep their original hash.
      chip8Tickrate = isChip8Family && mergedMeta?.tickrate !== undefined &&
        Number.isInteger(res.tickrate) ? res.tickrate : undefined;
      resetRecordingSession({ sha256: digest, cartId, telemetryEnabled: telOn });
    }
    return res;
  };

  wrapped.resetSameRom = (...args) => {
    const res = adapter.resetSameRom(...args);
    if (res && res.ok) {
      resetRecordingSession({
        sha256: activeCartridgeSha256,
        cartId: activeCartridgeId,
        telemetryEnabled: activeEnableTelemetry,
      });
    }
    return res;
  };

  wrapped.eject = () => {
    active = false;
    evaluator = null;
    frame0WatchState = null;
    pendingFrameDirty = false;
    isScrubbed = false;
    cachedEndState = null;
    stoppedSnapshot = null;
    heldKeys.clear();
    releasedSinceSetInput.clear();
    unknownHeldKeys = false;
    lastInputJson = null;
    lastInputObj = null;
    return adapter.eject();
  };

  wrapped.restore = (env) => {
    const res = adapter.restore(env);
    if (res && res.ok) {
      pendingFrameDirty = true;
      heldKeys.clear();
      releasedSinceSetInput.clear();
      unknownHeldKeys = true;
      lastInputJson = null;
      lastInputObj = null;
    }
    return res;
  };

  // Per-system hardware button alias equivalence classes so alias releases
  // (e.g. keyDown("Z")+keyUp("z"), keyDown(" ")+keyUp("z"), keyDown("ArrowLeft")+keyUp("a"))
  // are ALWAYS recorded while genuinely unheld non-alias keyUp calls remain deduplicated.
  const SYSTEM_KEY_ALIASES = {
    wasm4: { z: "btn:1", " ": "btn:1", Enter: "btn:1", x: "btn:2" },
    nes: { z: "btn:a", " ": "btn:a", x: "btn:b" },
    gb: {
      ArrowRight: "btn:r", d: "btn:r", KeyD: "btn:r",
      ArrowLeft: "btn:l", a: "btn:l", KeyA: "btn:l",
      ArrowUp: "btn:u", w: "btn:u", KeyW: "btn:u",
      ArrowDown: "btn:d", s: "btn:d", KeyS: "btn:d",
      z: "btn:a", KeyZ: "btn:a", j: "btn:a", KeyJ: "btn:a", " ": "btn:a", Space: "btn:a",
      x: "btn:b", KeyX: "btn:b", k: "btn:b", KeyK: "btn:b",
      Shift: "btn:sel", ShiftLeft: "btn:sel", ShiftRight: "btn:sel", Backspace: "btn:sel",
      Enter: "btn:st", Return: "btn:st",
    },
    gbc: {
      ArrowRight: "btn:r", d: "btn:r", KeyD: "btn:r",
      ArrowLeft: "btn:l", a: "btn:l", KeyA: "btn:l",
      ArrowUp: "btn:u", w: "btn:u", KeyW: "btn:u",
      ArrowDown: "btn:d", s: "btn:d", KeyS: "btn:d",
      z: "btn:a", KeyZ: "btn:a", j: "btn:a", KeyJ: "btn:a", " ": "btn:a", Space: "btn:a",
      x: "btn:b", KeyX: "btn:b", k: "btn:b", KeyK: "btn:b",
      Shift: "btn:sel", ShiftLeft: "btn:sel", ShiftRight: "btn:sel", Backspace: "btn:sel",
      Enter: "btn:st", Return: "btn:st",
    },
    pico8: { z: "btn:4", c: "btn:4", n: "btn:4", x: "btn:5", v: "btn:5", m: "btn:5" },
    liko12: { Enter: "btn:7", " ": "btn:7" },
    "lowres-nx": { z: "btn:a", " ": "btn:a", x: "btn:b", Enter: "btn:b" },
    uxn: { Control: "btn:a", z: "btn:a", Alt: "btn:b", x: "btn:b" },
    dos: {
      ArrowUp: "btn:u", w: "btn:u",
      ArrowDown: "btn:d", s: "btn:d",
      ArrowLeft: "btn:l", a: "btn:l",
      ArrowRight: "btn:r", d: "btn:r",
      z: "btn:a", " ": "btn:a",
    },
    "makecode-arcade": {
      ArrowUp: "btn:u", w: "btn:u",
      ArrowDown: "btn:d", s: "btn:d",
      ArrowLeft: "btn:l", a: "btn:l",
      ArrowRight: "btn:r", d: "btn:r",
      z: "btn:a", " ": "btn:a",
      x: "btn:b", Enter: "btn:b",
    },
    zzt: {
      ArrowUp: "btn:u", w: "btn:u",
      ArrowDown: "btn:d", s: "btn:d",
      ArrowLeft: "btn:l", a: "btn:l",
      ArrowRight: "btn:r", d: "btn:r",
    },
  };

  function heldKeyTrackId(sysId, normKey) {
    const lower = normKey.length === 1 ? normKey.toLowerCase() : normKey;
    const aliases = SYSTEM_KEY_ALIASES[sysId];
    if (aliases) {
      if (Object.hasOwn(aliases, normKey)) return aliases[normKey];
      if (Object.hasOwn(aliases, lower)) return aliases[lower];
    }
    return lower;
  }

  const PYXEL_NUM_TO_DOM_KEY = {
    8: "Backspace",
    9: "Tab",
    13: "Enter",
    27: "Escape",
    32: " ",
    0x4000004f: "ArrowRight",
    0x40000050: "ArrowLeft",
    0x40000051: "ArrowDown",
    0x40000052: "ArrowUp",
  };

  function normalizeRecordedKey(key) {
    if (typeof key === "string") {
      if (key.length === 0 || key.length > 64) return null;
      if (isChip8Family) {
        const trimmed = key.trim();
        if (/^[0-9a-fA-F]$/.test(trimmed)) {
          return trimmed.toLowerCase();
        }
      }
      return key;
    }
    if (typeof key === "number" && Number.isSafeInteger(key)) {
      if (isChip8Family && key >= 0 && key <= 15) {
        return key.toString(16);
      }
      if (baseSystemId === "pyxel") {
        if (Object.hasOwn(PYXEL_NUM_TO_DOM_KEY, key)) {
          return PYXEL_NUM_TO_DOM_KEY[key];
        }
        // Only map codes that round-trip identically through pyxel.mjs mapDomKey
        // (ASCII 33..64 and 91..122; 65..90 uppercase would lowercase to 97..122).
        if ((key >= 33 && key <= 64) || (key >= 91 && key <= 122)) {
          return String.fromCharCode(key);
        }
        const tagged = `pyxel:${key}`;
        return tagged.length <= 64 ? tagged : null;
      }
      const s = String(key);
      return s.length > 0 && s.length <= 64 ? s : null;
    }
    return null;
  }

  if (typeof adapter.keyDown === "function") {
    wrapped.keyDown = (key) => {
      const preNormKey = active ? normalizeRecordedKey(key) : null;
      let preWouldPush = false;
      if (active && preNormKey !== null) {
        if (isEdgeTriggeredKeyDown) {
          preWouldPush = true;
        } else {
          const targetHeld = isScrubbed
            ? reconstructInputState(events, currentFrame).heldKeys
            : heldKeys;
          if (isOneShotInput) {
            const tid = heldKeyTrackId(baseSystemId, preNormKey);
            let alreadyPending = false;
            for (const held of targetHeld) {
              if (held === preNormKey || heldKeyTrackId(baseSystemId, held) === tid) {
                alreadyPending = true;
                break;
              }
            }
            preWouldPush = !alreadyPending;
          } else {
            preWouldPush = !targetHeld.has(preNormKey);
          }
        }
      }
      const preCapEndState = preWouldPush ? capturePreCapEndStateIfAtCap(1) : null;
      const res = adapter.keyDown(key);
      const keyOk = res !== false && (!res || res.ok !== false);
      if (active && keyOk && preNormKey !== null && preWouldPush) {
        if (preCapEndState !== null || isAtInputCap(1)) {
          if (isScrubbed) truncateRecordingToCurrentFrame();
          freezeAtCap(preCapEndState);
          return res;
        }
        if (isScrubbed) truncateRecordingToCurrentFrame();
        lastInputJson = null;
        lastInputObj = null;
        const tid = heldKeyTrackId(baseSystemId, preNormKey);
        releasedSinceSetInput.delete(tid);
        if (isEdgeTriggeredKeyDown) {
          if (UXN_BUTTON_KEYS.has(preNormKey)) {
            heldKeys.add(preNormKey);
          }
          pushEvent({ frame: recordedFrameCount, kind: "keyDown", key: preNormKey });
        } else if (isOneShotInput) {
          heldKeys.clear();
          heldKeys.add(preNormKey);
          pushEvent({ frame: recordedFrameCount, kind: "keyDown", key: preNormKey });
        } else {
          heldKeys.add(preNormKey);
          pushEvent({ frame: recordedFrameCount, kind: "keyDown", key: preNormKey });
        }
      }
      return res;
    };
  }

  if (typeof adapter.keyUp === "function") {
    wrapped.keyUp = (key) => {
      const preNormKey = active && !isOneShotInput ? normalizeRecordedKey(key) : null;
      let preWouldPush = false;
      if (active && !isOneShotInput && preNormKey !== null) {
        if (isEdgeTriggeredKeyDown) {
          preWouldPush = true;
        } else {
          const targetState = isScrubbed
            ? reconstructInputState(events, currentFrame)
            : { heldKeys, releasedSinceSetInput, unknownHeldKeys };
          const tid = heldKeyTrackId(baseSystemId, preNormKey);
          for (const held of targetState.heldKeys) {
            if (held === preNormKey || heldKeyTrackId(baseSystemId, held) === tid) {
              preWouldPush = true;
              break;
            }
          }
          if (!preWouldPush && targetState.unknownHeldKeys && !targetState.releasedSinceSetInput.has(tid)) {
            preWouldPush = true;
          }
        }
      }
      const preCapEndState = preWouldPush ? capturePreCapEndStateIfAtCap(1) : null;
      const res = adapter.keyUp(key);
      const keyOk = res !== false && (!res || res.ok !== false);
      const rawNormKey = normalizeRecordedKey(key);
      if (active && !isOneShotInput && keyOk && rawNormKey !== null) {
        if (preWouldPush) {
          if (preCapEndState !== null || isAtInputCap(1)) {
            if (isScrubbed) truncateRecordingToCurrentFrame();
            freezeAtCap(preCapEndState);
            return res;
          }
          if (isScrubbed) truncateRecordingToCurrentFrame();
          lastInputJson = null;
          lastInputObj = null;
          const tid = heldKeyTrackId(baseSystemId, rawNormKey);
          let matchedHeld = false;
          for (const held of Array.from(heldKeys)) {
            if (held === rawNormKey || heldKeyTrackId(baseSystemId, held) === tid) {
              heldKeys.delete(held);
              matchedHeld = true;
            }
          }
          if (isEdgeTriggeredKeyDown) {
            if (unknownHeldKeys) releasedSinceSetInput.add(tid);
            pushEvent({ frame: recordedFrameCount, kind: "keyUp", key: rawNormKey });
          } else if (matchedHeld) {
            if (unknownHeldKeys) releasedSinceSetInput.add(tid);
            pushEvent({ frame: recordedFrameCount, kind: "keyUp", key: rawNormKey });
          } else if (unknownHeldKeys && !releasedSinceSetInput.has(tid)) {
            releasedSinceSetInput.add(tid);
            pushEvent({ frame: recordedFrameCount, kind: "keyUp", key: rawNormKey });
          }
        }
      } else if (active && !isOneShotInput && !keyOk && !isScrubbed && rawNormKey !== null) {
        const tid = heldKeyTrackId(baseSystemId, rawNormKey);
        for (const held of Array.from(heldKeys)) {
          if (held === rawNormKey || heldKeyTrackId(baseSystemId, held) === tid) {
            heldKeys.delete(held);
          }
        }
      }
      return res;
    };
  }

  if (typeof adapter.setInput === "function") {
    wrapped.setInput = (input) => {
      let preClean = null;
      let preCanon = null;
      let preWouldPush = false;
      if (active) {
        try {
          preClean = cloneSafeJson(input);
          preCanon = canonicalWatchJson(preClean);
          const targetLastJson = isScrubbed
            ? reconstructInputState(events, currentFrame).lastInputJson
            : lastInputJson;
          preWouldPush = preCanon !== targetLastJson;
        } catch {
          preWouldPush = true;
        }
      }
      const preCapEndState = preWouldPush ? capturePreCapEndStateIfAtCap(1) : null;
      const res = adapter.setInput(input);
      if (active && res !== false && (!res || res.ok !== false)) {
        const clean = preCanon !== null ? preClean : cloneSafeJson(input);
        const canon = preCanon !== null ? preCanon : canonicalWatchJson(clean);
        const targetLastJson = isScrubbed
          ? reconstructInputState(events, currentFrame).lastInputJson
          : lastInputJson;
        if (canon !== targetLastJson) {
          if (preCapEndState !== null || isAtInputCap(1)) {
            if (isScrubbed) truncateRecordingToCurrentFrame();
            freezeAtCap(preCapEndState);
            return res;
          }
          if (isScrubbed) truncateRecordingToCurrentFrame();
          heldKeys.clear();
          releasedSinceSetInput.clear();
          unknownHeldKeys = true;
          if (isPlainObject(lastInputObj) && isPlainObject(clean)) {
            const prevKeys = Object.keys(lastInputObj);
            const nextKeys = Object.keys(clean);
            const sameKeySet =
              prevKeys.length === nextKeys.length &&
              prevKeys.every((k) => Object.hasOwn(clean, k));
            if (sameKeySet && nextKeys.length > 0) {
              const delta = {};
              let changedCount = 0;
              for (const k of nextKeys) {
                if (canonicalWatchJson(lastInputObj[k]) !== canonicalWatchJson(clean[k])) {
                  delta[k] = clean[k];
                  changedCount += 1;
                }
              }
              if (changedCount > 0 && changedCount < nextKeys.length) {
                pushEvent({ frame: recordedFrameCount, kind: "inputDelta", delta });
              } else if (changedCount > 0) {
                pushEvent({ frame: recordedFrameCount, kind: "setInput", input: clean });
              }
            } else {
              pushEvent({ frame: recordedFrameCount, kind: "setInput", input: clean });
            }
          } else {
            pushEvent({ frame: recordedFrameCount, kind: "setInput", input: clean });
          }
          lastInputJson = canon;
          lastInputObj = clean;
        }
      }
      return res;
    };
  }

  if (typeof adapter.sendText === "function") {
    wrapped.sendText = (text) => {
      let parsedChip8 = null;
      if (isChip8Family) {
        parsedChip8 = parseAllowedChip8SendText(text);
        if (parsedChip8 === null) {
          return {
            ok: false,
            code: "disallowed_send_text",
            reason: "CHIP-8 recorded sendText only permits KeyDown and KeyUp commands",
          };
        }
      }
      const boundedText =
        parsedChip8 !== null
          ? parsedChip8.canonicalText
          : typeof text === "string"
            ? text.slice(0, VM_REPLAY_MAX_TEXT_LEN)
            : text;
      const preDiag =
        active && typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
      const willNeedResume =
        active &&
        typeof boundedText === "string" &&
        preDiag?.paused !== true &&
        (isScrubbed
          ? currentFrame > 0 && pausedStateAtFrame(currentFrame) === true
          : firstFrameExecuted && replayPausedState === true);
      const neededSlots = willNeedResume ? 2 : 1;
      const preCapEndState =
        active && typeof boundedText === "string"
          ? capturePreCapEndStateIfAtCap(neededSlots)
          : null;
      const res = adapter.sendText(boundedText);
      if (active && res && res.ok && typeof boundedText === "string") {
        if (preCapEndState !== null || isAtInputCap(neededSlots)) {
          if (isScrubbed) truncateRecordingToCurrentFrame();
          freezeAtCap(preCapEndState);
          return res;
        }
        if (isScrubbed) truncateRecordingToCurrentFrame();
        if (firstFrameExecuted && replayPausedState === true && preDiag?.paused !== true) {
          pushEvent({ frame: recordedFrameCount, kind: "resume" });
          if (!active) return res;
          replayPausedState = false;
        } else if (!firstFrameExecuted && preDiag?.paused !== true) {
          firstFrameExecuted = true;
          startedPaused = false;
          replayPausedState = false;
        }
        pushEvent({
          frame: recordedFrameCount,
          kind: "sendText",
          text: boundedText,
        });
        if (active) {
          lastInputJson = null;
          lastInputObj = null;
          if (isOneShotInput || isChip8Family) {
            heldKeys.clear();
            releasedSinceSetInput.clear();
            if (isChip8Family) unknownHeldKeys = true;
          }
        }
        pendingFrameDirty = true;
        if (evaluator) evaluator.sample(recordedFrameCount);
      }
      return res;
    };
  }

  // Both operations run while paused on CHIP-8. Preserve their distinction,
  // order and pause edges, including trailing events with no following frame.
  for (const kind of ["step", "tickTimer"]) {
    const timer = kind === "tickTimer";
    if ((timer && !isChip8Family) || typeof adapter[kind] !== "function") continue;
    wrapped[kind] = (...args) => {
      const preDiag =
        active && typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
      const prePaused = preDiag?.paused === true;
      const preInstructionStep = preDiag?.instructionStep === true;
      const previousPause = isScrubbed
        ? currentFrame > 0 ? pausedStateAtFrame(currentFrame) : null
        : firstFrameExecuted ? replayPausedState : null;
      const toggle = active && preInstructionStep && previousPause !== null &&
        previousPause !== prePaused && (isChip8Family || !prePaused);
      const neededSlots = toggle ? 2 : 1;
      const preCapEndState =
        active && preInstructionStep ? capturePreCapEndStateIfAtCap(neededSlots) : null;
      const res = adapter[kind](...args);
      const didStep = Boolean(res && res.ok && res.ran !== false);
      if (active && didStep) {
        const diag = typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
        if (diag?.instructionStep === true) {
          const count = timer ? res.ticked : res.stepped;
          const maxCount = timer ? 600 : 10_000;
          const delta = Number.isSafeInteger(count) && count > 0 ? Math.min(count, maxCount) : 1;
          const prev = !isScrubbed && events.length > 0 ? events[events.length - 1] : null;
          const canCoalesce = Boolean(
            !isScrubbed &&
              !toggle &&
              recordedFrameCount < frameCap &&
              prev &&
              prev.kind === kind &&
              prev.frame === recordedFrameCount &&
              (prev.count ?? 1) + delta <= maxCount,
          );
          if (!canCoalesce && (preCapEndState !== null || isAtInputCap(neededSlots))) {
            if (isScrubbed) truncateRecordingToCurrentFrame();
            freezeAtCap(preCapEndState);
            return res;
          }
          if (isScrubbed) truncateRecordingToCurrentFrame();
          if (toggle) {
            pushEvent({ frame: recordedFrameCount, kind: prePaused ? "pause" : "resume" });
            if (!active) return res;
            replayPausedState = prePaused;
          } else if (!firstFrameExecuted && (isChip8Family || !prePaused)) {
            firstFrameExecuted = true;
            startedPaused = prePaused;
            replayPausedState = prePaused;
          }
          if (canCoalesce) {
            prev.count = (prev.count ?? 1) + delta;
          } else {
            pushEvent({ frame: recordedFrameCount, kind, ...(delta === 1 ? {} : { count: delta }) });
          }
        }
        pendingFrameDirty = true;
      }
      return res;
    };
  }

  wrapped.runFrame = (...args) => {
    const preDiag = typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
    const prePaused = preDiag?.paused === true;
    const forceFlag = Boolean(args[0] && typeof args[0] === "object" && args[0].force);
    const predictedEffectiveFramePaused = prePaused && !(isChip8Family && forceFlag);
    const preRunAtCap =
      active &&
      preDiag?.loaded !== false &&
      (!isScrubbed
        ? recordedFrameCount >= frameCap ||
          (firstFrameExecuted &&
            predictedEffectiveFramePaused !== replayPausedState &&
            events.length >= eventCap)
        : currentFrame >= frameCap ||
          (currentFrame > 0 &&
            predictedEffectiveFramePaused !== pausedStateAtFrame(currentFrame) &&
            countEventsBeforeFrame(currentFrame) >= eventCap));
    const preRunCapEndState = preRunAtCap ? captureLiveEndState() : null;
    const res = adapter.runFrame(...args);
    const didRun = preDiag?.loaded !== false && (!res || res.ok !== false);
    if (active && didRun) {
      const effectiveFramePaused =
        prePaused &&
        (!(isChip8Family && forceFlag) ||
          res?.paused === true ||
          res?.skipped === true ||
          res?.ran === false);
      const targetFrame = isScrubbed ? currentFrame : recordedFrameCount;
      const targetPaused = isScrubbed
        ? pausedStateAtFrame(currentFrame)
        : firstFrameExecuted
          ? replayPausedState
          : null;
      const targetEventCount = isScrubbed ? countEventsBeforeFrame(currentFrame) : events.length;
      const needsPauseToggle = targetPaused !== null && effectiveFramePaused !== targetPaused;
      if (targetFrame >= frameCap || (needsPauseToggle && targetEventCount >= eventCap)) {
        if (isScrubbed) truncateRecordingToCurrentFrame();
        freezeAtCap(preRunCapEndState);
        return res;
      }
      if (isScrubbed) {
        truncateRecordingToCurrentFrame();
      }
      if (recordedFrameCount < frameCap) {
        if (!firstFrameExecuted) {
          firstFrameExecuted = true;
          startedPaused = effectiveFramePaused;
          replayPausedState = effectiveFramePaused;
        } else if (effectiveFramePaused !== replayPausedState) {
          pushEvent({
            frame: recordedFrameCount,
            kind: effectiveFramePaused ? "pause" : "resume",
          });
          if (!active) return res;
          replayPausedState = effectiveFramePaused;
        }
        recordedFrameCount += 1;
        currentFrame = recordedFrameCount;
        if (isOneShotInput && !effectiveFramePaused) {
          heldKeys.clear();
          releasedSinceSetInput.clear();
          unknownHeldKeys = false;
          lastInputJson = null;
          lastInputObj = null;
        }
        const diagAfter = typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
        if (diagAfter?.frameDirty === true) {
          pendingFrameDirty = true;
        }
        if (evaluator) {
          evaluator.sample(recordedFrameCount);
        }
        capturePeriodicCheckpoint(recordedFrameCount);
      } else {
        freezeAtCap(preRunCapEndState);
      }
    }
    return res;
  };

  // Preserve `dirty` flag across internal checkpoint framebuffer hashing on all 9 clearing adapters
  if (typeof adapter.getFrame === "function") {
    wrapped.getFrame = () => {
      const fr = adapter.getFrame();
      if (!fr || typeof fr !== "object") {
        pendingFrameDirty = false;
        return fr;
      }
      const dirty = Boolean(fr.dirty || pendingFrameDirty);
      pendingFrameDirty = false;
      return dirty === fr.dirty ? fr : { ...fr, dirty };
    };
  }

  if (typeof adapter.getDiagnostics === "function") {
    wrapped.getDiagnostics = () => {
      const diag = adapter.getDiagnostics();
      if (pendingFrameDirty && diag && typeof diag === "object" && diag.frameDirty === false) {
        return { ...diag, frameDirty: true };
      }
      return diag;
    };
  }

  // Contract #2 required methods
  wrapped.getReplayRecording = () => buildRecordingResult();

  wrapped.exportReplayJson = () => {
    const { core, recordingSha256 } = buildCoreRecordingObject();
    return canonicalWatchJson({
      ...core,
      recordingSha256,
    });
  };

  wrapped.listCheckpoints = () =>
    deepFreezeValue(
      checkpoints.map((c) => ({
        frame: c.frame,
        stateSha256: c.stateSha256,
        fbSha256: c.fbSha256,
        frameSha256: c.fbSha256,
        hasKeyframe: keyframeByFrame.has(c.frame),
        tier: c.tier,
        approxBytes: c.approxBytes,
      })),
    );

  wrapped.seekToFrame = (frameIndex) => seekToFrame(frameIndex);

  wrapped.getLiveWatchHud = () => (evaluator ? evaluator.getLiveHud() : null);

  wrapped.getTelemetryEvents = () => collectCurrentTelemetry();

  // Compatibility aliases & diagnostics
  wrapped.stopRecording = () => {
    if (active) {
      stoppedSnapshot = buildCoreRecordingObject();
      cachedEndState = stoppedSnapshot.endState;
      active = false;
    }
    return buildRecordingResult();
  };

  wrapped.getRecordingPreview = () => buildRecordingResult();

  wrapped.getLiveHud = () => (evaluator ? evaluator.getLiveHud() : null);

  wrapped.getKeyframeStats = () =>
    Object.freeze({
      tier: currentTierInfo.tier,
      keyframeInterval: effectiveInterval,
      maxKeyframes: effectiveMaxKeyframes,
      checkpointsCount: checkpoints.length,
      retainedKeyframes: keyframes.length,
      evictedKeyframes,
      lastSnapshotBytes,
    });

  wrapped.getReplayMetadata = () => adapterReplayMetadata;

  wrapped.getCanonicalBoardId = (cartSlug) =>
    resolveAdapterCanonicalBoardId(cartSlug !== undefined ? cartSlug : activeCartridgeId);

  wrapped.unwrap = () => adapter;

  return wrapped;
}

/**
 * Deterministically replay a recorded `id.vm-replay/v1` session on a fresh
 * VM adapter, verifying cartridge digest, periodic checkpoint hashes
 * (`stateSha256` & `fbSha256`), final state/framebuffer hashes, Option 1
 * watch invariants/boards, and Option 3 telemetry events.
 */
export function replayVmRecording({
  adapter,
  romBytes,
  recording,
  watchDescriptor = null,
  maxFrames = VM_REPLAY_DEFAULT_MAX_FRAMES,
  maxSteps = undefined,
  verifyCheckpoints = true,
  coreWasmBytes = null,
  coreWasmModule = null,
  registry = undefined,
  maxWallMs = 15_000,
  loadMeta = null,
  enableTelemetry = undefined,
} = {}) {
  const t0 = nowMs();
  const fail = (code, reason, extra = {}) => ({
    ok: false,
    code,
    reason,
    totalFrames: extra.totalFrames ?? 0,
    finalStateSha256: extra.finalStateSha256 ?? null,
    finalFbSha256: extra.finalFbSha256 ?? null,
    finalFrameSha256: extra.finalFbSha256 ?? null,
    checkpointsVerified: extra.checkpointsVerified ?? 0,
    watchResult: extra.watchResult ?? null,
    telemetryEvents: extra.telemetryEvents ?? [],
    ...(extra.mismatch ? { mismatch: extra.mismatch } : {}),
    verified: false,
    trust: "unverified",
    elapsedMs: Math.round((nowMs() - t0) * 100) / 100,
  });

  if (!adapter || typeof adapter.load !== "function" || typeof adapter.runFrame !== "function") {
    return fail("invalid_adapter", "replayVmRecording requires a valid Contract #3 VM adapter");
  }
  if (!(romBytes instanceof Uint8Array) || romBytes.length === 0) {
    return fail("invalid_rom_bytes", "romBytes must be a non-empty Uint8Array");
  }

  const effectiveMaxFrames =
    typeof maxFrames === "number" && Number.isFinite(maxFrames)
      ? Math.max(0, Math.min(Math.trunc(maxFrames), VM_REPLAY_MAX_FRAMES_CAP))
      : VM_REPLAY_DEFAULT_MAX_FRAMES;

  const valRes = validateVmReplayRecording(recording, { maxFrames: effectiveMaxFrames, maxSteps });
  if (!valRes.ok) {
    return fail(valRes.code, valRes.reason, valRes.mismatch ? { mismatch: valRes.mismatch } : {});
  }
  const rec = valRes.value;

  const actualRomSha = sha256Hex(romBytes);
  if (actualRomSha !== rec.cartridgeSha256) {
    return fail(
      "cartridge_digest_mismatch",
      `ROM SHA-256 '${actualRomSha}' does not match recording '${rec.cartridgeSha256}'`,
      {
        mismatch: {
          frame: 0,
          kind: "cartridge_digest",
          expected: rec.cartridgeSha256,
          actual: actualRomSha,
        },
      },
    );
  }

  const desc = typeof adapter.describe === "function" ? adapter.describe() : null;
  const matchesSystem =
    desc &&
    (desc.systemId === rec.systemId ||
      desc.profileId === rec.profileId ||
      (desc.systemId === "chip8" && (rec.systemId === "superchip" || rec.systemId === "xochip")));
  if (!matchesSystem) {
    return fail(
      "system_mismatch",
      `adapter systemId '${desc?.systemId}' does not match recording '${rec.systemId}'`,
    );
  }

  const isNonExecutingTurnSendText = desc?.systemId === "zzt";
  const isTurnBasedSendText =
    TURN_BASED_SEND_TEXT_SYSTEMS.has(desc?.systemId) ||
    TURN_BASED_SEND_TEXT_SYSTEMS.has(desc?.profileId) ||
    TURN_BASED_SEND_TEXT_SYSTEMS.has(rec.systemId) ||
    TURN_BASED_SEND_TEXT_SYSTEMS.has(rec.profileId) ||
    (!isNonExecutingTurnSendText &&
      (desc?.capabilities?.stepMode === "turn" || desc?.execution?.stepMode === "turn"));
  if (isTurnBasedSendText) {
    let turnSendTextCount = 0;
    for (let i = 0; i < rec.events.length; i++) {
      if (rec.events[i].kind === "sendText") {
        turnSendTextCount += 1;
        if (rec.totalFrames + turnSendTextCount > effectiveMaxFrames) {
          return fail(
            "max_frames_exceeded",
            `turn-based sendText count (${turnSendTextCount}) + totalFrames (${rec.totalFrames}) exceeds maxFrames (${effectiveMaxFrames})`,
          );
        }
      }
    }
  }

  const effectiveTelemetry =
    enableTelemetry !== undefined ? Boolean(enableTelemetry) : Boolean(rec.enableTelemetry);

  const meta = {
    ...(loadMeta && typeof loadMeta === "object" ? loadMeta : {}),
    cartId: rec.cartridgeId,
    ...(isChip8System(rec.systemId) && isChip8System(rec.profileId) ? { profileId: rec.profileId } : {}),
    ...(rec.chip8Tickrate !== undefined ? { tickrate: rec.chip8Tickrate } : {}),
    ...(coreWasmBytes ? { coreWasmBytes } : {}),
    ...(coreWasmModule ? { coreWasmModule } : {}),
    enableTelemetry: effectiveTelemetry,
  };
  if (!effectiveTelemetry && meta.quirks && typeof meta.quirks === "object") {
    meta.quirks = { ...meta.quirks, idTelemetryV1: false };
  }

  const loadRes = adapter.load(romBytes, meta);
  if (!loadRes || !loadRes.ok) {
    return fail(
      loadRes?.code || "load_failed",
      loadRes?.reason || "adapter failed to load ROM for replay",
    );
  }
  if (rec.chip8Tickrate !== undefined && loadRes.tickrate !== rec.chip8Tickrate) {
    return fail("tickrate_mismatch", "adapter did not restore the recorded CHIP-8 instruction budget");
  }

  // Synchronize initial pause state to match recorded startPaused (paused-on-load adapters like CHIP-8)
  const loadDiag = typeof adapter.getDiagnostics === "function" ? adapter.getDiagnostics() : null;
  const isChip8Replay =
    isChip8System(rec.systemId) ||
    isChip8System(rec.profileId) ||
    isChip8System(desc?.systemId) ||
    isChip8System(desc?.profileId);

  // Dynamically enforce instructionStep capability for any `step` events (defense-in-depth for custom/mock adapters)
  if (loadDiag?.instructionStep !== true) {
    for (let i = 0; i < rec.events.length; i++) {
      if (rec.events[i].kind === "step") {
        return fail(
          "unsupported_step_event",
          `events[${i}].kind 'step' is not supported because adapter does not implement instructionStep`,
        );
      }
    }
  }

  if (rec.startPaused) {
    if (loadDiag?.paused !== true && typeof adapter.pause === "function") {
      adapter.pause();
    }
  } else if (loadDiag?.paused === true && typeof adapter.resume === "function") {
    adapter.resume();
  }

  let resolvedWatch = null;
  let evaluator = null;
  try {
    resolvedWatch = resolveAutoWatchDescriptor({
      systemId: rec.systemId,
      profileId: rec.profileId,
      cartridgeSha256: rec.cartridgeSha256,
      cartridgeId: rec.cartridgeId,
      watchDescriptor,
      registry,
    });
    if (rec.descriptorSha256) {
      const actualDescSha = resolvedWatch ? resolvedWatch.descriptorSha256 : null;
      if (actualDescSha !== rec.descriptorSha256) {
        return fail(
          "descriptor_digest_mismatch",
          actualDescSha
            ? `watch descriptor digest '${actualDescSha}' does not match recording '${rec.descriptorSha256}'`
            : `recording requires watch descriptor '${rec.descriptorSha256}', but no matching descriptor was resolved`,
          {
            mismatch: {
              frame: 0,
              kind: "descriptor_digest",
              expected: rec.descriptorSha256,
              actual: actualDescSha,
            },
          },
        );
      }
    }
    if (resolvedWatch) {
      evaluator = createWatchEvaluator(resolvedWatch, adapter, {
        registry,
        cartSlug: rec.cartridgeId,
      });
      evaluator.sample(0);
    }
  } catch (err) {
    return fail(
      "invalid_watch_descriptor",
      err instanceof Error ? err.message : "watch descriptor resolution failed",
    );
  }

  const cpMap = new Map();
  if (verifyCheckpoints !== false) {
    for (const cp of rec.checkpoints) {
      cpMap.set(cp.frame, cp);
    }
  }

  let evIdx = 0;
  let checkpointsVerified = 0;
  const inputStateBox = { lastObj: null };

  const verifyCheckpointAt = (frameNum, cp) => {
    if (cp.stateSha256) {
      const { stateSha256: actualState } = captureAdapterState(adapter);
      if (actualState !== cp.stateSha256) {
        return fail(
          "checkpoint_mismatch",
          `checkpoint state mismatch at frame ${frameNum}: expected ${cp.stateSha256}, got ${actualState}`,
          {
            totalFrames: frameNum,
            finalStateSha256: actualState,
            checkpointsVerified,
            mismatch: {
              frame: frameNum,
              kind: "checkpoint_state",
              expected: cp.stateSha256,
              actual: actualState,
            },
          },
        );
      }
    }
    if (cp.fbSha256) {
      const actualFb = hashAdapterFrame(adapter);
      if (actualFb !== cp.fbSha256) {
        return fail(
          "checkpoint_mismatch",
          `checkpoint framebuffer mismatch at frame ${frameNum}: expected ${cp.fbSha256}, got ${actualFb}`,
          {
            totalFrames: frameNum,
            finalFbSha256: actualFb,
            checkpointsVerified,
            mismatch: {
              frame: frameNum,
              kind: "checkpoint_fb",
              expected: cp.fbSha256,
              actual: actualFb,
            },
          },
        );
      }
    }
    checkpointsVerified += 1;
    return null;
  };

  const effectiveWallMs =
    maxWallMs === 0 || maxWallMs === null
      ? 0
      : typeof maxWallMs === "number" && Number.isFinite(maxWallMs) && maxWallMs > 0
        ? maxWallMs
        : 15_000;
  const wallDeadlineMs = effectiveWallMs > 0 ? t0 + effectiveWallMs : 0;

  // Verify frame-0 checkpoint immediately after load (and auto-resume if paused-on-load)
  if (cpMap.has(0)) {
    const cp0Fail = verifyCheckpointAt(0, cpMap.get(0));
    if (cp0Fail) return cp0Fail;
    if (wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
      return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame 0`, {
        totalFrames: 0,
        checkpointsVerified,
      });
    }
  }

  const defaultMaxSteps = Math.min(
    VM_REPLAY_MAX_TOTAL_STEPS,
    Math.max(1, effectiveMaxFrames) * VM_REPLAY_MAX_STEPS_PER_FRAME,
  );
  const maxTotalSteps =
    typeof maxSteps === "number" && Number.isSafeInteger(maxSteps) && maxSteps >= 0
      ? Math.min(maxSteps, defaultMaxSteps)
      : defaultMaxSteps;
  let totalStepsExecuted = 0;
  let eventsProcessed = 0;

  for (let f = 0; f < rec.totalFrames; f++) {
    if (wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
      return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${f}`, {
        totalFrames: f,
        checkpointsVerified,
      });
    }

    while (evIdx < rec.events.length && rec.events[evIdx].frame === f) {
      const ev = rec.events[evIdx++];
      if (
        ((++eventsProcessed & 63) === 0 || (isTurnBasedSendText && ev.kind === "sendText")) &&
        wallDeadlineMs > 0 &&
        nowMs() > wallDeadlineMs
      ) {
        return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${f}`, {
          totalFrames: f,
          checkpointsVerified,
        });
      }
      if (ev.kind === "step" || ev.kind === "tickTimer") {
        const stepCount = ev.count ?? 1;
        if (totalStepsExecuted + stepCount > maxTotalSteps) {
          return fail(
            "step_budget_exceeded",
            `total instruction steps (${totalStepsExecuted + stepCount}) exceed budget (${maxTotalSteps})`,
            { totalFrames: f, checkpointsVerified },
          );
        }
        totalStepsExecuted += stepCount;
      }
      const applyRes = applyInputEventToAdapter(adapter, ev, inputStateBox, {
        isChip8Family: isChip8Replay,
        wallDeadlineMs,
      });
      if (applyRes && applyRes.ok === false) {
        return fail(
          applyRes.code || "disallowed_send_text",
          applyRes.reason || "disallowed input event during replay",
          { totalFrames: f, checkpointsVerified },
        );
      }
      if (ev.kind === "sendText" && evaluator) {
        evaluator.sample(ev.frame);
      }
      if (isTurnBasedSendText && ev.kind === "sendText" && wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
        return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${f}`, {
          totalFrames: f,
          checkpointsVerified,
        });
      }
    }

    const frameRes = adapter.runFrame();
    if (frameRes && frameRes.ok === false) {
      return fail(
        frameRes.code || "frame_failed",
        frameRes.reason || `adapter.runFrame() failed at frame ${f}`,
        { totalFrames: f, checkpointsVerified },
      );
    }

    const nextFrame = f + 1;
    if (evaluator) {
      evaluator.sample(nextFrame);
    }

    if (cpMap.has(nextFrame)) {
      const cpFail = verifyCheckpointAt(nextFrame, cpMap.get(nextFrame));
      if (cpFail) return cpFail;
      if (wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
        return fail(
          "replay_wall_timeout",
          `replay exceeded wall budget (${maxWallMs}ms) at frame ${nextFrame}`,
          {
            totalFrames: nextFrame,
            checkpointsVerified,
          },
        );
      }
    }
  }

  // Apply any trailing events stamped at totalFrames
  if (evIdx < rec.events.length && wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
    return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${rec.totalFrames}`, {
      totalFrames: rec.totalFrames,
      checkpointsVerified,
    });
  }
  while (evIdx < rec.events.length && rec.events[evIdx].frame === rec.totalFrames) {
    const ev = rec.events[evIdx++];
    if (
      ((++eventsProcessed & 63) === 0 || (isTurnBasedSendText && ev.kind === "sendText")) &&
      wallDeadlineMs > 0 &&
      nowMs() > wallDeadlineMs
    ) {
      return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${rec.totalFrames}`, {
        totalFrames: rec.totalFrames,
        checkpointsVerified,
      });
    }
    if (ev.kind === "step" || ev.kind === "tickTimer") {
      const stepCount = ev.count ?? 1;
      if (totalStepsExecuted + stepCount > maxTotalSteps) {
        return fail(
          "step_budget_exceeded",
          `total instruction steps (${totalStepsExecuted + stepCount}) exceed budget (${maxTotalSteps})`,
          { totalFrames: rec.totalFrames, checkpointsVerified },
        );
      }
      totalStepsExecuted += stepCount;
    }
    const applyRes = applyInputEventToAdapter(adapter, ev, inputStateBox, {
      isChip8Family: isChip8Replay,
      wallDeadlineMs,
    });
    if (applyRes && applyRes.ok === false) {
      return fail(
        applyRes.code || "disallowed_send_text",
        applyRes.reason || "disallowed input event during replay",
        { totalFrames: rec.totalFrames, checkpointsVerified },
      );
    }
    if (ev.kind === "sendText" && evaluator) {
      evaluator.sample(ev.frame);
    }
    if (isTurnBasedSendText && ev.kind === "sendText" && wallDeadlineMs > 0 && nowMs() > wallDeadlineMs) {
      return fail("replay_wall_timeout", `replay exceeded wall budget (${maxWallMs}ms) at frame ${rec.totalFrames}`, {
        totalFrames: rec.totalFrames,
        checkpointsVerified,
      });
    }
  }

  const { stateSha256: finalStateSha256 } = captureAdapterState(adapter);
  const finalFbSha256 = hashAdapterFrame(adapter);

  if (rec.finalStateSha256 && finalStateSha256 !== rec.finalStateSha256) {
    return fail(
      "state_digest_mismatch",
      `final state digest '${finalStateSha256}' does not match recording '${rec.finalStateSha256}'`,
      {
        totalFrames: rec.totalFrames,
        finalStateSha256,
        finalFbSha256,
        checkpointsVerified,
        mismatch: {
          frame: rec.totalFrames,
          kind: "final_state",
          expected: rec.finalStateSha256,
          actual: finalStateSha256,
        },
      },
    );
  }

  if (rec.finalFbSha256 && finalFbSha256 !== rec.finalFbSha256) {
    return fail(
      "frame_digest_mismatch",
      `final frame digest '${finalFbSha256}' does not match recording '${rec.finalFbSha256}'`,
      {
        totalFrames: rec.totalFrames,
        finalStateSha256,
        finalFbSha256,
        checkpointsVerified,
        mismatch: {
          frame: rec.totalFrames,
          kind: "final_fb",
          expected: rec.finalFbSha256,
          actual: finalFbSha256,
        },
      },
    );
  }

  const watchResult = evaluator ? evaluator.finalize() : null;
  if (watchResult && !watchResult.valid) {
    return fail(
      "watch_invariant_violation",
      `watch invariant violations: ${watchResult.invariantViolations.join(", ")}`,
      {
        totalFrames: rec.totalFrames,
        finalStateSha256,
        finalFbSha256,
        checkpointsVerified,
        watchResult,
      },
    );
  }

  const telemetryEvents = !effectiveTelemetry
    ? Object.freeze([])
    : collectAdapterTelemetryEvents(adapter, {
        defaultFrame: rec.totalFrames,
        includeTrace: true,
      });

  return {
    ok: true,
    totalFrames: rec.totalFrames,
    finalStateSha256,
    finalFbSha256,
    checkpointsVerified,
    watchResult,
    telemetryEvents,
    // Additive compatibility fields
    verified: true,
    trust: "verified_replay",
    systemId: rec.systemId,
    profileId: rec.profileId,
    cartridgeId: rec.cartridgeId,
    cartridgeSha256: rec.cartridgeSha256,
    finalFrameSha256: finalFbSha256,
    boards: watchResult ? watchResult.boards : [],
    elapsedMs: Math.round((nowMs() - t0) * 100) / 100,
  };
}

function sanitizeAppIdForRunHeader(rawAppId, fallbackSystemId) {
  const source =
    typeof rawAppId === "string" && rawAppId.trim().length > 0
      ? rawAppId.trim()
      : fallbackSystemId;
  const clean = source
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80);
  if (!APP_ID_RE.test(clean)) {
    throw makeCodedError("invalid_app_id", `Cannot derive valid id.run/v1 appId from '${source}'`);
  }
  return { appId: clean, sourceAppId: source !== clean ? source : null };
}

/**
 * Encode a validated `id.vm-replay/v1` recording into an `id.run/v1`
 * `{ header, frames }` bundle strictly conforming to BOTH `src/runs.mjs` and
 * `live-session.mjs` (`HEADER_ALLOWED_KEYS`, `FRAME_ALLOWED_KEYS`, RLE tick
 * frames, canonical `settingsHash`, Pool exclusion).
 */
export function encodeVmReplayToRunFrames(
  recording,
  {
    appId: rawAppId = null,
    modeRoot = "system",
    boardId: rawBoardId = undefined,
    adapter = null,
    cartSlug = null,
    runId: rawRunId = null,
    startedAt = 0,
    appVersion = "1",
    participants = null,
    offline = false,
    consent = null,
    frameDurationMs = 16,
  } = {},
) {
  const valRes = validateVmReplayRecording(recording);
  if (!valRes.ok) {
    throw makeCodedError(valRes.code, `Cannot encode invalid VM replay (${valRes.code}): ${valRes.reason}`);
  }
  const rec = valRes.value;

  let boardId = rawBoardId;
  if (boardId === undefined) {
    let resolvedCanonical = null;
    if (adapter && typeof adapter.getCanonicalBoardId === "function") {
      const rawCart =
        typeof cartSlug === "string" && cartSlug.trim()
          ? cartSlug.trim()
          : typeof rec.cartridgeId === "string" && rec.cartridgeId.trim()
            ? rec.cartridgeId.trim()
            : null;
      if (rawCart) {
        const slashIdx = rawCart.lastIndexOf("/");
        const slug = slashIdx >= 0 ? rawCart.slice(slashIdx + 1) : rawCart;
        if (/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug)) {
          try {
            const candidate = adapter.getCanonicalBoardId(slug);
            if (typeof candidate === "string" && BOARD_ID_RE.test(candidate)) {
              resolvedCanonical = candidate;
            }
          } catch {
            resolvedCanonical = null;
          }
        }
      }
    }
    boardId = resolvedCanonical ?? "main";
  }

  let replayMetadata = null;
  if (adapter && typeof adapter.getReplayMetadata === "function") {
    try {
      const meta = adapter.getReplayMetadata();
      if (isPlainObject(meta)) {
        replayMetadata = cloneSafeJson(meta);
      }
    } catch {
      replayMetadata = null;
    }
  }

  if (typeof modeRoot !== "string" || !MODE_ROOT_RE.test(modeRoot)) {
    throw makeCodedError("invalid_mode_root", `Invalid modeRoot '${String(modeRoot)}'`);
  }
  if (typeof boardId !== "string" || !BOARD_ID_RE.test(boardId)) {
    throw makeCodedError("invalid_board_id", `Invalid boardId '${String(boardId)}'`);
  }
  if (!Number.isSafeInteger(startedAt) || startedAt < 0) {
    throw makeCodedError("invalid_started_at", "startedAt must be a non-negative safe integer");
  }
  if (!Number.isSafeInteger(frameDurationMs) || frameDurationMs < 1 || frameDurationMs > 10_000) {
    throw makeCodedError("invalid_frame_duration", "frameDurationMs must be an integer in 1..10000");
  }
  const endNowMs = startedAt + rec.totalFrames * frameDurationMs;
  if (!Number.isSafeInteger(endNowMs) || endNowMs < startedAt) {
    throw makeCodedError(
      "invalid_started_at",
      `startedAt (${startedAt}) + totalFrames * frameDurationMs overflows safe integer range`,
    );
  }

  const { appId, sourceAppId } = sanitizeAppIdForRunHeader(
    rawAppId ?? rec.cartridgeId,
    rec.systemId,
  );
  const runId = rawRunId ?? `vm-${rec.recordingSha256.slice(0, 32)}`;
  if (typeof runId !== "string" || !RUN_ID_RE.test(runId) || runId.length < 8) {
    throw makeCodedError("invalid_run_id", `Invalid runId '${String(runId)}'`);
  }
  const cleanAppVersion = String(appVersion ?? "1").slice(0, 32) || "1";
  const isOffline = Boolean(offline);

  let normParticipants = [{ seat: 1, playerId: "local" }];
  if (participants !== null && participants !== undefined) {
    if (!Array.isArray(participants) || participants.length < 1 || participants.length > 16) {
      throw makeCodedError("invalid_participants", "participants must have 1..16 entries");
    }
    const seenSeats = new Set();
    normParticipants = participants.map((p) => {
      if (!isPlainObject(p) || !Number.isInteger(p.seat) || p.seat < 1 || p.seat > 16 || seenSeats.has(p.seat)) {
        throw makeCodedError("invalid_participants", "invalid or duplicate participant seat");
      }
      seenSeats.add(p.seat);
      const out = { seat: p.seat };
      if (typeof p.playerId === "string" && p.playerId.length > 0) out.playerId = p.playerId.slice(0, 128);
      if (typeof p.name === "string" && p.name.length > 0) out.name = p.name.slice(0, 64);
      if (typeof p.actorType === "string") out.actorType = p.actorType.slice(0, 32);
      if (typeof p.aiMode === "string") out.aiMode = p.aiMode.slice(0, 32);
      return out;
    });
  }

  const privateArchive = consent?.privateArchive !== false;
  const publicGraph = !isPoolAppId(appId) && privateArchive && consent?.publicGraph !== false;
  const normConsent = {
    privateArchive,
    publicGraph,
    ...(consent?.replicate === true && publicGraph ? { replicate: true } : {}),
  };

  const settings = {
    vmReplaySchema: VM_REPLAY_SCHEMA,
    vmReplayCodecVersion: RUN_FRAMES_CODEC_VERSION,
    systemId: rec.systemId,
    profileId: rec.profileId,
    ...(rec.chip8Tickrate !== undefined ? { chip8Tickrate: rec.chip8Tickrate } : {}),
    cartridgeId: rec.cartridgeId,
    cartridgeSha256: rec.cartridgeSha256,
    coreWasmSha256: rec.coreWasmSha256,
    enableTelemetry: rec.enableTelemetry,
    ...(rec.startPaused === true ? { startPaused: true } : {}),
    totalFrames: rec.totalFrames,
    finalStateSha256: rec.finalStateSha256,
    finalFbSha256: rec.finalFbSha256,
    descriptorSha256: rec.descriptorSha256,
    recordingSha256: rec.recordingSha256,
    boardId,
    ...(replayMetadata ? { replayMetadata } : {}),
    ...(sourceAppId ? { sourceAppId } : {}),
  };
  const settingsHash = sha256Hex(canonicalRunJsonCompat(settings));

  const header = {
    format: RUN_FORMAT,
    runId,
    appId,
    appVersion: cleanAppVersion,
    buildSha256: rec.coreWasmSha256 || rec.cartridgeSha256,
    modeRoot,
    seed: String(rec.seed),
    settings,
    settingsHash,
    startedAt,
    participants: normParticipants,
    offline: isOffline,
    consent: normConsent,
  };

  // Group events and checkpoints by VM frame index
  const eventsByFrame = new Map();
  const stopSet = new Set();
  for (const ev of rec.events) {
    let list = eventsByFrame.get(ev.frame);
    if (!list) {
      list = [];
      eventsByFrame.set(ev.frame, list);
    }
    list.push(ev);
    stopSet.add(ev.frame);
  }
  const cpByFrame = new Map();
  for (const cp of rec.checkpoints) {
    cpByFrame.set(cp.frame, cp);
    stopSet.add(cp.frame);
  }
  if (rec.totalFrames > 0) {
    stopSet.add(rec.totalFrames);
  }
  const sortedStops = [...stopSet].sort((a, b) => a - b);

  const frames = [];
  let seq = 1;
  let curVmFrame = 0;
  let curNowMs = startedAt;

  // Frame 1: start (NO `mode`, `dtMs === 0`, `nowMs === header.startedAt`)
  frames.push({
    seq: seq++,
    kind: "start",
    dtMs: 0,
    nowMs: curNowMs,
    seat: 0,
    offline: isOffline,
    payload: {
      vmReplaySchema: VM_REPLAY_SCHEMA,
      systemId: rec.systemId,
      profileId: rec.profileId,
      cartridgeSha256: rec.cartridgeSha256,
      totalFrames: rec.totalFrames,
    },
  });

  for (const targetFrame of sortedStops) {
    if (targetFrame > curVmFrame) {
      const deltaFrames = targetFrame - curVmFrame;
      const dtMs = deltaFrames * frameDurationMs;
      curNowMs += dtMs;
      curVmFrame = targetFrame;
      frames.push({
        seq: seq++,
        kind: "tick",
        mode: "play",
        dtMs,
        nowMs: curNowMs,
        seat: 0,
        offline: isOffline,
        payload: {
          vmFrames: deltaFrames,
          toFrame: targetFrame,
        },
      });
    }

    const cp = cpByFrame.get(targetFrame);
    if (cp) {
      const cpFrame = {
        seq: seq++,
        kind: "checkpoint",
        dtMs: 0,
        nowMs: curNowMs,
        seat: 0,
        offline: isOffline,
        payload: {
          vmFrame: cp.frame,
          stateSha256: cp.stateSha256,
          fbSha256: cp.fbSha256,
        },
      };
      if (cp.stateSha256) {
        cpFrame.stateHash = cp.stateSha256;
      } else if (cp.fbSha256) {
        cpFrame.stateHash = cp.fbSha256;
      }
      frames.push(cpFrame);
    }

    const evList = eventsByFrame.get(targetFrame);
    if (evList) {
      for (const ev of evList) {
        const payload = { vmFrame: ev.frame, vmKind: ev.kind };
        if (ev.kind === "keyDown" || ev.kind === "keyUp") {
          payload.key = ev.key;
        } else if (ev.kind === "sendText") {
          payload.text = ev.text;
        } else if (ev.kind === "setInput") {
          payload.input = cloneSafeJson(ev.input);
        } else if (ev.kind === "inputDelta") {
          payload.delta = cloneSafeJson(ev.delta);
        } else if (ev.kind === "step" || ev.kind === "tickTimer") {
          payload.count = ev.count ?? 1;
        }
        frames.push({
          seq: seq++,
          kind: "input",
          dtMs: 0,
          nowMs: curNowMs,
          seat: 1,
          offline: isOffline,
          payload,
        });
      }
    }
  }

  // Final end frame (NO `mode`, `dtMs === 0`)
  const endFrame = {
    seq: seq++,
    kind: "end",
    dtMs: 0,
    nowMs: curNowMs,
    seat: 0,
    offline: isOffline,
    payload: {
      vmReplaySchema: VM_REPLAY_SCHEMA,
      totalFrames: rec.totalFrames,
      finalStateSha256: rec.finalStateSha256,
      finalFbSha256: rec.finalFbSha256,
      recordingSha256: rec.recordingSha256,
    },
  };
  if (rec.finalStateSha256) {
    endFrame.stateHash = rec.finalStateSha256;
  } else if (rec.finalFbSha256) {
    endFrame.stateHash = rec.finalFbSha256;
  }
  frames.push(endFrame);

  if (frames.length > RUN_MAX_FRAMES) {
    throw new RangeError(`Encoded id.run/v1 frames (${frames.length}) exceed RUN_MAX_FRAMES (${RUN_MAX_FRAMES})`);
  }

  return deepFreezeValue({ header, frames });
}

/**
 * Decode an `id.run/v1` `(header, frames)` pair back into a validated,
 * deep-frozen `id.vm-replay/v1` recording (Contract #2).
 * Single-read TOCTOU-safe and fail-closed: throws coded `Error` on any tamper
 * or schema violation.
 */
export function decodeRunFramesToVmReplay(header, frames) {
  const hdrSnapRes = snapshotUntrustedJsonOnce(header);
  if (!hdrSnapRes.ok) {
    throw makeCodedError(hdrSnapRes.code, `Invalid id.run/v1 header: ${hdrSnapRes.reason}`);
  }
  const framesSnapRes = snapshotUntrustedJsonOnce(frames);
  if (!framesSnapRes.ok) {
    throw makeCodedError(framesSnapRes.code, `Invalid id.run/v1 frames: ${framesSnapRes.reason}`);
  }

  const hdr = hdrSnapRes.value;
  const fList = framesSnapRes.value;
  if (!isPlainObject(hdr)) {
    throw makeCodedError("invalid_run_header", "header must be a plain object");
  }
  for (const k of Object.getOwnPropertyNames(hdr)) {
    if (!HEADER_ALLOWED_KEYS.has(k)) {
      throw makeCodedError("unexpected_header_key", `Unexpected run header field '${k}'`);
    }
  }
  if (hdr.consent !== undefined) {
    if (!isPlainObject(hdr.consent)) {
      throw makeCodedError("invalid_run_header", "header.consent must be a plain object");
    }
    for (const ck of Object.getOwnPropertyNames(hdr.consent)) {
      if (!CONSENT_ALLOWED_KEYS.has(ck)) {
        throw makeCodedError("unexpected_header_key", `Unexpected header.consent field '${ck}'`);
      }
    }
  }
  if (hdr.format !== RUN_FORMAT) {
    throw makeCodedError("invalid_run_format", `expected header.format '${RUN_FORMAT}'`);
  }
  if (hdr.runId !== undefined && (typeof hdr.runId !== "string" || !RUN_ID_RE.test(hdr.runId))) {
    throw makeCodedError("invalid_run_id", `Invalid header.runId '${String(hdr.runId)}'`);
  }
  if (hdr.startedAt !== undefined && (!Number.isSafeInteger(hdr.startedAt) || hdr.startedAt < 0)) {
    throw makeCodedError("invalid_started_at", "header.startedAt must be a non-negative safe integer");
  }
  if (!isPlainObject(hdr.settings)) {
    throw makeCodedError("invalid_run_settings", "header.settings must be a plain object");
  }
  const expectedSettingsHash = sha256Hex(canonicalRunJsonCompat(hdr.settings));
  if (typeof hdr.settingsHash !== "string" || hdr.settingsHash !== expectedSettingsHash) {
    throw makeCodedError("settings_hash_mismatch", "header.settingsHash does not match canonical header.settings");
  }

  const s = hdr.settings;
  if (s.vmReplaySchema !== VM_REPLAY_SCHEMA) {
    throw makeCodedError("schema_mismatch", `expected settings.vmReplaySchema '${VM_REPLAY_SCHEMA}'`);
  }
  if (s.vmReplayCodecVersion !== RUN_FRAMES_CODEC_VERSION) {
    throw makeCodedError("unsupported_codec_version", `unsupported vmReplayCodecVersion '${String(s.vmReplayCodecVersion)}'`);
  }

  if (!Array.isArray(fList) || fList.length < 2 || fList.length > RUN_MAX_FRAMES) {
    throw makeCodedError("invalid_run_frames", "frames must be an array with 2..32768 entries");
  }

  let seedNum = 0;
  if (typeof hdr.seed === "string" && /^\d{1,16}$/.test(hdr.seed)) {
    seedNum = Number(hdr.seed);
  } else if (Number.isSafeInteger(hdr.seed) && hdr.seed >= 0) {
    seedNum = hdr.seed;
  } else {
    throw makeCodedError("invalid_seed", "header.seed must be a non-negative integer or decimal string");
  }
  if (!Number.isSafeInteger(seedNum) || seedNum < 0) {
    throw makeCodedError("invalid_seed", "header.seed out of safe integer range");
  }

  const events = [];
  const checkpoints = [];
  let curVmFrame = 0;
  let lastNowMs = null;
  let sawMissingNow = false;

  for (let i = 0; i < fList.length; i++) {
    const f = fList[i];
    if (!isPlainObject(f)) {
      throw makeCodedError("invalid_run_frame", `frames[${i}] must be a plain object`);
    }
    for (const fk of Object.getOwnPropertyNames(f)) {
      if (!FRAME_ALLOWED_KEYS.has(fk)) {
        throw makeCodedError("unexpected_frame_key", `Unexpected frame field '${fk}' at frames[${i}]`);
      }
    }
    if (f.seq !== i + 1) {
      throw makeCodedError("frame_sequence_mismatch", `frames[${i}].seq expected ${i + 1}, got ${String(f.seq)}`);
    }
    if (!Number.isSafeInteger(f.dtMs) || f.dtMs < 0) {
      throw makeCodedError("invalid_run_frame", `frames[${i}].dtMs must be a non-negative safe integer`);
    }
    if (f.nowMs === undefined) {
      if (lastNowMs !== null) {
        throw makeCodedError("invalid_run_frame", `frames[${i}] missing nowMs timestamp`);
      }
      sawMissingNow = true;
    } else {
      if (sawMissingNow) {
        throw makeCodedError("invalid_run_frame", `frames[${i}] has mixed nowMs presence`);
      }
      if (!Number.isSafeInteger(f.nowMs) || f.nowMs < 0) {
        throw makeCodedError("invalid_run_frame", `frames[${i}].nowMs must be a non-negative safe integer`);
      }
      if (i === 0) {
        if (!Number.isSafeInteger(hdr.startedAt) || f.nowMs !== hdr.startedAt) {
          throw makeCodedError(
            "invalid_start_frame",
            `frames[0].nowMs (${f.nowMs}) must match header.startedAt (${String(hdr.startedAt)})`,
          );
        }
      } else if (f.nowMs !== lastNowMs + f.dtMs) {
        throw makeCodedError("invalid_run_frame", `frames[${i}].dtMs does not match nowMs delta`);
      }
      lastNowMs = f.nowMs;
    }
    if (!isPlainObject(f.payload)) {
      throw makeCodedError("invalid_run_frame", `frames[${i}].payload must be a plain object`);
    }

    if (i === 0) {
      if (f.kind !== "start" || f.mode !== undefined || f.dtMs !== 0) {
        throw makeCodedError("invalid_start_frame", "frames[0] must be a valid start frame");
      }
      if (f.payload.vmReplaySchema !== VM_REPLAY_SCHEMA) {
        throw makeCodedError("invalid_start_frame", "start frame missing vmReplaySchema");
      }
      if (f.payload.systemId !== s.systemId) {
        throw makeCodedError("start_frame_mismatch", "start frame systemId disagrees with header.settings.systemId");
      }
      if (f.payload.profileId !== s.profileId) {
        throw makeCodedError("start_frame_mismatch", "start frame profileId disagrees with header.settings.profileId");
      }
      if (f.payload.cartridgeSha256 !== s.cartridgeSha256) {
        throw makeCodedError(
          "start_frame_mismatch",
          "start frame cartridgeSha256 disagrees with header.settings.cartridgeSha256",
        );
      }
      if (f.payload.totalFrames !== s.totalFrames) {
        throw makeCodedError(
          "start_frame_mismatch",
          "start frame totalFrames disagrees with header.settings.totalFrames",
        );
      }
      continue;
    }

    if (i === fList.length - 1) {
      if (f.kind !== "end" || f.mode !== undefined) {
        throw makeCodedError("invalid_end_frame", "final frame must be a valid end frame");
      }
      if (f.payload.vmReplaySchema !== undefined && f.payload.vmReplaySchema !== VM_REPLAY_SCHEMA) {
        throw makeCodedError("end_frame_mismatch", "end frame vmReplaySchema disagrees with expected schema");
      }
      if (f.payload.totalFrames !== s.totalFrames) {
        throw makeCodedError("end_frame_mismatch", "end frame totalFrames disagrees with header.settings.totalFrames");
      }
      if (f.payload.recordingSha256 !== s.recordingSha256) {
        throw makeCodedError(
          "end_frame_mismatch",
          "end frame recordingSha256 disagrees with header.settings.recordingSha256",
        );
      }
      if (f.payload.finalStateSha256 !== s.finalStateSha256) {
        throw makeCodedError(
          "end_frame_mismatch",
          "end frame finalStateSha256 disagrees with header.settings.finalStateSha256",
        );
      }
      if (f.payload.finalFbSha256 !== s.finalFbSha256) {
        throw makeCodedError(
          "end_frame_mismatch",
          "end frame finalFbSha256 disagrees with header.settings.finalFbSha256",
        );
      }
      if (s.finalStateSha256 !== null && s.finalStateSha256 !== undefined) {
        if (f.stateHash !== s.finalStateSha256) {
          throw makeCodedError(
            "end_frame_mismatch",
            "end frame stateHash disagrees with header.settings.finalStateSha256",
          );
        }
      } else if (f.stateHash !== undefined && f.stateHash !== (s.finalFbSha256 ?? null)) {
        throw makeCodedError(
          "end_frame_mismatch",
          "end frame stateHash disagrees with header.settings.finalFbSha256",
        );
      }
      continue;
    }

    if (f.kind === "tick") {
      if (f.mode !== "play") {
        throw makeCodedError("invalid_tick_frame", `frames[${i}] tick must have mode 'play'`);
      }
      const vmFrames = f.payload.vmFrames;
      const toFrame = f.payload.toFrame;
      if (!Number.isSafeInteger(vmFrames) || vmFrames < 1) {
        throw makeCodedError("invalid_tick_frame", `frames[${i}].payload.vmFrames must be >= 1`);
      }
      curVmFrame += vmFrames;
      if (toFrame !== undefined && toFrame !== curVmFrame) {
        throw makeCodedError("tick_frame_mismatch", `frames[${i}].payload.toFrame (${toFrame}) != ${curVmFrame}`);
      }
    } else if (f.kind === "checkpoint") {
      if (f.mode !== undefined) {
        throw makeCodedError("invalid_checkpoint_frame", `frames[${i}] checkpoint must not carry mode`);
      }
      if (f.payload.vmFrame !== curVmFrame) {
        throw makeCodedError("checkpoint_frame_mismatch", `frames[${i}].payload.vmFrame (${f.payload.vmFrame}) != ${curVmFrame}`);
      }
      const stateSha256 = f.payload.stateSha256 ?? null;
      const fbSha256 = f.payload.fbSha256 ?? null;
      if (f.stateHash !== undefined) {
        const expectedSH = stateSha256 ?? fbSha256;
        if (f.stateHash !== expectedSH) {
          throw makeCodedError("checkpoint_hash_mismatch", `frames[${i}].stateHash disagrees with payload hash`);
        }
      }
      checkpoints.push({ frame: curVmFrame, stateSha256, fbSha256 });
    } else if (f.kind === "input") {
      if (f.mode !== undefined) {
        throw makeCodedError("invalid_input_frame", `frames[${i}] input must not carry mode`);
      }
      if (f.payload.vmFrame !== curVmFrame) {
        throw makeCodedError("input_frame_mismatch", `frames[${i}].payload.vmFrame (${f.payload.vmFrame}) != ${curVmFrame}`);
      }
      const vmKind = f.payload.vmKind;
      const pKeys = Object.keys(f.payload);
      if (vmKind === "keyDown" || vmKind === "keyUp") {
        if (pKeys.length !== 3 || !Object.hasOwn(f.payload, "key")) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for ${vmKind}`);
        }
        events.push({ frame: curVmFrame, kind: vmKind, key: f.payload.key });
      } else if (vmKind === "sendText") {
        if (pKeys.length !== 3 || !Object.hasOwn(f.payload, "text")) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for sendText`);
        }
        events.push({ frame: curVmFrame, kind: "sendText", text: f.payload.text });
      } else if (vmKind === "setInput") {
        if (pKeys.length !== 3 || !Object.hasOwn(f.payload, "input")) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for setInput`);
        }
        events.push({ frame: curVmFrame, kind: "setInput", input: f.payload.input });
      } else if (vmKind === "inputDelta") {
        if (pKeys.length !== 3 || !Object.hasOwn(f.payload, "delta")) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for inputDelta`);
        }
        events.push({ frame: curVmFrame, kind: "inputDelta", delta: f.payload.delta });
      } else if (vmKind === "step" || vmKind === "tickTimer") {
        if (pKeys.length > 3 || (pKeys.length === 3 && !Object.hasOwn(f.payload, "count"))) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for step`);
        }
        if (Object.hasOwn(f.payload, "count") && f.payload.count !== undefined) {
          const count = f.payload.count;
          events.push(count === 1 ? { frame: curVmFrame, kind: vmKind } : { frame: curVmFrame, kind: vmKind, count });
        } else {
          events.push({ frame: curVmFrame, kind: vmKind });
        }
      } else if (vmKind === "pause" || vmKind === "resume") {
        if (pKeys.length !== 2) {
          throw makeCodedError("invalid_input_frame", `frames[${i}] unexpected payload keys for ${vmKind}`);
        }
        events.push({ frame: curVmFrame, kind: vmKind });
      } else {
        throw makeCodedError("invalid_event_kind", `frames[${i}].payload.vmKind '${String(vmKind)}' is unsupported`);
      }
    } else {
      throw makeCodedError("invalid_run_frame", `unsupported frame kind '${String(f.kind)}' at frames[${i}]`);
    }
  }

  if (curVmFrame !== s.totalFrames) {
    throw makeCodedError(
      "frame_count_mismatch",
      `decoded VM frame count (${curVmFrame}) does not match header.settings.totalFrames (${s.totalFrames})`,
    );
  }

  if (s.startPaused !== undefined && typeof s.startPaused !== "boolean") {
    throw makeCodedError("invalid_start_paused", "header.settings.startPaused must be boolean");
  }

  const candidate = {
    schema: VM_REPLAY_SCHEMA,
    systemId: s.systemId,
    profileId: s.profileId,
    ...(s.chip8Tickrate !== undefined ? { chip8Tickrate: s.chip8Tickrate } : {}),
    cartridgeId: s.cartridgeId,
    cartridgeSha256: s.cartridgeSha256,
    coreWasmSha256: s.coreWasmSha256 ?? null,
    seed: seedNum,
    enableTelemetry: s.enableTelemetry === undefined ? false : s.enableTelemetry,
    ...(s.startPaused === true ? { startPaused: true } : {}),
    totalFrames: s.totalFrames,
    events,
    checkpoints,
    finalStateSha256: s.finalStateSha256 ?? null,
    finalFbSha256: s.finalFbSha256 ?? null,
    descriptorSha256: s.descriptorSha256 ?? null,
    recordingSha256: s.recordingSha256 ?? null,
  };

  const validated = validateVmReplayRecording(candidate);
  if (!validated.ok) {
    throw makeCodedError(validated.code, `Decoded VM replay failed validation (${validated.code}): ${validated.reason}`);
  }
  return validated.value;
}
