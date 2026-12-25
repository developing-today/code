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

function assertNoDangerousKeys(value, activeStack = new Set(), safeVisited = new Set()) {
  if (value === null || typeof value !== "object") return { ok: true };
  if (activeStack.has(value)) {
    return { ok: false, code: "circular_payload", reason: "payload contains circular reference" };
  }
  if (safeVisited.has(value)) return { ok: true };
  activeStack.add(value);
  try {
    if (ArrayBuffer.isView(value)) {
      for (const key of DANGEROUS_KEYS) {
        if (Object.prototype.hasOwnProperty.call(value, key)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
        }
      }
      safeVisited.add(value);
      return { ok: true };
    }
    if (Array.isArray(value)) {
      for (const item of value) {
        const res = assertNoDangerousKeys(item, activeStack, safeVisited);
        if (!res.ok) return res;
      }
      safeVisited.add(value);
      return { ok: true };
    }
    for (const key of Object.getOwnPropertyNames(value)) {
      if (DANGEROUS_KEYS.has(key)) {
        return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
      }
      const res = assertNoDangerousKeys(value[key], activeStack, safeVisited);
      if (!res.ok) return res;
    }
    safeVisited.add(value);
    return { ok: true };
  } finally {
    activeStack.delete(value);
  }
}

function safeClone(value, state = { count: 0 }) {
  if (value === null || typeof value !== "object") return value;
  state.count += 1;
  if (state.count > MAX_CLONE_NODES) {
    throw new RangeError(`payload exceeds max clone nodes (${MAX_CLONE_NODES})`);
  }
  if (value instanceof Uint8Array) return new Uint8Array(value);
  if (Array.isArray(value)) return value.map((item) => safeClone(item, state));
  const out = {};
  for (const key of Object.keys(value)) {
    out[key] = safeClone(value[key], state);
  }
  return out;
}

/**
 * Build canonical isolated storage key:
 *   id:vm:v1:<systemId>:<profileId>:<cartDigestSha256>
 * Rejects colon injection, non-kebab ids, and invalid SHA-256 digests.
 */
