// Shared System Registry (Contract #1, Epic #31813 M1).
//
// Validates, deep-freezes, and indexes console/VM system descriptors.
// Enforces commercial-safe license screening (no NC / GPL-family SPDX)
// and canonical /try/system/<systemId>/ cabinet routes.

const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const FORBIDDEN_LICENSE_RES = [
  /(?:^|[-_.+\s(])nc(?:$|[-_.+\s)0-9])/i,
  /(?:^|[-_.+\s(])(?:a|l)?gpl(?:$|[-_.+\s)0-9])/i,
  /(?:^|[-_.+\s(])sspl(?:$|[-_.+\s)0-9])/i,
  /(?:^|[-_.+\s(])busl(?:$|[-_.+\s)0-9])/i,
  /commons[-_]?clause/i,
  /proprietary/i,
  /unlicensed/i,
  /(?:^|[-_.+\s(])unknown(?:$|[-_.+\s)0-9])/i,
];

export const ALLOWED_SYSTEM_STATUSES = Object.freeze([
  "active",
  "experimental",
  "blocked-license",
  "ineligible",
]);

// A cartridge execution target is a machine profile until the ordinary ID
// app catalog has measured evidence that it is a Roc app platform.
export const ALLOWED_SYSTEM_KINDS = Object.freeze([
  "roc-app-platform/v1",
  "machine-runtime/v1",
  "fixture-subset/v1",
]);

export const ALLOWED_STEP_MODES = Object.freeze([
  "instruction",
  "frame",
  "turn",
]);

export const ALLOWED_DISPLAY_MODES = Object.freeze([
  "framebuffer",
  "tile-text",
  "text-stream",
]);

const ALLOWED_STATUS_SET = new Set(ALLOWED_SYSTEM_STATUSES);
const ALLOWED_SYSTEM_KIND_SET = new Set(ALLOWED_SYSTEM_KINDS);
const ALLOWED_STEP_MODE_SET = new Set(ALLOWED_STEP_MODES);
const ALLOWED_DISPLAY_MODE_SET = new Set(ALLOWED_DISPLAY_MODES);

export const ALLOWED_SPDX_TOKENS = Object.freeze([
  "CC0-1.0",
  "0BSD",
  "MIT",
  "MIT-0",
  "Expat",
  "ISC",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSD-3-Clause-Clear",
  "Apache-2.0",
  "Zlib",
  "Unlicense",
  "BlueOak-1.0.0",
  "CC-BY-4.0",
  "CC-BY-3.0",
  "CC-BY-SA-4.0",
  "CC-BY-SA-3.0",
  "MPL-2.0",
]);

const ALLOWED_SPDX_SET = new Set(ALLOWED_SPDX_TOKENS);

/**
 * Validate an SPDX expression against the commercial-safe policy.
 * Rejects any NC, GPL/LGPL/AGPL, SSPL, BUSL, CommonsClause, proprietary,
 * unlicensed, or unknown token anywhere in the expression.
 * @param {unknown} spdx
 * @returns {{ ok: true } | { ok: false, reason: string }}
 */
