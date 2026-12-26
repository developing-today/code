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

/**
 * Validate low-cardinality privacy-safe diagnostics payload.
 * Rejects unknown keys, raw ROM bytes, save blobs, transcripts, or usernames.
 * @param {unknown} diag
 * @returns {{ ok: true } | { ok: false, errors: string[] }}
 */
export function validateDiagnostics(diag) {
  const errors = [];
  if (!diag || typeof diag !== "object" || Array.isArray(diag)) {
    return { ok: false, errors: ["diagnostics must be a plain object"] };
  }
  for (const key of Object.keys(diag)) {
    if (!ALLOWED_DIAG_SET.has(key)) {
      errors.push(`unexpected diagnostic key: ${key}`);
      continue;
    }
    const val = diag[key];
    const t = typeof val;
    if (
      val !== null &&
      t !== "string" &&
      t !== "number" &&
      t !== "boolean"
    ) {
      errors.push(`diagnostic key '${key}' must be primitive (string/number/boolean/null)`);
    }
    if (t === "number" && !Number.isFinite(val)) {
      errors.push(`diagnostic key '${key}' must be finite`);
    }
    if (t === "string" && val.length > 64) {
      errors.push(`diagnostic key '${key}' exceeds low-cardinality length limit (64)`);
    }
  }
  for (const required of ["systemId", "profileId", "executionTier", "frameCount", "paused", "loaded", "stepMode"]) {
    if (!(required in diag)) {
      errors.push(`missing required diagnostic key: ${required}`);
    }
  }
  if (errors.length > 0) {
    return { ok: false, errors };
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
  const missing = REQUIRED_ADAPTER_METHODS.filter(
    (method) => typeof adapter[method] !== "function"
  );
  if (missing.length > 0) {
    throw new Error(`adapter missing required methods: ${missing.join(", ")}`);
  }

  const desc = adapter.describe();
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

  const diag = adapter.getDiagnostics();
  const diagRes = validateDiagnostics(diag);
  if (!diagRes.ok) {
    throw new Error(`adapter.getDiagnostics() invalid: ${diagRes.errors.join("; ")}`);
  }

  if (
    (validated.capabilities.stepMode === "frame" || validated.capabilities.stepMode === "turn") &&
    diag.instructionStep === true
  ) {
    throw new Error(
      `${validated.capabilities.stepMode}-step adapter must not falsely claim instructionStep === true`
    );
  }
  if (diag.systemId !== validated.systemId || diag.profileId !== validated.profileId) {
    throw new Error("adapter diagnostics identity does not match describe()");
  }
  if (diag.stepMode !== validated.capabilities.stepMode) {
    throw new Error("adapter diagnostics stepMode does not match describe().capabilities.stepMode");
  }

  return validated;
}
