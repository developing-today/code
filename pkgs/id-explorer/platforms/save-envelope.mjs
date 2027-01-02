// Save Isolation & Migration Envelope (Contract #4, Epic #31813 M1).
//
// Guarantees strict storage key separation across (systemId, profileId, sha256),
// prototype-pollution defense, pure step-by-step migrations, and non-destructive
// refusal of unknown future stateVersion values.

import { deepFreeze } from "./system-registry.mjs";

export const SAVE_SCHEMA = "id.vm-save/v1";

const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);

const MAX_CLONE_NODES = 10_000;
const MAX_CLONE_SLOTS = 262_144;
const MAX_CLONE_BINARY_BYTES = 64 * 1024 * 1024;
const MAX_VIEW_OWN_NAME_SCAN = 65_536;

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TA_GET_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "buffer").get;
const TA_GET_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteOffset").get;
const TA_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteLength").get;
const TA_GET_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "length").get;
const TA_GET_TAG = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, Symbol.toStringTag).get;
const DV_GET_BUFFER = Object.getOwnPropertyDescriptor(DataView.prototype, "buffer").get;
const DV_GET_OFFSET = Object.getOwnPropertyDescriptor(DataView.prototype, "byteOffset").get;
const DV_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(DataView.prototype, "byteLength").get;
const AB_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength").get;
const AB_GET_DETACHED = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "detached")?.get;

const TYPED_ARRAY_CTORS = Object.freeze({
  Int8Array,
  Uint8Array,
  Uint8ClampedArray,
  Int16Array,
  Uint16Array,
  Int32Array,
  Uint32Array,
  Float32Array,
  Float64Array,
  BigInt64Array,
  BigUint64Array,
  ...(typeof Float16Array === "function" ? { Float16Array } : {}),
});

function formatSafeValue(value) {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  const t = typeof value;
  if (t === "string" || t === "number" || t === "boolean") return String(value);
  if (t === "object") {
    try {
      return Array.isArray(value) ? "[array]" : "[object]";
    } catch {
      return "[object]";
    }
  }
  return `[${t}]`;
}

function isPlainRecord(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value) || ArrayBuffer.isView(value)) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null || Object.getPrototypeOf(proto) === null;
}

function isCanonicalArrayIndex(key, length) {
  if (key === "length") return true;
  if (!/^(?:0|[1-9]\d*)$/.test(key)) return false;
  const idx = Number(key);
  return Number.isInteger(idx) && idx >= 0 && idx < length;
}

function cloneBinaryView(view, byteBudget) {
  for (const key of DANGEROUS_KEYS) {
    if (Object.prototype.hasOwnProperty.call(view, key)) {
      return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
    }
  }
  if (Object.getOwnPropertySymbols(view).length > 0) {
    return { ok: false, code: "invalid_envelope", reason: "binary view must not have symbol properties" };
  }

  let isDataView = false;
  let tag = null;
  let buf;
  let byteOffset;
  let byteLength;
  let elemLen = 0;

  try {
    tag = TA_GET_TAG.call(view);
  } catch {
    tag = null;
  }

  if (typeof tag === "string" && Object.hasOwn(TYPED_ARRAY_CTORS, tag)) {
    try {
      buf = TA_GET_BUFFER.call(view);
      byteOffset = TA_GET_OFFSET.call(view);
      byteLength = TA_GET_BYTE_LENGTH.call(view);
      elemLen = TA_GET_LENGTH.call(view);
    } catch {
      return { ok: false, code: "invalid_envelope", reason: "invalid typed array view in save envelope" };
    }
    if (elemLen <= MAX_VIEW_OWN_NAME_SCAN) {
      const ownNames = Object.getOwnPropertyNames(view);
      if (ownNames.length > elemLen) {
        for (let i = 0; i < ownNames.length; i += 1) {
          const name = ownNames[i];
          if (DANGEROUS_KEYS.has(name)) {
            return { ok: false, code: "forbidden_key", reason: `forbidden key '${name}' in save envelope` };
          }
          if (!/^(?:0|[1-9]\d*)$/.test(name) || Number(name) >= elemLen) {
            return {
              ok: false,
              code: "invalid_envelope",
              reason: `unexpected own property '${name}' on typed array`,
            };
          }
        }
      }
    }
  } else {
    isDataView = true;
    try {
      buf = DV_GET_BUFFER.call(view);
      byteOffset = DV_GET_OFFSET.call(view);
      byteLength = DV_GET_BYTE_LENGTH.call(view);
    } catch {
      return { ok: false, code: "invalid_envelope", reason: "unsupported binary view in save envelope" };
    }
    const ownNames = Object.getOwnPropertyNames(view);
    for (let i = 0; i < ownNames.length; i += 1) {
      const name = ownNames[i];
      if (DANGEROUS_KEYS.has(name)) {
        return { ok: false, code: "forbidden_key", reason: `forbidden key '${name}' in save envelope` };
      }
      return {
        ok: false,
        code: "invalid_envelope",
        reason: `unexpected own property '${name}' on DataView`,
      };
    }
  }

  let bufLen;
  try {
    if (AB_GET_DETACHED && AB_GET_DETACHED.call(buf) === true) {
      return { ok: false, code: "invalid_envelope", reason: "detached ArrayBuffer in save envelope" };
    }
    bufLen = AB_GET_BYTE_LENGTH.call(buf);
  } catch {
    return { ok: false, code: "invalid_envelope", reason: "unsupported buffer backing binary view" };
  }

  if (
    !Number.isInteger(byteOffset) ||
    !Number.isInteger(byteLength) ||
    byteOffset < 0 ||
    byteLength < 0 ||
    byteOffset > bufLen ||
    byteLength > bufLen - byteOffset
  ) {
    return { ok: false, code: "invalid_envelope", reason: "out-of-bounds binary view in save envelope" };
  }

  if (byteBudget.bytes + byteLength > MAX_CLONE_BINARY_BYTES) {
    return {
      ok: false,
      code: "payload_too_complex",
      reason: `payload exceeds max clone binary bytes (${MAX_CLONE_BINARY_BYTES})`,
    };
  }
  byteBudget.bytes += byteLength;

  const copied = new Uint8Array(byteLength);
  copied.set(new Uint8Array(buf, byteOffset, byteLength));
  if (isDataView) {
    return { ok: true, value: new DataView(copied.buffer) };
  }
  const Ctor = TYPED_ARRAY_CTORS[tag];
  return { ok: true, value: new Ctor(copied.buffer) };
}

/**
 * Single-read iterative plain-data snapshotting with cycle detection,
 * dangerous-key rejection, non-data primitive rejection, and node/slot bounds.
 */