export function checkSpdxPolicy(spdx) {
  if (typeof spdx !== "string" || !spdx.trim()) {
    return { ok: false, reason: "spdx must be a non-empty string" };
  }
  for (const re of FORBIDDEN_LICENSE_RES) {
    if (re.test(spdx)) {
      return { ok: false, reason: `spdx contains forbidden license token: ${spdx}` };
    }
  }
  const tokens = spdx.match(/\(|\)|[^\s()]+/g) || [];
  if (tokens.length === 0) {
    return { ok: false, reason: "spdx expression is empty" };
  }
  let depth = 0;
  let expectOperand = true;
  let sawLeaf = false;
  for (const tok of tokens) {
    if (tok === "(") {
      if (!expectOperand) return { ok: false, reason: `unexpected '(' in spdx: ${spdx}` };
      depth += 1;
    } else if (tok === ")") {
      if (expectOperand || depth === 0) return { ok: false, reason: `unbalanced ')' in spdx: ${spdx}` };
      depth -= 1;
    } else if (tok === "AND" || tok === "OR") {
      if (expectOperand) return { ok: false, reason: `unexpected operator '${tok}' in spdx: ${spdx}` };
      expectOperand = true;
    } else {
      if (!expectOperand) return { ok: false, reason: `missing operator before '${tok}' in spdx: ${spdx}` };
      if (!ALLOWED_SPDX_SET.has(tok)) {
        return { ok: false, reason: `disallowed or unknown spdx identifier: ${tok}` };
      }
      expectOperand = false;
      sawLeaf = true;
    }
  }
  if (depth !== 0 || expectOperand || !sawLeaf) {
    return { ok: false, reason: `malformed spdx expression: ${spdx}` };
  }
  return { ok: true };
}

export function deepFreeze(value) {
  if (value === null || typeof value !== "object") return value;
  if (ArrayBuffer.isView(value)) return value;
  if (Object.isFrozen(value)) return value;
  for (const key of Object.keys(value)) {
    deepFreeze(value[key]);
  }
  return Object.freeze(value);
}

function clonePlain(value) {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(clonePlain);
  const out = {};
  for (const key of Object.keys(value)) {
    out[key] = clonePlain(value[key]);
  }
  return out;
}

const isNonEmptyString = (v) => typeof v === "string" && v.trim().length > 0;
const isPositiveNumber = (v) => typeof v === "number" && Number.isFinite(v) && v > 0;

/**
 * Validate a system descriptor against Contract #1.
 * @param {unknown} descriptor
 * @returns {{ ok: true, value: Readonly<object> } | { ok: false, errors: string[] }}
 */
