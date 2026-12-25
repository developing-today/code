// Cartridge Manifest validator & catalog (Contract #2, Epic #31813 M1).

import { checkSpdxPolicy, deepFreeze } from "./system-registry.mjs";

export const CARTRIDGE_MANIFEST_SCHEMA = "id.cartridge-manifest/v1";

const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const CARTRIDGE_ID_RE = /^([a-z0-9]+(?:-[a-z0-9]+)*)\/([a-z0-9]+(?:-[a-z0-9]+)*)$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const DEEP_LINK_RE =
  /^\/try\/system\/([a-z0-9]+(?:-[a-z0-9]+)*)\/cart\/([a-z0-9]+(?:-[a-z0-9]+)*)\/\?sha256=([0-9a-f]{8,64})$/;

const REQUIRED_KEYS = Object.freeze([
  "schema",
  "cartridgeId",
  "systemId",
  "profileId",
  "title",
  "creator",
  "releaseDate",
  "spdx",
  "upstreamUrl",
  "upstreamRevision",
  "sha256",
  "sizeBytes",
  "description",
  "licenseEvidence",
  "quirks",
  "keyMap",
  "deepLink",
]);

export const OPTIONAL_KEYS = Object.freeze([
  "runtimeKind",
  "rocAppPlatform",
  "compatibilityScope",
]);

const ALLOWED_MANIFEST_RUNTIME_KINDS = new Set(["cartridge-machine", "fixture-subset"]);
const ALLOWED_KEY_SET = new Set([...REQUIRED_KEYS, ...OPTIONAL_KEYS]);
const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const isNonEmptyString = (v) => typeof v === "string" && v.trim().length > 0;

function hasDangerousOwnKey(obj) {
  return Object.getOwnPropertyNames(obj).some((k) => DANGEROUS_KEYS.has(k));
}

function checkNestedObject(value, activeStack = new Set(), safeVisited = new Set()) {
  if (value === null || typeof value !== "object") return null;
  if (activeStack.has(value)) return "circular reference";
  if (safeVisited.has(value)) return null;
  activeStack.add(value);
  try {
    if (Array.isArray(value)) {
      for (const item of value) {
        const err = checkNestedObject(item, activeStack, safeVisited);
        if (err) return err;
      }
    } else {
      for (const key of Object.getOwnPropertyNames(value)) {
        if (DANGEROUS_KEYS.has(key)) {
          return `forbidden key (${key})`;
        }
        const err = checkNestedObject(value[key], activeStack, safeVisited);
        if (err) return err;
      }
    }
    safeVisited.add(value);
    return null;
  } finally {
    activeStack.delete(value);
  }
}

function isValidCalendarDate(str) {
  if (typeof str !== "string" || !DATE_RE.test(str)) return false;
  const [yStr, mStr, dStr] = str.split("-");
  const year = Number(yStr);
  const month = Number(mStr);
  const day = Number(dStr);
  if (month < 1 || month > 12 || day < 1 || day > 31) return false;
  const dt = new Date(Date.UTC(year, month - 1, day));
  return (
    dt.getUTCFullYear() === year &&
    dt.getUTCMonth() === month - 1 &&
    dt.getUTCDate() === day
  );
}

function clonePlain(value) {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(clonePlain);
  const out = {};
  for (const key of Object.keys(value)) {
    if (DANGEROUS_KEYS.has(key)) continue;
    out[key] = clonePlain(value[key]);
  }
  return out;
}

function cloneEntry(entry, optionalFields = null) {
  const out = {
    schema: entry.schema,
    cartridgeId: entry.cartridgeId,
    systemId: entry.systemId,
    profileId: entry.profileId,
    title: entry.title,
    creator: entry.creator,
    releaseDate: entry.releaseDate,
    spdx: entry.spdx,
    upstreamUrl: entry.upstreamUrl,
    upstreamRevision: entry.upstreamRevision,
    sha256: entry.sha256,
    sizeBytes: entry.sizeBytes,
    description: entry.description,
    licenseEvidence: entry.licenseEvidence,
    quirks: clonePlain(entry.quirks),
    keyMap: { ...entry.keyMap },
    deepLink: entry.deepLink,
  };
  if (optionalFields) {
    if (optionalFields.hasRuntimeKind) out.runtimeKind = optionalFields.runtimeKind;
    if (optionalFields.hasRocAppPlatform) out.rocAppPlatform = optionalFields.rocAppPlatform;
    if (optionalFields.hasCompatibilityScope) {
      out.compatibilityScope = optionalFields.compatibilityScope;
    }
  }
  return out;
}

/**
 * Validate a single cartridge manifest entry against Contract #2.
 * Optionally checks bounds and profile alignment against a system descriptor.
 * @param {unknown} entry
 * @param {object | null} [systemDescriptor]
 * @returns {{ ok: true, value: Readonly<object> } | { ok: false, errors: string[] }}
 */