function snapshotSaveValue(root) {
  const rootType = typeof root;
  if (rootType === "function" || rootType === "symbol" || rootType === "bigint") {
    return {
      ok: false,
      code: "invalid_envelope",
      reason: `save envelope contains unsupported value type '${rootType}'`,
    };
  }
  if (root === null || rootType !== "object") {
    return { ok: true, value: root };
  }

  try {
    const byteBudget = { bytes: 0 };
    if (ArrayBuffer.isView(root)) {
      return cloneBinaryView(root, byteBudget);
    }

    const rootIsArray = Array.isArray(root);
    if (!rootIsArray && !isPlainRecord(root)) {
      return {
        ok: false,
        code: "invalid_envelope",
        reason: "save envelope contains non-plain object",
      };
    }

    let nodeCount = 1;
    let slotCount = 0;

    const inspectContainer = (obj, isArray) => {
      if (Object.getOwnPropertySymbols(obj).length > 0) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope must not contain symbol properties",
        };
      }
      const ownNames = Object.getOwnPropertyNames(obj);
      if (isArray) {
        const len = obj.length;
        if (!Number.isInteger(len) || len < 0 || slotCount + len > MAX_CLONE_SLOTS) {
          return {
            ok: false,
            code: "payload_too_complex",
            reason: `payload exceeds max clone slots (${MAX_CLONE_SLOTS})`,
          };
        }
        slotCount += len;
        for (let i = 0; i < ownNames.length; i += 1) {
          const name = ownNames[i];
          if (DANGEROUS_KEYS.has(name)) {
            return {
              ok: false,
              code: "forbidden_key",
              reason: `forbidden key '${name}' in save envelope`,
            };
          }
          if (!isCanonicalArrayIndex(name, len)) {
            return {
              ok: false,
              code: "invalid_envelope",
              reason: `unexpected own property '${name}' on array in save envelope`,
            };
          }
        }
        const indices = new Array(len);
        for (let i = 0; i < len; i += 1) indices[i] = i;
        return { ok: true, keys: indices, dst: new Array(len) };
      }
      if (slotCount + ownNames.length > MAX_CLONE_SLOTS) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: `payload exceeds max clone slots (${MAX_CLONE_SLOTS})`,
        };
      }
      slotCount += ownNames.length;
      const copyKeys = [];
      for (let i = 0; i < ownNames.length; i += 1) {
        const name = ownNames[i];
        if (DANGEROUS_KEYS.has(name)) {
          return {
            ok: false,
            code: "forbidden_key",
            reason: `forbidden key '${name}' in save envelope`,
          };
        }
        if (Object.prototype.propertyIsEnumerable.call(obj, name)) {
          copyKeys.push(name);
        }
      }
      return { ok: true, keys: copyKeys, dst: {} };
    };

    const rootInfo = inspectContainer(root, rootIsArray);
    if (!rootInfo.ok) return rootInfo;

    const ancestors = new Set([root]);
    const stack = [
      { src: root, dst: rootInfo.dst, keys: rootInfo.keys, index: 0, isArray: rootIsArray },
    ];

    while (stack.length > 0) {
      const frame = stack[stack.length - 1];
      if (frame.index >= frame.keys.length) {
        ancestors.delete(frame.src);
        stack.pop();
        continue;
      }
      const key = frame.keys[frame.index];
      frame.index += 1;

      const val = frame.src[key];
      const t = typeof val;
      if (t === "function" || t === "symbol" || t === "bigint") {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: `save envelope contains unsupported value type '${t}'`,
        };
      }

      if (val === null || t !== "object") {
        if (frame.isArray) {
          frame.dst[key] = val;
        } else {
          Object.defineProperty(frame.dst, key, {
            value: val,
            enumerable: true,
            writable: true,
            configurable: true,
          });
        }
        continue;
      }

      if (ancestors.has(val)) {
        return {
          ok: false,
          code: "circular_payload",
          reason: "payload contains circular reference",
        };
      }

      nodeCount += 1;
      if (nodeCount > MAX_CLONE_NODES) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: `payload exceeds max clone nodes (${MAX_CLONE_NODES})`,
        };
      }

      if (ArrayBuffer.isView(val)) {
        const clonedView = cloneBinaryView(val, byteBudget);
        if (!clonedView.ok) return clonedView;
        if (frame.isArray) {
          frame.dst[key] = clonedView.value;
        } else {
          Object.defineProperty(frame.dst, key, {
            value: clonedView.value,
            enumerable: true,
            writable: true,
            configurable: true,
          });
        }
        continue;
      }

      const childIsArray = Array.isArray(val);
      if (!childIsArray && !isPlainRecord(val)) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope contains non-plain object",
        };
      }
      const childInfo = inspectContainer(val, childIsArray);
      if (!childInfo.ok) return childInfo;

      if (frame.isArray) {
        frame.dst[key] = childInfo.dst;
      } else {
        Object.defineProperty(frame.dst, key, {
          value: childInfo.dst,
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
      ancestors.add(val);
      stack.push({
        src: val,
        dst: childInfo.dst,
        keys: childInfo.keys,
        index: 0,
        isArray: childIsArray,
      });
    }

    return { ok: true, value: rootInfo.dst };
  } catch (err) {
    let isRange = false;
    let msg = null;
    try {
      isRange = err instanceof RangeError;
      if (err && typeof err === "object" && typeof err.message === "string") {
        msg = err.message;
      }
    } catch {
      msg = null;
    }
    if (isRange) {
      return {
        ok: false,
        code: "payload_too_complex",
        reason: msg || "payload exceeds complexity limits",
      };
    }
    return { ok: false, code: "invalid_envelope", reason: "failed reading save envelope property" };
  }
}

/**
 * Build canonical isolated storage key:
 *   id:vm:v1:<systemId>:<profileId>:<cartDigestSha256>
 * Rejects colon injection, non-kebab ids, and invalid SHA-256 digests.
 */
export function buildSaveKey(systemId, profileId, cartDigestSha256) {
  if (typeof systemId !== "string" || !KEBAB_RE.test(systemId)) {
    throw new Error(`Invalid systemId for save key: ${formatSafeValue(systemId)}`);
  }
  if (typeof profileId !== "string" || !KEBAB_RE.test(profileId)) {
    throw new Error(`Invalid profileId for save key: ${formatSafeValue(profileId)}`);
  }
  if (typeof cartDigestSha256 !== "string" || !SHA256_RE.test(cartDigestSha256)) {
    throw new Error(`Invalid sha256 digest for save key: ${formatSafeValue(cartDigestSha256)}`);
  }
  return `id:vm:v1:${systemId}:${profileId}:${cartDigestSha256}`;
}

const CANONICAL_BOARD_ID_RE = /^system:[a-z0-9-]+:cart:[a-z0-9-]+$/;

function resolveCanonicalBoardIdFromOptions({ adapter = null, cartSlug = null, cartId = null, canonicalBoardId = undefined } = {}) {
  if (canonicalBoardId !== undefined) {
    if (typeof canonicalBoardId !== "string" || canonicalBoardId.length > 64 || !CANONICAL_BOARD_ID_RE.test(canonicalBoardId)) {
      throw new Error(`Invalid canonicalBoardId: ${formatSafeValue(canonicalBoardId)}`);
    }
    return canonicalBoardId;
  }
  if (adapter && typeof adapter.getCanonicalBoardId === "function") {
    const raw =
      typeof cartSlug === "string" && cartSlug.trim()
        ? cartSlug.trim()
        : typeof cartId === "string" && cartId.trim()
          ? cartId.trim()
          : null;
    if (raw) {
      const slashIdx = raw.lastIndexOf("/");
      const slug = slashIdx >= 0 ? raw.slice(slashIdx + 1) : raw;
      if (KEBAB_RE.test(slug)) {
        const resolved = adapter.getCanonicalBoardId(slug);
        if (typeof resolved !== "string" || resolved.length > 64 || !CANONICAL_BOARD_ID_RE.test(resolved)) {
          throw new Error(`Adapter returned invalid canonicalBoardId: ${formatSafeValue(resolved)}`);
        }
        return resolved;
      }
    }
  }
  return undefined;
}

/**
 * Create a deep-frozen id.vm-save/v1 envelope.
 */
