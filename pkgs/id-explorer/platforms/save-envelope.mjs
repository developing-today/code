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
}) {
  buildSaveKey(systemId, profileId, sha256);
  if (typeof cartId !== "string" || !cartId.trim()) {
    throw new Error("cartId must be a non-empty string");
  }
  if (!Number.isSafeInteger(stateVersion) || stateVersion < 0) {
    throw new Error("stateVersion must be a non-negative safe integer");
  }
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