export function validateCartridgeManifest(entry, systemDescriptor = null) {
  const errors = [];
  if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
    return { ok: false, errors: ["manifest entry must be a plain object"] };
  }

  for (const key of Object.getOwnPropertyNames(entry)) {
    if (DANGEROUS_KEYS.has(key)) {
      errors.push(`forbidden property: ${key}`);
    } else if (!ALLOWED_KEY_SET.has(key)) {
      errors.push(`unexpected property: ${key}`);
    }
  }
  for (const key of REQUIRED_KEYS) {
    if (!Object.prototype.hasOwnProperty.call(entry, key)) {
      errors.push(`missing required field: ${key}`);
    }
  }

  if (entry.schema !== CARTRIDGE_MANIFEST_SCHEMA) {
    errors.push(`schema must be '${CARTRIDGE_MANIFEST_SCHEMA}'`);
  }

  let parsedSys = null;
  let parsedSlug = null;
  if (typeof entry.cartridgeId !== "string") {
    errors.push("cartridgeId must be a string");
  } else {
    const m = CARTRIDGE_ID_RE.exec(entry.cartridgeId);
    if (!m) {
      errors.push("cartridgeId must match '<systemId>/<slug>' in kebab-case");
    } else {
      parsedSys = m[1];
      parsedSlug = m[2];
    }
  }

  if (!isNonEmptyString(entry.systemId) || !KEBAB_RE.test(entry.systemId)) {
    errors.push("systemId must be a non-empty kebab-case identifier");
  } else if (parsedSys && parsedSys !== entry.systemId) {
    errors.push(`cartridgeId prefix '${parsedSys}' must match systemId '${entry.systemId}'`);
  }

  if (!isNonEmptyString(entry.profileId) || !KEBAB_RE.test(entry.profileId)) {
    errors.push("profileId must be a non-empty kebab-case identifier");
  }

  for (const field of [
    "title",
    "creator",
    "upstreamUrl",
    "upstreamRevision",
    "description",
    "licenseEvidence",
  ]) {
    if (!isNonEmptyString(entry[field])) {
      errors.push(`${field} must be a non-empty string`);
    }
  }

  if (isNonEmptyString(entry.upstreamUrl)) {
    let parsedUrl = null;
    try {
      parsedUrl = new URL(entry.upstreamUrl);
    } catch {
      parsedUrl = null;
    }
    if (!parsedUrl || (parsedUrl.protocol !== "https:" && parsedUrl.protocol !== "http:")) {
      errors.push("upstreamUrl must be a valid http:// or https:// URL");
    }
  }

  if (!isValidCalendarDate(entry.releaseDate)) {
    errors.push("releaseDate must be a valid YYYY-MM-DD calendar date");
  }

  const spdxRes = checkSpdxPolicy(entry.spdx);
  if (!spdxRes.ok) {
    errors.push(spdxRes.reason);
  }

  const shaValid = typeof entry.sha256 === "string" && SHA256_RE.test(entry.sha256);
  if (!shaValid) {
    errors.push("sha256 must be a 64-character lowercase hex digest");
  }

  if (!Number.isInteger(entry.sizeBytes) || entry.sizeBytes < 1) {
    errors.push("sizeBytes must be a positive integer");
  }

  if (!entry.quirks || typeof entry.quirks !== "object" || Array.isArray(entry.quirks)) {
    errors.push("quirks must be a plain object");
  } else {
    const quirksErr = checkNestedObject(entry.quirks);
    if (quirksErr) {
      errors.push(`quirks contains ${quirksErr}`);
    }
  }

  if (!entry.keyMap || typeof entry.keyMap !== "object" || Array.isArray(entry.keyMap)) {
    errors.push("keyMap must be a string-to-string object");
  } else if (hasDangerousOwnKey(entry.keyMap)) {
    errors.push("keyMap contains forbidden key (__proto__, constructor, or prototype)");
  } else if (Object.values(entry.keyMap).some((v) => typeof v !== "string")) {
    errors.push("keyMap must be a string-to-string object");
  }

  if (typeof entry.deepLink !== "string") {
    errors.push("deepLink must be a string");
  } else {
    const dm = DEEP_LINK_RE.exec(entry.deepLink);
    if (!dm) {
      errors.push("deepLink must match '/try/system/<systemId>/cart/<slug>/?sha256=<prefix>'");
    } else {
      const [, linkSys, linkSlug, linkPrefix] = dm;
      if (parsedSys && linkSys !== parsedSys) {
        errors.push(`deepLink systemId '${linkSys}' must match '${parsedSys}'`);
      }
      if (parsedSlug && linkSlug !== parsedSlug) {
        errors.push(`deepLink slug '${linkSlug}' must match '${parsedSlug}'`);
      }
      if (shaValid && !entry.sha256.startsWith(linkPrefix)) {
        errors.push(`deepLink sha256 prefix '${linkPrefix}' does not match entry sha256`);
      }
    }
  }

  // Optional #32083 classification fields (single-read TOCTOU-safe).
  const optionalFields = {
    hasRuntimeKind: Object.prototype.hasOwnProperty.call(entry, "runtimeKind"),
    runtimeKind: undefined,
    hasRocAppPlatform: Object.prototype.hasOwnProperty.call(entry, "rocAppPlatform"),
    rocAppPlatform: undefined,
    hasCompatibilityScope: Object.prototype.hasOwnProperty.call(entry, "compatibilityScope"),
    compatibilityScope: undefined,
  };
  try {
    if (optionalFields.hasRuntimeKind) optionalFields.runtimeKind = entry.runtimeKind;
    if (optionalFields.hasRocAppPlatform) optionalFields.rocAppPlatform = entry.rocAppPlatform;
    if (optionalFields.hasCompatibilityScope) {
      optionalFields.compatibilityScope = entry.compatibilityScope;
    }
  } catch {
    return { ok: false, errors: ["failed reading optional classification field"] };
  }

  if (optionalFields.hasRuntimeKind) {
    if (!ALLOWED_MANIFEST_RUNTIME_KINDS.has(optionalFields.runtimeKind)) {
      errors.push(
        "runtimeKind on cartridge manifests must be 'cartridge-machine' or 'fixture-subset' (#32083)"
      );
    } else if (
      systemDescriptor &&
      typeof systemDescriptor.runtimeKind === "string" &&
      optionalFields.runtimeKind !== systemDescriptor.runtimeKind
    ) {
      errors.push(
        `manifest runtimeKind '${optionalFields.runtimeKind}' does not match system runtimeKind '${systemDescriptor.runtimeKind}'`
      );
    }
  }
  if (optionalFields.hasRocAppPlatform && optionalFields.rocAppPlatform !== false) {
    errors.push("rocAppPlatform must be false on cartridge manifests (#32083)");
  }
  if (
    optionalFields.hasCompatibilityScope &&
    (!isNonEmptyString(optionalFields.compatibilityScope) ||
      optionalFields.compatibilityScope.length > 512)
  ) {
    errors.push("compatibilityScope must be a non-empty string (<= 512 chars)");
  }

  if (systemDescriptor) {
    if (entry.systemId !== systemDescriptor.systemId) {
      errors.push(
        `manifest systemId '${entry.systemId}' does not match system '${systemDescriptor.systemId}'`
      );
    }
    if (entry.profileId !== systemDescriptor.profileId) {
      errors.push(
        `manifest profileId '${entry.profileId}' does not match system profile '${systemDescriptor.profileId}'`
      );
    }
    if (
      Number.isInteger(entry.sizeBytes) &&
      entry.sizeBytes > systemDescriptor.limits.maxRomBytes
    ) {
      errors.push(
        `sizeBytes (${entry.sizeBytes}) exceeds system maxRomBytes (${systemDescriptor.limits.maxRomBytes})`
      );
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }
  return { ok: true, value: deepFreeze(cloneEntry(entry, optionalFields)) };
}