export function createSaveEnvelope({
  systemId,
  profileId,
  cartId,
  sha256,
  stateVersion = 1,
  payload,
  adapter = null,
  cartSlug = null,
  canonicalBoardId: optCanonicalBoardId = undefined,
}) {
  buildSaveKey(systemId, profileId, sha256);
  if (typeof cartId !== "string" || !cartId.trim()) {
    throw new Error("cartId must be a non-empty string");
  }
  if (!Number.isSafeInteger(stateVersion) || stateVersion < 0) {
    throw new Error("stateVersion must be a non-negative safe integer");
  }
  const canonicalBoardId = resolveCanonicalBoardIdFromOptions({
    adapter,
    cartSlug,
    cartId,
    canonicalBoardId: optCanonicalBoardId,
  });
  const snap = snapshotSaveValue(payload);
  if (!snap.ok) {
    if (snap.code === "payload_too_complex") {
      throw new RangeError(snap.reason);
    }
    throw new Error(snap.reason);
  }
  return deepFreeze({
    schema: SAVE_SCHEMA,
    systemId,
    profileId,
    cartId,
    sha256,
    stateVersion,
    ...(canonicalBoardId !== undefined ? { canonicalBoardId } : {}),
    payload: snap.value,
  });
}

/**
 * Strictly validate an envelope against expected cartridge identity.
 * Reads every property of `blob` at most once (TOCTOU-safe).
 * @param {unknown} blob
 * @param {{ systemId?: string, profileId?: string, sha256?: string, cartId?: string }} [expected]
 * @returns {{ ok: true, value: object } | { ok: false, code: string, reason: string }}
 */
export function validateSaveEnvelope(blob, expected = {}) {
  if (!blob || typeof blob !== "object") {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must be an object" };
  }
  try {
    if (Array.isArray(blob) || ArrayBuffer.isView(blob)) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope must be an object" };
    }
  } catch {
    return { ok: false, code: "invalid_envelope", reason: "failed reading save envelope property" };
  }
  let expSystemId;
  let expProfileId;
  let expSha256;
  let expCartId;
  try {
    if (expected && typeof expected === "object") {
      expSystemId = expected.systemId;
      expProfileId = expected.profileId;
      expSha256 = expected.sha256;
      expCartId = expected.cartId;
    }
  } catch {
    return { ok: false, code: "invalid_envelope", reason: "failed reading expected identity" };
  }

  const snapRes = snapshotSaveValue(blob);
  if (!snapRes.ok) return snapRes;
  const snap = snapRes.value;

  if (snap.schema !== SAVE_SCHEMA) {
    return {
      ok: false,
      code: "schema_mismatch",
      reason: `expected schema '${SAVE_SCHEMA}', got '${formatSafeValue(snap.schema)}'`,
    };
  }
  if (typeof snap.systemId !== "string" || !KEBAB_RE.test(snap.systemId)) {
    return { ok: false, code: "invalid_system_id", reason: "envelope systemId is invalid" };
  }
  if (typeof snap.profileId !== "string" || !KEBAB_RE.test(snap.profileId)) {
    return { ok: false, code: "invalid_profile_id", reason: "envelope profileId is invalid" };
  }
  if (typeof snap.sha256 !== "string" || !SHA256_RE.test(snap.sha256)) {
    return { ok: false, code: "invalid_sha256", reason: "envelope sha256 must be 64 lowercase hex chars" };
  }
  if (typeof snap.cartId !== "string" || !snap.cartId.trim()) {
    return { ok: false, code: "invalid_cart_id", reason: "envelope cartId must be a non-empty string" };
  }
  if (!Number.isSafeInteger(snap.stateVersion) || snap.stateVersion < 0) {
    return {
      ok: false,
      code: "invalid_state_version",
      reason: "stateVersion must be a non-negative safe integer",
    };
  }
  if (!Object.hasOwn(snap, "payload")) {
    return { ok: false, code: "missing_payload", reason: "save envelope missing payload" };
  }
  if (Object.hasOwn(snap, "canonicalBoardId") && snap.canonicalBoardId !== undefined) {
    if (
      typeof snap.canonicalBoardId !== "string" ||
      snap.canonicalBoardId.length > 64 ||
      !CANONICAL_BOARD_ID_RE.test(snap.canonicalBoardId)
    ) {
      return { ok: false, code: "invalid_board_id", reason: "envelope canonicalBoardId is invalid" };
    }
  }

  if (expSystemId !== undefined && snap.systemId !== expSystemId) {
    return {
      ok: false,
      code: "system_mismatch",
      reason: `save systemId '${snap.systemId}' does not match '${formatSafeValue(expSystemId)}'`,
    };
  }
  if (expProfileId !== undefined && snap.profileId !== expProfileId) {
    return {
      ok: false,
      code: "profile_mismatch",
      reason: `save profileId '${snap.profileId}' does not match '${formatSafeValue(expProfileId)}'`,
    };
  }
  if (expSha256 !== undefined && snap.sha256 !== expSha256) {
    return {
      ok: false,
      code: "digest_mismatch",
      reason: `save sha256 '${snap.sha256}' does not match '${formatSafeValue(expSha256)}'`,
    };
  }
  if (expCartId !== undefined && snap.cartId !== expCartId) {
    return {
      ok: false,
      code: "cart_mismatch",
      reason: `save cartId '${snap.cartId}' does not match '${formatSafeValue(expCartId)}'`,
    };
  }

  return { ok: true, value: deepFreeze(snap) };
}

/**
 * Pure step-by-step migration of an id.vm-save/v1 envelope.
 * Refuses unknown future stateVersion > currentVersion WITHOUT mutating input.
 * Reads exclusively from the validated snapshot (TOCTOU-safe).
 * @param {object} blob
 * @param {{ currentVersion: number, migrations?: Record<number, (payload: any) => any> }} opts
 */