export function validateSystemDescriptor(descriptor) {
  const errors = [];
  if (!descriptor || typeof descriptor !== "object" || Array.isArray(descriptor)) {
    return { ok: false, errors: ["descriptor must be a plain object"] };
  }

  const d = descriptor;
  if (!isNonEmptyString(d.systemId) || !KEBAB_RE.test(d.systemId)) {
    errors.push("systemId must be a non-empty kebab-case identifier");
  }
  if (!isNonEmptyString(d.profileId) || !KEBAB_RE.test(d.profileId)) {
    errors.push("profileId must be a non-empty kebab-case identifier");
  }
  if (!isNonEmptyString(d.displayName)) {
    errors.push("displayName must be a non-empty string");
  }
  if (!isNonEmptyString(d.runtimeId)) {
    errors.push("runtimeId must be a non-empty string");
  }
  if (!isNonEmptyString(d.declarationPath)) {
    errors.push("declarationPath must be a non-empty string");
  }
  if (!isNonEmptyString(d.adapterModule)) {
    errors.push("adapterModule must be a non-empty string");
  }
  const kind = d.kind === undefined ? "machine-runtime/v1" : d.kind;
  if (!ALLOWED_SYSTEM_KIND_SET.has(kind)) {
    errors.push(`kind must be one of: ${ALLOWED_SYSTEM_KINDS.join(", ")}`);
  }
  if (kind === "roc-app-platform/v1") {
    const evidence = d.appCompatibility;
    if (!evidence || typeof evidence !== "object" || Array.isArray(evidence)) {
      errors.push("appCompatibility is required for roc-app-platform/v1");
    } else {
      if (!isNonEmptyString(evidence.catalog)) {
        errors.push("appCompatibility.catalog must name the measured ordinary app catalog");
      }
      if (!Number.isSafeInteger(evidence.eligibleCount) || evidence.eligibleCount < 1) {
        errors.push("appCompatibility.eligibleCount must be a positive integer");
      }
      if (!Number.isSafeInteger(evidence.runnableCount) || evidence.runnableCount < 0) {
        errors.push("appCompatibility.runnableCount must be a non-negative integer");
      }
      if (!Array.isArray(evidence.exclusions)) {
        errors.push("appCompatibility.exclusions must list a reason and count for each exclusion group");
      } else if (
        evidence.exclusions.some(
          (entry) =>
            !entry ||
            typeof entry !== "object" ||
            !isNonEmptyString(entry.reason) ||
            !Number.isSafeInteger(entry.count) ||
            entry.count < 1
        )
      ) {
        errors.push("appCompatibility.exclusions entries need a non-empty reason and positive integer count");
      }
      if (!isNonEmptyString(evidence.evidenceRef)) {
        errors.push("appCompatibility.evidenceRef must identify the conformance evidence");
      }
      if (
        Number.isSafeInteger(evidence.eligibleCount) &&
        evidence.eligibleCount > 0 &&
        Number.isSafeInteger(evidence.runnableCount) &&
        evidence.runnableCount >= 0
      ) {
        if (evidence.runnableCount > evidence.eligibleCount) {
          errors.push("appCompatibility.runnableCount cannot exceed eligibleCount");
        }
        if (evidence.runnableCount * 2 <= evidence.eligibleCount) {
          errors.push("appCompatibility must show more than half of eligible apps runnable");
        }
        if (
          Array.isArray(evidence.exclusions) &&
          evidence.exclusions.every((entry) => Number.isSafeInteger(entry?.count) && entry.count > 0) &&
          evidence.exclusions.reduce((sum, entry) => sum + entry.count, 0) !==
            evidence.eligibleCount - evidence.runnableCount
        ) {
          errors.push("appCompatibility exclusion counts must account for every non-runnable eligible app");
        }
      }
    }
  } else if (d.appCompatibility !== undefined) {
    errors.push("appCompatibility is only valid for roc-app-platform/v1");
  }
  if (!ALLOWED_STATUS_SET.has(d.status)) {
    errors.push(`status must be one of: ${ALLOWED_SYSTEM_STATUSES.join(", ")}`);
  }
  if (
    !Array.isArray(d.extensions) ||
    d.extensions.length === 0 ||
    d.extensions.some((ext) => typeof ext !== "string" || !/^\.[a-z0-9]+$/.test(ext))
  ) {
    errors.push("extensions must be a non-empty array of lowercase dot-prefixed extensions");
  }

  if (!d.limits || typeof d.limits !== "object") {
    errors.push("limits must be an object");
  } else {
    for (const field of [
      "maxRomBytes",
      "maxMemoryBytes",
      "maxFuelPerFrame",
      "targetHz",
      "width",
      "height",
    ]) {
      if (!isPositiveNumber(d.limits[field])) {
        errors.push(`limits.${field} must be a positive finite number`);
      }
    }
  }

  if (!d.capabilities || typeof d.capabilities !== "object") {
    errors.push("capabilities must be an object");
  } else {
    const c = d.capabilities;
    if (!ALLOWED_DISPLAY_MODE_SET.has(c.display)) {
      errors.push(`capabilities.display must be one of: ${ALLOWED_DISPLAY_MODES.join(", ")}`);
    }
    if (c.displayFormat !== undefined && !isNonEmptyString(c.displayFormat)) {
      errors.push("capabilities.displayFormat must be a non-empty string when provided");
    }
    if (
      !Array.isArray(c.input) ||
      c.input.length === 0 ||
      c.input.some((item) => !isNonEmptyString(item))
    ) {
      errors.push("capabilities.input must be a non-empty array of strings");
    }
    if (!ALLOWED_STEP_MODE_SET.has(c.stepMode)) {
      errors.push(`capabilities.stepMode must be one of: ${ALLOWED_STEP_MODES.join(", ")}`);
    }
    if (!isNonEmptyString(c.audio)) errors.push("capabilities.audio must be a non-empty string");
    if (typeof c.save !== "boolean") errors.push("capabilities.save must be a boolean");
    if (typeof c.resetSameRom !== "boolean") {
      errors.push("capabilities.resetSameRom must be a boolean");
    }
  }

  if (!d.license || typeof d.license !== "object") {
    errors.push("license must be an object");
  } else {
    const lic = d.license;
    const spdxRes = checkSpdxPolicy(lic.spdx);
    if (!spdxRes.ok) errors.push(`license.${spdxRes.reason}`);
    if (!isNonEmptyString(lic.upstreamUrl)) {
      errors.push("license.upstreamUrl must be a non-empty string");
    } else {
      let parsedUrl = null;
      try {
        parsedUrl = new URL(lic.upstreamUrl);
      } catch {
        parsedUrl = null;
      }
      if (!parsedUrl || (parsedUrl.protocol !== "https:" && parsedUrl.protocol !== "http:")) {
        errors.push("license.upstreamUrl must be a valid http:// or https:// URL");
      }
    }
    if (!isNonEmptyString(lic.revision)) {
      errors.push("license.revision must be a non-empty string");
    }
    if (!isNonEmptyString(lic.noticesPath)) {
      errors.push("license.noticesPath must be a non-empty string");
    }
  }

  const expectedRoute =
    isNonEmptyString(d.systemId) && KEBAB_RE.test(d.systemId)
      ? `/try/system/${d.systemId}/`
      : null;
  if (!isNonEmptyString(d.cabinetRoute) || (expectedRoute && d.cabinetRoute !== expectedRoute)) {
    errors.push(`cabinetRoute must equal '${expectedRoute || "/try/system/<systemId>/"}'`);
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }
  return { ok: true, value: deepFreeze({ ...clonePlain(d), kind }) };
}

