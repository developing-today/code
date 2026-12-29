// Shared System Adapter Contract validator (Contract #3, Epic #31813 M1).

import { validateSystemDescriptor } from "./system-registry.mjs";

export const REQUIRED_ADAPTER_METHODS = Object.freeze([
  "describe",
  "validate",
  "load",
  "runFrame",
  "step",
  "tickTimer",
  "setInput",
  "keyDown",
  "keyUp",
  "sendText",
  "getFrame",
  "pause",
  "resume",
  "resetSameRom",
  "eject",
  "snapshot",
  "restore",
  "getDiagnostics",
]);

export const ALLOWED_DIAGNOSTIC_KEYS = Object.freeze([
  "runtimeId",
  "systemId",
  "profileId",
  "guestHash",
  "executionTier",
  "frameCount",
  "loadMs",
  "frameMs",
  "guestMs",
  "abiMs",
  "renderMs",
  "budgetMs",
  "budgetMisses",
  "fuelUsed",
  "memBytes",
  "cycles",
  "pc",
  "timers",
  "audioUnderruns",
  "halted",
  "frameDirty",
  "audioEvents",
  "paused",
  "loaded",
  "stepMode",
  "instructionStep",
  "lastErrorCode",
]);

const ALLOWED_DIAG_SET = new Set(ALLOWED_DIAGNOSTIC_KEYS);
const DANGEROUS_DIAG_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const REQUIRED_DIAGNOSTIC_KEYS = Object.freeze([
  "systemId",
  "profileId",
  "executionTier",
  "frameCount",
  "paused",
  "loaded",
  "stepMode",
]);

function isPlainRecord(value) {
  if (
    value === null ||
    typeof value !== "object" ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null || Object.getPrototypeOf(proto) === null;
}

function validateAndSnapshotDiagnostics(diag) {
  if (!diag || typeof diag !== "object") {
    return { ok: false, errors: ["diagnostics must be a plain object"] };
  }
  const snap = Object.create(null);
  const errors = [];
  try {
    if (!isPlainRecord(diag)) {
      return { ok: false, errors: ["diagnostics must be a plain object"] };
    }
    if (Object.getOwnPropertySymbols(diag).length > 0) {
      return { ok: false, errors: ["diagnostics must not contain symbol properties"] };
    }
    const ownNames = Object.getOwnPropertyNames(diag);
    if (ownNames.length > 256) {
      return { ok: false, errors: ["too many diagnostic keys (max 256)"] };
    }
    for (let i = 0; i < ownNames.length; i += 1) {
      const name = ownNames[i];
      if (DANGEROUS_DIAG_KEYS.has(name)) {
        errors.push(`forbidden diagnostic key: ${name}`);
        continue;
      }
      if (!ALLOWED_DIAG_SET.has(name)) {
        errors.push(`unexpected diagnostic key: ${name}`);
        continue;
      }
      if (!Object.prototype.propertyIsEnumerable.call(diag, name)) {
        continue;
      }
      const val = diag[name];
      snap[name] = val;
      const t = typeof val;
      if (
        val !== null &&
        t !== "string" &&
        t !== "number" &&
        t !== "boolean"
      ) {
        errors.push(`diagnostic key '${name}' must be primitive (string/number/boolean/null)`);
      }
      if (t === "number" && !Number.isFinite(val)) {
        errors.push(`diagnostic key '${name}' must be finite`);
      }
      if (t === "string" && val.length > 64) {
        errors.push(`diagnostic key '${name}' exceeds low-cardinality length limit (64)`);
      }
    }
  } catch {
    return { ok: false, errors: ["failed reading diagnostics property"] };
  }

  for (const required of REQUIRED_DIAGNOSTIC_KEYS) {
    if (!Object.hasOwn(snap, required)) {
      errors.push(`missing required diagnostic key: ${required}`);
    } else if (snap[required] === null || snap[required] === undefined) {
      errors.push(`required diagnostic key '${required}' must not be null or undefined`);
    }
  }
  if (errors.length > 0) {
    return { ok: false, errors };
  }
  return { ok: true, value: snap };
}

/**
 * Validate low-cardinality privacy-safe diagnostics payload.
 * Rejects unknown keys, raw ROM bytes, save blobs, transcripts, usernames,
 * prototype-inherited required keys, null required fields, non-plain objects,
 * and hostile Proxies/getters without throwing.
 * @param {unknown} diag
 * @returns {{ ok: true } | { ok: false, errors: string[] }}
 */
export function validateDiagnostics(diag) {
  const res = validateAndSnapshotDiagnostics(diag);
  if (!res.ok) {
    return { ok: false, errors: res.errors };
  }
  return { ok: true };
}

/**
 * Assert that an adapter implements Contract #3 faithfully.
 * @param {object} adapter
 * @returns {Readonly<object>} validated system descriptor from adapter.describe()
 */
export function assertAdapterContract(adapter) {
  if (!adapter || typeof adapter !== "object") {
    throw new Error("adapter must be an object");
  }
  const methodRefs = Object.create(null);
  const missing = [];
  for (const method of REQUIRED_ADAPTER_METHODS) {
    const fn = adapter[method];
    if (typeof fn !== "function") {
      missing.push(method);
    } else {
      methodRefs[method] = fn;
    }
  }
  if (missing.length > 0) {
    throw new Error(`adapter missing required methods: ${missing.join(", ")}`);
  }

  const desc = methodRefs.describe.call(adapter);
  const descRes = validateSystemDescriptor(desc);
  if (!descRes.ok) {
    throw new Error(`adapter.describe() invalid: ${descRes.errors.join("; ")}`);
  }
  const validated = descRes.value;
  if (!validated.compatibility) {
    throw new Error("adapter.describe() must include compatibility metadata (#32083)");
  }
  if ((validated.runtimeKind === "id-roc-platform") !== validated.rocAppPlatform) {
    throw new Error("adapter.describe() runtimeKind and rocAppPlatform contradict (#32083)");
  }

  const diag = methodRefs.getDiagnostics.call(adapter);
  const diagRes = validateAndSnapshotDiagnostics(diag);
  if (!diagRes.ok) {
    throw new Error(`adapter.getDiagnostics() invalid: ${diagRes.errors.join("; ")}`);
  }
  const snapDiag = diagRes.value;

  if (
    (validated.capabilities.stepMode === "frame" || validated.capabilities.stepMode === "turn") &&
    snapDiag.instructionStep === true
  ) {
    throw new Error(
      `${validated.capabilities.stepMode}-step adapter must not falsely claim instructionStep === true`
    );
  }
  if (snapDiag.systemId !== validated.systemId || snapDiag.profileId !== validated.profileId) {
    throw new Error("adapter diagnostics identity does not match describe()");
  }
  if (snapDiag.stepMode !== validated.capabilities.stepMode) {
    throw new Error("adapter diagnostics stepMode does not match describe().capabilities.stepMode");
  }

  return validated;
}