export function migrateSaveEnvelope(blob, opts = {}) {
  const valid = validateSaveEnvelope(blob);
  if (!valid.ok) return valid;
  const snap = valid.value;

  if (!opts || typeof opts !== "object") {
    return {
      ok: false,
      code: "invalid_target_version",
      reason: "migration options must be an object",
    };
  }
  let currentVersion;
  let migrations;
  try {
    if (Array.isArray(opts) || ArrayBuffer.isView(opts)) {
      return {
        ok: false,
        code: "invalid_target_version",
        reason: "migration options must be an object",
      };
    }
    currentVersion = opts.currentVersion;
    const rawMigrations = opts.migrations;
    migrations = rawMigrations === undefined ? {} : rawMigrations;
  } catch {
    return {
      ok: false,
      code: "invalid_target_version",
      reason: "failed reading migration options",
    };
  }

  if (!Number.isSafeInteger(currentVersion) || currentVersion < 0) {
    return {
      ok: false,
      code: "invalid_target_version",
      reason: "currentVersion must be a non-negative safe integer",
    };
  }

  if (snap.stateVersion > currentVersion) {
    return {
      ok: false,
      code: "future_state_version",
      reason: `save stateVersion ${snap.stateVersion} is newer than supported ${currentVersion}; preserved unmodified`,
    };
  }

  const initialPayload = snapshotSaveValue(snap.payload);
  if (!initialPayload.ok) return initialPayload;

  let version = snap.stateVersion;
  let payload = initialPayload.value;
  while (version < currentVersion) {
    let migrateFn = null;
    try {
      migrateFn =
        migrations && typeof migrations === "object" && Object.hasOwn(migrations, String(version))
          ? migrations[version]
          : null;
    } catch {
      return {
        ok: false,
        code: "migration_failed",
        reason: `failed reading migration handler for stateVersion ${version}`,
      };
    }
    if (typeof migrateFn !== "function") {
      return {
        ok: false,
        code: "missing_migration",
        reason: `no migration defined from stateVersion ${version} to ${version + 1}`,
      };
    }
    const argClone = snapshotSaveValue(payload);
    if (!argClone.ok) return argClone;
    let nextPayload;
    try {
      nextPayload = migrateFn(argClone.value);
    } catch (err) {
      let isRange = false;
      let errMsg = null;
      try {
        isRange = err instanceof RangeError;
        if (err && typeof err === "object" && typeof err.message === "string") {
          errMsg = err.message;
        }
      } catch {
        errMsg = null;
      }
      if (isRange) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: errMsg || "migration exceeded complexity limits",
        };
      }
      return {
        ok: false,
        code: "migration_failed",
        reason: errMsg || "migration threw an error",
      };
    }
    const nextSnap = snapshotSaveValue(nextPayload);
    if (!nextSnap.ok) return nextSnap;
    payload = nextSnap.value;
    version += 1;
  }

  return {
    ok: true,
    value: deepFreeze({
      schema: SAVE_SCHEMA,
      systemId: snap.systemId,
      profileId: snap.profileId,
      cartId: snap.cartId,
      sha256: snap.sha256,
      stateVersion: version,
      ...(snap.canonicalBoardId !== undefined ? { canonicalBoardId: snap.canonicalBoardId } : {}),
      payload,
    }),
  };
}

/**
 * Bounded in-memory save store matching Contract #4 isolation guarantees.
 * Refuses mismatched/invalid envelopes without overwriting prior valid saves.
 */
export function createMemorySaveStore({ maxEntries = 128 } = {}) {
  if (!Number.isSafeInteger(maxEntries) || maxEntries < 1) {
    throw new RangeError("maxEntries must be a positive safe integer");
  }
  const map = new Map();
  return Object.freeze({
    put(envelope) {
      const valid = validateSaveEnvelope(envelope);
      if (!valid.ok) return valid;
      const snap = valid.value;
      const key = buildSaveKey(snap.systemId, snap.profileId, snap.sha256);
      if (!map.has(key) && map.size >= maxEntries) {
        return { ok: false, code: "store_full", reason: `save store reached limit (${maxEntries})` };
      }
      map.set(key, snap);
      return { ok: true, key };
    },
    get(systemId, profileId, sha256) {
      const key = buildSaveKey(systemId, profileId, sha256);
      if (!map.has(key)) return null;
      const cloned = snapshotSaveValue(map.get(key));
      if (!cloned.ok) return null;
      return deepFreeze(cloned.value);
    },
    has(systemId, profileId, sha256) {
      const key = buildSaveKey(systemId, profileId, sha256);
      return map.has(key);
    },
    delete(systemId, profileId, sha256) {
      const key = buildSaveKey(systemId, profileId, sha256);
      return map.delete(key);
    },
    keys: () => Object.freeze([...map.keys()].sort()),
    size: () => map.size,
  });
}

// ============================================================================
// Option 4: Isolated Local Personal Bests (`id.vm-pb/v1`)
// Strictly decoupled from `id.vm-save/v1` save-state keys so restoring an older
// save never wipes personal bests. Enforces `trust === "self_reported"`.
// ============================================================================

export const PERSONAL_BEST_SCHEMA = "id.vm-pb/v1";

const PB_TRUST = "self_reported";
const PB_BOARD_ID_RE = /^[a-z0-9][a-z0-9:._-]{0,127}$/i;
const PB_METRIC_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/i;
const MAX_PB_RECORDS = 256;
const MAX_PB_TIEBREAKERS = 8;

const PB_RECORD_ALLOWED_KEYS = new Set([
  "boardId",
  "metric",
  "sort",
  "value",
  "trust",
  "label",
  "levelId",
  "tieBreakers",
  "metrics",
  "combat",
  "note",
  "recordedAt",
  "replayRef",
]);

const PB_COMBAT_ALLOWED_KEYS = new Set([
  "wins",
  "losses",
  "draws",
  "kills",
  "deaths",
  "assists",
  "kda",
  "elo",
  "winRate",
]);

const PB_TIEBREAKER_ALLOWED_KEYS = new Set(["key", "metric", "value", "sort"]);

function pbCompositeKey(boardId, levelId) {
  return `${boardId}\u0000${levelId ?? ""}`;
}

function comparePbRecordOrder(a, b) {
  if (a.boardId < b.boardId) return -1;
  if (a.boardId > b.boardId) return 1;
  const al = a.levelId ?? "";
  const bl = b.levelId ?? "";
  if (al < bl) return -1;
  if (al > bl) return 1;
  return 0;
}

/**
 * Deterministic isolated personal-best storage key:
 * `id:pb:v1:<systemId>:<profileId>:<cartDigestSha256>`.
 * Accepts either `{ systemId, profileId, cartDigestSha256 }` (or `sha256`)
 * or positional `(systemId, profileId, cartDigestSha256)`.
 */
export function buildPersonalBestKey(systemIdOrOpts, profileId, cartDigestSha256) {
  let sysId = systemIdOrOpts;
  let profId = profileId;
  let digest = cartDigestSha256;

  if (
    typeof systemIdOrOpts === "object" &&
    systemIdOrOpts !== null &&
    profileId === undefined &&
    cartDigestSha256 === undefined
  ) {
    let plain = false;
    try {
      plain =
        !Array.isArray(systemIdOrOpts) &&
        !ArrayBuffer.isView(systemIdOrOpts) &&
        Object.getPrototypeOf(systemIdOrOpts) === Object.prototype;
    } catch {
      throw new Error("Invalid personal-best key options object");
    }
    if (!plain) {
      throw new Error("Invalid personal-best key options: expected plain object");
    }
    try {
      for (const dk of DANGEROUS_KEYS) {
        if (Object.prototype.hasOwnProperty.call(systemIdOrOpts, dk)) {
          throw new Error(`Invalid personal-best key options: forbidden key '${dk}'`);
        }
      }
      sysId = systemIdOrOpts.systemId;
      profId = systemIdOrOpts.profileId;
      const rawCartDigest = systemIdOrOpts.cartDigestSha256;
      const rawSha = systemIdOrOpts.sha256;
      if (rawCartDigest !== undefined && rawSha !== undefined && rawCartDigest !== rawSha) {
        throw new Error("Invalid personal-best key options: cartDigestSha256 and sha256 disagree");
      }
      digest = rawCartDigest !== undefined ? rawCartDigest : rawSha;
    } catch (err) {
      if (err instanceof Error && err.message.startsWith("Invalid personal-best key options:")) {
        throw err;
      }
      throw new Error("Invalid personal-best key options: getter threw");
    }
  }

  if (typeof sysId !== "string" || !KEBAB_RE.test(sysId)) {
    throw new Error(`Invalid systemId for personal-best key: ${formatSafeValue(sysId)}`);
  }
  if (typeof profId !== "string" || !KEBAB_RE.test(profId)) {
    throw new Error(`Invalid profileId for personal-best key: ${formatSafeValue(profId)}`);
  }
  if (typeof digest !== "string" || !SHA256_RE.test(digest)) {
    throw new Error(`Invalid sha256 digest for personal-best key: ${formatSafeValue(digest)}`);
  }
  return `id:pb:v1:${sysId}:${profId}:${digest}`;
}