export function buildSaveKey(systemId, profileId, cartDigestSha256) {
  if (typeof systemId !== "string" || !KEBAB_RE.test(systemId)) {
    throw new Error(`Invalid systemId for save key: ${String(systemId)}`);
  }
  if (typeof profileId !== "string" || !KEBAB_RE.test(profileId)) {
    throw new Error(`Invalid profileId for save key: ${String(profileId)}`);
  }
  if (typeof cartDigestSha256 !== "string" || !SHA256_RE.test(cartDigestSha256)) {
    throw new Error(`Invalid sha256 digest for save key: ${String(cartDigestSha256)}`);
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
  if (!Number.isInteger(stateVersion) || stateVersion < 0) {
    throw new Error("stateVersion must be a non-negative integer");
  }
  const keyCheck = assertNoDangerousKeys(payload);
  if (!keyCheck.ok) {
    throw new Error(keyCheck.reason);
  }
  return deepFreeze({
    schema: SAVE_SCHEMA,
    systemId,
    profileId,
    cartId,
    sha256,
    stateVersion,
    payload: safeClone(payload),
  });
}

/**
 * Strictly validate an envelope against expected cartridge identity.
 * @param {unknown} blob
 * @param {{ systemId?: string, profileId?: string, sha256?: string, cartId?: string }} [expected]
 * @returns {{ ok: true, value: object } | { ok: false, code: string, reason: string }}
 */
export function validateSaveEnvelope(blob, expected = {}) {
  if (!blob || typeof blob !== "object" || Array.isArray(blob)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must be an object" };
  }
  const danger = assertNoDangerousKeys(blob);
  if (!danger.ok) return danger;

  if (blob.schema !== SAVE_SCHEMA) {
    return {
      ok: false,
      code: "schema_mismatch",
      reason: `expected schema '${SAVE_SCHEMA}', got '${String(blob.schema)}'`,
    };
  }
  if (typeof blob.systemId !== "string" || !KEBAB_RE.test(blob.systemId)) {
    return { ok: false, code: "invalid_system_id", reason: "envelope systemId is invalid" };
  }
  if (typeof blob.profileId !== "string" || !KEBAB_RE.test(blob.profileId)) {
    return { ok: false, code: "invalid_profile_id", reason: "envelope profileId is invalid" };
  }
  if (typeof blob.sha256 !== "string" || !SHA256_RE.test(blob.sha256)) {
    return { ok: false, code: "invalid_sha256", reason: "envelope sha256 must be 64 lowercase hex chars" };
  }
  if (typeof blob.cartId !== "string" || !blob.cartId.trim()) {
    return { ok: false, code: "invalid_cart_id", reason: "envelope cartId must be a non-empty string" };
  }
  if (!Number.isInteger(blob.stateVersion) || blob.stateVersion < 0) {
    return {
      ok: false,
      code: "invalid_state_version",
      reason: "stateVersion must be a non-negative integer",
    };
  }
  if (!("payload" in blob)) {
    return { ok: false, code: "missing_payload", reason: "save envelope missing payload" };
  }

  if (expected.systemId !== undefined && blob.systemId !== expected.systemId) {
    return {
      ok: false,
      code: "system_mismatch",
      reason: `save systemId '${blob.systemId}' does not match '${expected.systemId}'`,
    };
  }
  if (expected.profileId !== undefined && blob.profileId !== expected.profileId) {
    return {
      ok: false,
      code: "profile_mismatch",
      reason: `save profileId '${blob.profileId}' does not match '${expected.profileId}'`,
    };
  }
  if (expected.sha256 !== undefined && blob.sha256 !== expected.sha256) {
    return {
      ok: false,
      code: "digest_mismatch",
      reason: `save sha256 '${blob.sha256}' does not match '${expected.sha256}'`,
    };
  }
  if (expected.cartId !== undefined && blob.cartId !== expected.cartId) {
    return {
      ok: false,
      code: "cart_mismatch",
      reason: `save cartId '${blob.cartId}' does not match '${expected.cartId}'`,
    };
  }

  try {
    return { ok: true, value: deepFreeze(safeClone(blob)) };
  } catch (err) {
    if (err instanceof RangeError) {
      return { ok: false, code: "payload_too_complex", reason: err.message };
    }
    throw err;
  }
}

/**
 * Pure step-by-step migration of an id.vm-save/v1 envelope.
 * Refuses unknown future stateVersion > currentVersion WITHOUT mutating input.
 * @param {object} blob
 * @param {{ currentVersion: number, migrations?: Record<number, (payload: any) => any> }} opts
 */
export function migrateSaveEnvelope(blob, { currentVersion, migrations = {} } = {}) {
  const valid = validateSaveEnvelope(blob);
  if (!valid.ok) return valid;
  if (!Number.isInteger(currentVersion) || currentVersion < 0) {
    return { ok: false, code: "invalid_target_version", reason: "currentVersion must be a non-negative integer" };
  }

  if (blob.stateVersion > currentVersion) {
    return {
      ok: false,
      code: "future_state_version",
      reason: `save stateVersion ${blob.stateVersion} is newer than supported ${currentVersion}; preserved unmodified`,
    };
  }

  let version = blob.stateVersion;
  let payload = safeClone(blob.payload);
  while (version < currentVersion) {
    const migrateFn = migrations[version];
    if (typeof migrateFn !== "function") {
      return {
        ok: false,
        code: "missing_migration",
        reason: `no migration defined from stateVersion ${version} to ${version + 1}`,
      };
    }
    const nextPayload = migrateFn(safeClone(payload));
    const check = assertNoDangerousKeys(nextPayload);
    if (!check.ok) return check;
    payload = nextPayload;
    version += 1;
  }

  return {
    ok: true,
    value: deepFreeze({
      schema: SAVE_SCHEMA,
      systemId: blob.systemId,
      profileId: blob.profileId,
      cartId: blob.cartId,
      sha256: blob.sha256,
      stateVersion: version,
      payload: safeClone(payload),
    }),
  };
}

/**
 * Bounded in-memory save store matching Contract #4 isolation guarantees.
 * Refuses mismatched/invalid envelopes without overwriting prior valid saves.
 */
export function createMemorySaveStore({ maxEntries = 128 } = {}) {
  if (!Number.isInteger(maxEntries) || maxEntries < 1) {
    throw new RangeError("maxEntries must be a positive integer");
  }
  const map = new Map();
  return Object.freeze({
    put(envelope) {
      const valid = validateSaveEnvelope(envelope);
      if (!valid.ok) return valid;
      const key = buildSaveKey(envelope.systemId, envelope.profileId, envelope.sha256);
      if (!map.has(key) && map.size >= maxEntries) {
        return { ok: false, code: "store_full", reason: `save store reached limit (${maxEntries})` };
      }
      map.set(key, deepFreeze(safeClone(envelope)));
      return { ok: true, key };
    },
    get(systemId, profileId, sha256) {
      const key = buildSaveKey(systemId, profileId, sha256);
      return map.has(key) ? map.get(key) : null;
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