/**
 * Create an immutable, searchable cartridge catalog validated against a registry.
 * @param {object[]} entries
 * @param {object} registry
 */
export function createCartridgeCatalog(entries = [], registry = null) {
  if (!Array.isArray(entries)) {
    throw new TypeError("createCartridgeCatalog expects an array of manifest entries");
  }
  const byId = new Map();
  const list = [];
  for (const raw of entries) {
    const sys = registry ? registry.get(raw?.systemId) : null;
    if (registry && !sys) {
      throw new Error(`Unknown systemId in cartridge manifest: ${raw?.systemId}`);
    }
    const res = validateCartridgeManifest(raw, sys);
    if (!res.ok) {
      throw new Error(`Invalid cartridge manifest '${raw?.cartridgeId}': ${res.errors.join("; ")}`);
    }
    if (byId.has(res.value.cartridgeId)) {
      throw new Error(`Duplicate cartridgeId in catalog: ${res.value.cartridgeId}`);
    }
    byId.set(res.value.cartridgeId, res.value);
    list.push(res.value);
  }
  const frozenList = Object.freeze(list);

  return Object.freeze({
    list: () => frozenList,
    get: (cartridgeId) => (typeof cartridgeId === "string" ? byId.get(cartridgeId) ?? null : null),
    findBySystem: (systemId, profileId = null) =>
      frozenList.filter(
        (e) => e.systemId === systemId && (profileId === null || e.profileId === profileId)
      ),
    search: ({ systemId = null, profileId = null, query = "" } = {}) => {
      const q = typeof query === "string" ? query.trim().toLowerCase() : "";
      return frozenList.filter((e) => {
        if (systemId && e.systemId !== systemId) return false;
        if (profileId && e.profileId !== profileId) return false;
        if (!q) return true;
        return (
          e.title.toLowerCase().includes(q) ||
          e.creator.toLowerCase().includes(q) ||
          e.cartridgeId.toLowerCase().includes(q) ||
          e.description.toLowerCase().includes(q)
        );
      });
    },
  });
}