function normalizePbCombat(raw) {
  if (!isPlainRecord(raw)) {
    return { ok: false, code: "invalid_pb_combat", reason: "combat must be a plain object" };
  }
  const out = {};
  for (const key of Object.keys(raw)) {
    if (!PB_COMBAT_ALLOWED_KEYS.has(key)) {
      return { ok: false, code: "invalid_pb_combat", reason: `unsupported combat field '${key}'` };
    }
    const v = raw[key];
    if (v === undefined) continue;
    if (typeof v !== "number" || !Number.isFinite(v)) {
      return { ok: false, code: "invalid_pb_combat", reason: `combat.${key} must be a finite number` };
    }
    if (key === "wins" || key === "losses" || key === "draws" || key === "kills" || key === "deaths" || key === "assists") {
      if (!Number.isSafeInteger(v) || v < 0) {
        return { ok: false, code: "invalid_pb_combat", reason: `combat.${key} must be a non-negative integer` };
      }
    } else if (key === "winRate") {
      if (v < 0 || v > 1) {
        return { ok: false, code: "invalid_pb_combat", reason: "combat.winRate must be in [0, 1]" };
      }
    } else if (key === "kda") {
      if (v < 0) {
        return { ok: false, code: "invalid_pb_combat", reason: "combat.kda must be non-negative" };
      }
    }
    out[key] = Object.is(v, -0) ? 0 : v;
  }
  if (
    out.kda === undefined &&
    (out.kills !== undefined || out.deaths !== undefined || out.assists !== undefined)
  ) {
    const k = out.kills ?? 0;
    const a = out.assists ?? 0;
    const d = Math.max(1, out.deaths ?? 0);
    out.kda = Math.round(((k + a) / d) * 1000) / 1000;
  }
  return { ok: true, value: out };
}

const MAX_PB_METRICS_KEYS = 32;
const MAX_PB_METRIC_KEY_LEN = 64;
const MAX_PB_METRIC_STR_LEN = 256;
const MAX_PB_METRICS_TOTAL_CHARS = 4096;
const MAX_PB_ENVELOPE_CHARS = 262_144;

function checkPbEnvelopeSizeBudget(envelopeObj) {
  let serialized;
  try {
    serialized = JSON.stringify(envelopeObj);
  } catch {
    return {
      ok: false,
      code: "payload_too_large",
      reason: "personal-best envelope could not be serialized within size budget",
    };
  }
  if (typeof serialized !== "string" || serialized.length > MAX_PB_ENVELOPE_CHARS) {
    return {
      ok: false,
      code: "payload_too_large",
      reason: `personal-best envelope exceeds maximum serialized size (${MAX_PB_ENVELOPE_CHARS} chars)`,
    };
  }
  return { ok: true };
}

function normalizePbMetrics(raw) {
  if (!isPlainRecord(raw)) {
    return { ok: false, code: "invalid_pb_metrics", reason: "metrics must be a plain object" };
  }
  const keys = Object.keys(raw);
  if (keys.length > MAX_PB_METRICS_KEYS) {
    return {
      ok: false,
      code: "invalid_pb_metrics",
      reason: `metrics exceeds maximum key count (${MAX_PB_METRICS_KEYS})`,
    };
  }
  const out = {};
  let totalChars = 0;
  const chargeChars = (delta) => {
    totalChars += delta;
    return totalChars <= MAX_PB_METRICS_TOTAL_CHARS;
  };
  for (const key of keys) {
    if (DANGEROUS_KEYS.has(key)) {
      return { ok: false, code: "invalid_pb_metrics", reason: `forbidden metrics key '${key}'` };
    }
    if (key.length === 0 || key.length > MAX_PB_METRIC_KEY_LEN) {
      return {
        ok: false,
        code: "invalid_pb_metrics",
        reason: `metrics key length must be between 1 and ${MAX_PB_METRIC_KEY_LEN}`,
      };
    }
    const v = raw[key];
    if (v === undefined) continue;
    if (!chargeChars(key.length + 4)) {
      return {
        ok: false,
        code: "invalid_pb_metrics",
        reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
      };
    }
    if (typeof v === "string") {
      if (v.length > MAX_PB_METRIC_STR_LEN) {
        return {
          ok: false,
          code: "invalid_pb_metrics",
          reason: `metrics.${key} string exceeds ${MAX_PB_METRIC_STR_LEN} characters`,
        };
      }
      if (!chargeChars(v.length + 2)) {
        return {
          ok: false,
          code: "invalid_pb_metrics",
          reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
        };
      }
      out[key] = v;
    } else if (v === null || typeof v === "boolean") {
      if (!chargeChars(5)) {
        return {
          ok: false,
          code: "invalid_pb_metrics",
          reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
        };
      }
      out[key] = v;
    } else if (typeof v === "number") {
      if (!Number.isFinite(v)) {
        return { ok: false, code: "invalid_pb_metrics", reason: `metrics.${key} must be finite` };
      }
      const normNum = Object.is(v, -0) ? 0 : v;
      if (!chargeChars(String(normNum).length)) {
        return {
          ok: false,
          code: "invalid_pb_metrics",
          reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
        };
      }
      out[key] = normNum;
    } else if (Array.isArray(v)) {
      if (v.length > 256) {
        return { ok: false, code: "invalid_pb_metrics", reason: `metrics.${key} array exceeds 256 entries` };
      }
      if (!chargeChars(2)) {
        return {
          ok: false,
          code: "invalid_pb_metrics",
          reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
        };
      }
      const arr = [];
      for (let i = 0; i < v.length; i++) {
        const el = v[i];
        if (typeof el === "number") {
          if (!Number.isFinite(el)) {
            return { ok: false, code: "invalid_pb_metrics", reason: `metrics.${key}[${i}] must be finite` };
          }
          const normEl = Object.is(el, -0) ? 0 : el;
          if (!chargeChars(String(normEl).length + 1)) {
            return {
              ok: false,
              code: "invalid_pb_metrics",
              reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
            };
          }
          arr.push(normEl);
        } else if (typeof el === "string") {
          if (el.length > MAX_PB_METRIC_STR_LEN) {
            return {
              ok: false,
              code: "invalid_pb_metrics",
              reason: `metrics.${key}[${i}] string exceeds ${MAX_PB_METRIC_STR_LEN} characters`,
            };
          }
          if (!chargeChars(el.length + 3)) {
            return {
              ok: false,
              code: "invalid_pb_metrics",
              reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
            };
          }
          arr.push(el);
        } else if (typeof el === "boolean" || el === null) {
          if (!chargeChars(6)) {
            return {
              ok: false,
              code: "invalid_pb_metrics",
              reason: `metrics exceeds maximum cumulative size (${MAX_PB_METRICS_TOTAL_CHARS} chars)`,
            };
          }
          arr.push(el);
        } else {
          return { ok: false, code: "invalid_pb_metrics", reason: `metrics.${key}[${i}] must be primitive` };
        }
      }
      out[key] = arr;
    } else {
      return { ok: false, code: "invalid_pb_metrics", reason: `metrics.${key} must be primitive or primitive array` };
    }
  }
  return { ok: true, value: out };
}