/**
 * Create an immutable system registry over validated descriptors.
 * @param {object[]} descriptors
 */
export function createSystemRegistry(descriptors = []) {
  if (!Array.isArray(descriptors)) {
    throw new TypeError("createSystemRegistry expects an array of descriptors");
  }
  const byId = new Map();
  const list = [];
  for (const raw of descriptors) {
    const res = validateSystemDescriptor(raw);
    if (!res.ok) {
      throw new Error(`Invalid system descriptor: ${res.errors.join("; ")}`);
    }
    if (byId.has(res.value.systemId)) {
      throw new Error(`Duplicate systemId in registry: ${res.value.systemId}`);
    }
    byId.set(res.value.systemId, res.value);
    list.push(res.value);
  }
  const frozenList = Object.freeze(list);
  return Object.freeze({
    list: () => frozenList,
    get: (systemId) => (typeof systemId === "string" ? byId.get(systemId) ?? null : null),
    has: (systemId) => typeof systemId === "string" && byId.has(systemId),
    listByStatus: (status) => frozenList.filter((entry) => entry.status === status),
    findByExtension: (ext) => {
      const normalized = typeof ext === "string" ? ext.toLowerCase() : "";
      return frozenList.filter((entry) => entry.extensions.includes(normalized));
    },
  });
}

export const BUILTIN_SYSTEMS = Object.freeze([
  deepFreeze({
    systemId: "wasm4",
    kind: "machine-runtime/v1",
    profileId: "wasm4-v1",
    displayName: "WASM-4",
    runtimeId: "wasm4",
    declarationPath: "pkgs/id/platforms/fantasy-console/wasm4.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/wasm4.mjs",
    status: "active",
    extensions: [".wasm"],
    limits: {
      maxRomBytes: 65536,
      maxMemoryBytes: 65536,
      maxFuelPerFrame: 1_000_000,
      targetHz: 60,
      width: 160,
      height: 160,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "2bpp-4color",
      input: ["gamepad-4", "mouse"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://wasm4.org/docs/",
      revision: "clean-room-spec-v1",
      noticesPath: "pkgs/id-explorer/platforms/notices/wasm4.json",
    },
    cabinetRoute: "/try/system/wasm4/",
  }),
]);

export const defaultRegistry = createSystemRegistry(BUILTIN_SYSTEMS);