function normalizePbRecord(snap, { allowDefaults = false } = {}) {
  if (!isPlainRecord(snap)) {
    return { ok: false, code: "invalid_pb_record", reason: "personal best record must be a plain object" };
  }
  for (const key of Object.keys(snap)) {
    if (!PB_RECORD_ALLOWED_KEYS.has(key)) {
      return { ok: false, code: "invalid_pb_record", reason: `unknown personal best record field '${key}'` };
    }
  }

  if (typeof snap.boardId !== "string" || !PB_BOARD_ID_RE.test(snap.boardId)) {
    return { ok: false, code: "invalid_board_id", reason: `invalid boardId: ${formatSafeValue(snap.boardId)}` };
  }
  if (typeof snap.metric !== "string" || !PB_METRIC_RE.test(snap.metric)) {
    return { ok: false, code: "invalid_metric", reason: `invalid metric: ${formatSafeValue(snap.metric)}` };
  }

  const rawSort = snap.sort === undefined && allowDefaults ? "desc" : snap.sort;
  if (rawSort !== "desc" && rawSort !== "asc") {
    return { ok: false, code: "invalid_sort", reason: `sort must be 'desc' or 'asc' (got ${formatSafeValue(rawSort)})` };
  }

  if (typeof snap.value !== "number" || !Number.isFinite(snap.value)) {
    return { ok: false, code: "invalid_value", reason: `value must be a finite number (got ${formatSafeValue(snap.value)})` };
  }

  const rawTrust = snap.trust === undefined && allowDefaults ? PB_TRUST : snap.trust;
  if (rawTrust !== PB_TRUST) {
    return {
      ok: false,
      code: "invalid_trust",
      reason: `local personal bests require trust === '${PB_TRUST}' (got ${formatSafeValue(rawTrust)})`,
    };
  }

  const rawRecordedAt = snap.recordedAt === undefined && allowDefaults ? 0 : snap.recordedAt;
  if (!Number.isSafeInteger(rawRecordedAt) || rawRecordedAt < 0) {
    return {
      ok: false,
      code: "invalid_recorded_at",
      reason: `recordedAt must be a non-negative safe integer (got ${formatSafeValue(rawRecordedAt)})`,
    };
  }

  const out = {
    boardId: snap.boardId,
    metric: snap.metric,
    sort: rawSort,
    value: Object.is(snap.value, -0) ? 0 : snap.value,
    trust: PB_TRUST,
    recordedAt: rawRecordedAt,
  };

  if (snap.label !== undefined) {
    if (typeof snap.label !== "string" || snap.label.trim().length === 0 || snap.label.length > 128) {
      return { ok: false, code: "invalid_label", reason: "label must be a non-empty string (<= 128 chars)" };
    }
    out.label = snap.label;
  }

  if (snap.levelId !== undefined) {
    if (typeof snap.levelId !== "string" || snap.levelId.trim().length === 0 || snap.levelId.length > 128) {
      return { ok: false, code: "invalid_level_id", reason: "levelId must be a non-empty string (<= 128 chars)" };
    }
    out.levelId = snap.levelId;
  }

  if (snap.note !== undefined) {
    if (typeof snap.note !== "string" || snap.note.length > 256) {
      return { ok: false, code: "invalid_note", reason: "note must be a string (<= 256 chars)" };
    }
    out.note = snap.note;
  }

  if (snap.replayRef !== undefined) {
    if (typeof snap.replayRef !== "string" || snap.replayRef.trim().length === 0 || snap.replayRef.length > 256) {
      return { ok: false, code: "invalid_replay_ref", reason: "replayRef must be a non-empty string (<= 256 chars)" };
    }
    out.replayRef = snap.replayRef;
  }

  if (snap.tieBreakers !== undefined) {
    if (!Array.isArray(snap.tieBreakers) || snap.tieBreakers.length > MAX_PB_TIEBREAKERS) {
      return {
        ok: false,
        code: "invalid_tiebreakers",
        reason: `tieBreakers must be an array with at most ${MAX_PB_TIEBREAKERS} entries`,
      };
    }
    const tbOut = [];
    for (let i = 0; i < snap.tieBreakers.length; i++) {
      const tb = snap.tieBreakers[i];
      if (!isPlainRecord(tb)) {
        return { ok: false, code: "invalid_tiebreakers", reason: `tieBreakers[${i}] must be a plain object` };
      }
      for (const k of Object.keys(tb)) {
        if (!PB_TIEBREAKER_ALLOWED_KEYS.has(k)) {
          return {
            ok: false,
            code: "invalid_tiebreakers",
            reason: `tieBreakers[${i}] contains unsupported field '${k}'`,
          };
        }
      }
      if (tb.key !== undefined && tb.metric !== undefined && tb.key !== tb.metric) {
        return {
          ok: false,
          code: "invalid_tiebreakers",
          reason: `tieBreakers[${i}].key disagrees with tieBreakers[${i}].metric`,
        };
      }
      const tbKey = tb.key !== undefined ? tb.key : tb.metric;
      if (typeof tbKey !== "string" || !PB_METRIC_RE.test(tbKey)) {
        return { ok: false, code: "invalid_tiebreakers", reason: `tieBreakers[${i}].key is invalid` };
      }
      if (typeof tb.value !== "number" || !Number.isFinite(tb.value)) {
        return { ok: false, code: "invalid_tiebreakers", reason: `tieBreakers[${i}].value must be finite` };
      }
      const tbSort = tb.sort === undefined ? "desc" : tb.sort;
      if (tbSort !== "asc" && tbSort !== "desc") {
        return { ok: false, code: "invalid_tiebreakers", reason: `tieBreakers[${i}].sort must be 'asc' or 'desc'` };
      }
      tbOut.push({ key: tbKey, value: Object.is(tb.value, -0) ? 0 : tb.value, sort: tbSort });
    }
    out.tieBreakers = tbOut;
  }

  if (snap.metrics !== undefined) {
    const mRes = normalizePbMetrics(snap.metrics);
    if (!mRes.ok) return mRes;
    out.metrics = mRes.value;
  }

  if (snap.combat !== undefined) {
    const cRes = normalizePbCombat(snap.combat);
    if (!cRes.ok) return cRes;
    out.combat = cRes.value;
  }

  return { ok: true, value: out };
}

function isStrictlyBetterPb(incoming, existing) {
  if (incoming.value !== existing.value) {
    return existing.sort === "asc"
      ? incoming.value < existing.value
      : incoming.value > existing.value;
  }
  const inTB = incoming.tieBreakers || [];
  const exTB = existing.tieBreakers || [];
  if (inTB.length !== exTB.length) return false;
  for (let i = 0; i < exTB.length; i++) {
    if (inTB[i].key !== exTB[i].key || inTB[i].sort !== exTB[i].sort) {
      return false;
    }
    if (inTB[i].value !== exTB[i].value) {
      return exTB[i].sort === "asc"
        ? inTB[i].value < exTB[i].value
        : inTB[i].value > exTB[i].value;
    }
  }
  return false;
}

/**
 * Create a deep-frozen `id.vm-pb/v1` personal-best envelope.
 */
export function createPersonalBestEnvelope({
  systemId,
  profileId,
  cartId,
  sha256,
  records = [],
  updatedAt = 0,
  adapter = null,
  cartSlug = null,
  canonicalBoardId: optCanonicalBoardId = undefined,
}) {
  buildPersonalBestKey({ systemId, profileId, cartDigestSha256: sha256 });
  if (typeof cartId !== "string" || cartId.trim().length === 0 || cartId.length > 256) {
    throw new Error(`Invalid cartId for personal-best envelope: ${formatSafeValue(cartId)}`);
  }
  if (!Number.isSafeInteger(updatedAt) || updatedAt < 0) {
    throw new Error(`Invalid updatedAt for personal-best envelope: ${formatSafeValue(updatedAt)}`);
  }
  const canonicalBoardId = resolveCanonicalBoardIdFromOptions({
    adapter,
    cartSlug,
    cartId,
    canonicalBoardId: optCanonicalBoardId,
  });
  const recSnap = snapshotSaveValue(records);
  if (!recSnap.ok) {
    if (recSnap.code === "payload_too_complex") {
      throw new RangeError(recSnap.reason);
    }
    throw new Error(`Invalid personal-best records: ${recSnap.reason}`);
  }
  if (!Array.isArray(recSnap.value)) {
    throw new Error("Invalid personal-best records: expected array");
  }
  if (recSnap.value.length > MAX_PB_RECORDS) {
    throw new RangeError(`Personal-best records exceed limit (${MAX_PB_RECORDS})`);
  }

  const normalized = [];
  const seenKeys = new Set();
  for (let i = 0; i < recSnap.value.length; i++) {
    const rawRec = recSnap.value[i];
    const recWithBoard =
      canonicalBoardId !== undefined && isPlainRecord(rawRec) && rawRec.boardId === undefined
        ? { ...rawRec, boardId: canonicalBoardId }
        : rawRec;
    const r = normalizePbRecord(recWithBoard, { allowDefaults: true });
    if (!r.ok) {
      throw new Error(`Invalid personal-best record[${i}] (${r.code}): ${r.reason}`);
    }
    const ck = pbCompositeKey(r.value.boardId, r.value.levelId);
    if (seenKeys.has(ck)) {
      throw new Error(`Duplicate personal-best board entry '${r.value.boardId}'`);
    }
    seenKeys.add(ck);
    normalized.push(r.value);
  }
  normalized.sort(comparePbRecordOrder);

  const envelope = {
    schema: PERSONAL_BEST_SCHEMA,
    systemId,
    profileId,
    cartId,
    sha256,
    updatedAt,
    ...(canonicalBoardId !== undefined ? { canonicalBoardId } : {}),
    records: normalized,
  };
  const budget = checkPbEnvelopeSizeBudget(envelope);
  if (!budget.ok) {
    throw new RangeError(budget.reason);
  }

  return deepFreeze(envelope);
}

/**
 * Validate an `id.vm-pb/v1` personal-best envelope with single-read TOCTOU safety.
 * Never mutates inputs and never throws on malformed/hostile objects.
 */
export function validatePersonalBestEnvelope(blob, expected = {}) {
  let expectedSnap = {};
  if (expected !== undefined && expected !== null) {
    if (typeof expected !== "object") {
      return { ok: false, code: "invalid_expected", reason: "expected identity must be an object" };
    }
    const expRes = snapshotSaveValue(expected);
    if (!expRes.ok || !isPlainRecord(expRes.value)) {
      return { ok: false, code: "invalid_expected", reason: "expected identity must be a plain object" };
    }
    expectedSnap = expRes.value;
  }

  const snapRes = snapshotSaveValue(blob);
  if (!snapRes.ok) {
    return snapRes;
  }
  const snap = snapRes.value;
  if (!isPlainRecord(snap)) {
    return { ok: false, code: "invalid_envelope", reason: "personal-best envelope must be a plain object" };
  }
  if (snap.schema !== PERSONAL_BEST_SCHEMA) {
    return {
      ok: false,
      code: "schema_mismatch",
      reason: `expected schema '${PERSONAL_BEST_SCHEMA}', got '${formatSafeValue(snap.schema)}'`,
    };
  }
  if (typeof snap.systemId !== "string" || !KEBAB_RE.test(snap.systemId)) {
    return { ok: false, code: "invalid_system_id", reason: `invalid systemId '${formatSafeValue(snap.systemId)}'` };
  }
  if (typeof snap.profileId !== "string" || !KEBAB_RE.test(snap.profileId)) {
    return { ok: false, code: "invalid_profile_id", reason: `invalid profileId '${formatSafeValue(snap.profileId)}'` };
  }
  if (typeof snap.cartId !== "string" || snap.cartId.trim().length === 0 || snap.cartId.length > 256) {
    return { ok: false, code: "invalid_cart_id", reason: "cartId must be a non-empty string (<= 256 chars)" };
  }
  if (typeof snap.sha256 !== "string" || !SHA256_RE.test(snap.sha256)) {
    return { ok: false, code: "invalid_sha256", reason: "sha256 must be 64 lowercase hex chars" };
  }
  if (!Number.isSafeInteger(snap.updatedAt) || snap.updatedAt < 0) {
    return { ok: false, code: "invalid_updated_at", reason: "updatedAt must be a non-negative safe integer" };
  }
  if (!Array.isArray(snap.records)) {
    return { ok: false, code: "invalid_pb_records", reason: "records must be an array" };
  }
  if (snap.records.length > MAX_PB_RECORDS) {
    return { ok: false, code: "too_many_pb_records", reason: `records exceed limit (${MAX_PB_RECORDS})` };
  }

  const normalized = [];
  const seenKeys = new Set();
  for (let i = 0; i < snap.records.length; i++) {
    const r = normalizePbRecord(snap.records[i], { allowDefaults: false });
    if (!r.ok) {
      return r;
    }
    const ck = pbCompositeKey(r.value.boardId, r.value.levelId);
    if (seenKeys.has(ck)) {
      return {
        ok: false,
        code: "duplicate_pb_board",
        reason: `duplicate personal-best record for board '${r.value.boardId}'`,
      };
    }
    seenKeys.add(ck);
    normalized.push(r.value);
  }
  normalized.sort(comparePbRecordOrder);

  if (expectedSnap.systemId !== undefined && snap.systemId !== expectedSnap.systemId) {
    return {
      ok: false,
      code: "system_mismatch",
      reason: `personal-best belongs to system '${snap.systemId}', not '${formatSafeValue(expectedSnap.systemId)}'`,
    };
  }
  if (expectedSnap.profileId !== undefined && snap.profileId !== expectedSnap.profileId) {
    return {
      ok: false,
      code: "profile_mismatch",
      reason: `personal-best belongs to profile '${snap.profileId}', not '${formatSafeValue(expectedSnap.profileId)}'`,
    };
  }
  if (
    expectedSnap.sha256 !== undefined &&
    expectedSnap.cartDigestSha256 !== undefined &&
    expectedSnap.sha256 !== expectedSnap.cartDigestSha256
  ) {
    return {
      ok: false,
      code: "digest_mismatch",
      reason: `expected sha256 '${formatSafeValue(expectedSnap.sha256)}' disagrees with expected cartDigestSha256 '${formatSafeValue(expectedSnap.cartDigestSha256)}'`,
    };
  }
  const expectedDigest =
    expectedSnap.sha256 !== undefined
      ? expectedSnap.sha256
      : expectedSnap.cartDigestSha256;
  if (expectedDigest !== undefined && snap.sha256 !== expectedDigest) {
    return {
      ok: false,
      code: "digest_mismatch",
      reason: `personal-best belongs to cartridge digest '${snap.sha256}', not '${formatSafeValue(expectedDigest)}'`,
    };
  }
  if (expectedSnap.cartId !== undefined && snap.cartId !== expectedSnap.cartId) {
    return {
      ok: false,
      code: "cart_mismatch",
      reason: `personal-best belongs to cartId '${snap.cartId}', not '${formatSafeValue(expectedSnap.cartId)}'`,
    };
  }

  if (Object.hasOwn(snap, "canonicalBoardId") && snap.canonicalBoardId !== undefined) {
    if (
      typeof snap.canonicalBoardId !== "string" ||
      snap.canonicalBoardId.length > 64 ||
      !CANONICAL_BOARD_ID_RE.test(snap.canonicalBoardId)
    ) {
      return {
        ok: false,
        code: "invalid_board_id",
        reason: "personal-best envelope canonicalBoardId is invalid",
      };
    }
  }

  const outEnvelope = {
    schema: PERSONAL_BEST_SCHEMA,
    systemId: snap.systemId,
    profileId: snap.profileId,
    cartId: snap.cartId,
    sha256: snap.sha256,
    updatedAt: snap.updatedAt,
    ...(snap.canonicalBoardId !== undefined ? { canonicalBoardId: snap.canonicalBoardId } : {}),
    records: normalized,
  };
  const budget = checkPbEnvelopeSizeBudget(outEnvelope);
  if (!budget.ok) {
    return budget;
  }

  return {
    ok: true,
    value: deepFreeze(outEnvelope),
  };
}

/**
 * Pure non-mutating personal-best upsert for `(boardId, levelId ?? null)`.
 * Preserves existing PB if incoming record is not strictly better, enforces
 * `trust === "self_reported"` and matching sort direction.
 */
export function upsertPersonalBestRecord(envelope, record) {
  const validated = validatePersonalBestEnvelope(envelope);
  if (!validated.ok) return validated;

  const env = validated.value;
  const recSnap = snapshotSaveValue(record);
  if (!recSnap.ok) return recSnap;
  const recWithBoard =
    env.canonicalBoardId !== undefined &&
    isPlainRecord(recSnap.value) &&
    recSnap.value.boardId === undefined
      ? { ...recSnap.value, boardId: env.canonicalBoardId }
      : recSnap.value;
  const norm = normalizePbRecord(recWithBoard, { allowDefaults: true });
  if (!norm.ok) return norm;

  const incoming = norm.value;
  const targetKey = pbCompositeKey(incoming.boardId, incoming.levelId);
  const existingIdx = env.records.findIndex(
    (r) => pbCompositeKey(r.boardId, r.levelId) === targetKey,
  );

  if (existingIdx >= 0) {
    const existing = env.records[existingIdx];
    if (existing.sort !== incoming.sort) {
      return {
        ok: false,
        code: "sort_direction_mismatch",
        reason: `board '${incoming.boardId}' uses sort '${existing.sort}', cannot upsert '${incoming.sort}'`,
      };
    }
    if (existing.metric !== incoming.metric) {
      return {
        ok: false,
        code: "metric_mismatch",
        reason: `board '${incoming.boardId}' uses metric '${existing.metric}', cannot upsert '${incoming.metric}'`,
      };
    }
    const exTB = existing.tieBreakers || [];
    const inTB = incoming.tieBreakers || [];
    if (exTB.length !== inTB.length) {
      return {
        ok: false,
        code: "tiebreaker_mismatch",
        reason: `board '${incoming.boardId}' expects ${exTB.length} tieBreaker(s), got ${inTB.length}`,
      };
    }
    for (let i = 0; i < exTB.length; i++) {
      if (exTB[i].key !== inTB[i].key || exTB[i].sort !== inTB[i].sort) {
        return {
          ok: false,
          code: "tiebreaker_mismatch",
          reason: `board '${incoming.boardId}' tieBreakers[${i}] expects (${exTB[i].key}, ${exTB[i].sort}), got (${inTB[i].key}, ${inTB[i].sort})`,
        };
      }
    }
    if (!isStrictlyBetterPb(incoming, existing)) {
      return {
        ok: true,
        improved: false,
        previous: existing,
        record: existing,
        envelope: env,
      };
    }
    const nextRecords = env.records.slice();
    nextRecords[existingIdx] = incoming;
    nextRecords.sort(comparePbRecordOrder);
    const candidateEnv = {
      schema: PERSONAL_BEST_SCHEMA,
      systemId: env.systemId,
      profileId: env.profileId,
      cartId: env.cartId,
      sha256: env.sha256,
      updatedAt: Math.max(env.updatedAt, incoming.recordedAt),
      ...(env.canonicalBoardId !== undefined ? { canonicalBoardId: env.canonicalBoardId } : {}),
      records: nextRecords,
    };
    const budget = checkPbEnvelopeSizeBudget(candidateEnv);
    if (!budget.ok) return budget;
    const nextEnv = deepFreeze(candidateEnv);
    return {
      ok: true,
      improved: true,
      previous: existing,
      record: deepFreeze(incoming),
      envelope: nextEnv,
    };
  }

  if (env.records.length >= MAX_PB_RECORDS) {
    return {
      ok: false,
      code: "too_many_pb_records",
      reason: `personal-best envelope reached limit (${MAX_PB_RECORDS})`,
    };
  }
  const nextRecords = [...env.records, incoming];
  nextRecords.sort(comparePbRecordOrder);
  const candidateEnv = {
    schema: PERSONAL_BEST_SCHEMA,
    systemId: env.systemId,
    profileId: env.profileId,
    cartId: env.cartId,
    sha256: env.sha256,
    updatedAt: Math.max(env.updatedAt, incoming.recordedAt),
    ...(env.canonicalBoardId !== undefined ? { canonicalBoardId: env.canonicalBoardId } : {}),
    records: nextRecords,
  };
  const budget = checkPbEnvelopeSizeBudget(candidateEnv);
  if (!budget.ok) return budget;
  const nextEnv = deepFreeze(candidateEnv);
  return {
    ok: true,
    improved: true,
    previous: null,
    record: deepFreeze(incoming),
    envelope: nextEnv,
  };
}

/**
 * Bounded in-memory personal-best store strictly isolated from `createMemorySaveStore`.
 */
export function createMemoryPersonalBestStore({ maxEntries = 128 } = {}) {
  if (!Number.isSafeInteger(maxEntries) || maxEntries < 1) {
    throw new RangeError("maxEntries must be a positive safe integer");
  }
  const map = new Map();
  return Object.freeze({
    put(envelope) {
      const valid = validatePersonalBestEnvelope(envelope);
      if (!valid.ok) return valid;
      const snap = valid.value;
      const key = buildPersonalBestKey(snap.systemId, snap.profileId, snap.sha256);
      if (!map.has(key) && map.size >= maxEntries) {
        return {
          ok: false,
          code: "store_full",
          reason: `personal-best store reached limit (${maxEntries})`,
        };
      }
      map.set(key, snap);
      return { ok: true, key };
    },
    get(systemId, profileId, sha256) {
      const key = buildPersonalBestKey(systemId, profileId, sha256);
      if (!map.has(key)) return null;
      const cloned = snapshotSaveValue(map.get(key));
      if (!cloned.ok) return null;
      return deepFreeze(cloned.value);
    },
    has(systemId, profileId, sha256) {
      const key = buildPersonalBestKey(systemId, profileId, sha256);
      return map.has(key);
    },
    delete(systemId, profileId, sha256) {
      const key = buildPersonalBestKey(systemId, profileId, sha256);
      return map.delete(key);
    },
    keys: () => Object.freeze([...map.keys()].sort()),
    size: () => map.size,
  });
}

