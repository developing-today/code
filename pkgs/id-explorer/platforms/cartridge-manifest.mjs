// Cartridge Manifest validator & catalog (Contract #2, Epic #31813 M1).

import { checkSpdxPolicy, deepFreeze } from "./system-registry.mjs";

export const CARTRIDGE_MANIFEST_SCHEMA = "id.cartridge-manifest/v1";

const KEBAB_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const CARTRIDGE_ID_RE = /^([a-z0-9]+(?:-[a-z0-9]+)*)\/([a-z0-9]+(?:-[a-z0-9]+)*)$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const COMMIT_SHA40_RE = /^[0-9a-f]{40}$/;
const CONTROL_CHAR_RE = /[\x00-\x1f\x7f]/;
const GITHUB_COMMIT_PATH_RE = /^\/[^/]+\/[^/]+\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const RAW_GITHUB_SHA_RE = /^\/[^/]+\/[^/]+\/([0-9a-f]{40})\/.+$/;
const URL_SHA_SEGMENT_RE = /\/([0-9a-f]{40})(?:\/|$)/;
const FORBIDDEN_VENDOR_REF_RE =
  /\/refs\/(?:heads|tags)\/|(?:^|\/)(?:tree|blob|raw|commits)\/(?:main|master|HEAD|v?\d+\.\d+(?:\.\d+)?)(?:\/|$)/i;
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
  "vendorUrl",
  "vendorRevision",
  "licenseState",
  "boardId",
]);

const ALLOWED_MANIFEST_RUNTIME_KINDS = new Set(["cartridge-machine", "fixture-subset"]);
const ALLOWED_LICENSE_STATES = new Set(["declared", "detected", "disagreement", "unknown"]);
const SHIPPABLE_LICENSE_STATES = new Set(["declared", "detected"]);
const ALLOWED_KEY_SET = new Set([...REQUIRED_KEYS, ...OPTIONAL_KEYS]);
const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const isNonEmptyString = (v) => typeof v === "string" && v.trim().length > 0;

const MAX_MANIFEST_NODES = 1024;
const MAX_MANIFEST_SLOTS = 4096;

function hasUnsafeUrlPathSegments(rawUrl, pathname) {
  const pathsToCheck = [pathname];
  if (typeof rawUrl === "string") {
    const schemeIdx = rawUrl.indexOf("://");
    if (schemeIdx >= 0) {
      const rest = rawUrl.slice(schemeIdx + 3);
      const pathStart = rest.search(/[/?#\\]/);
      if (pathStart >= 0 && rest[pathStart] !== "?" && rest[pathStart] !== "#") {
        const afterHost = rest.slice(pathStart);
        const endIdx = afterHost.search(/[?#]/);
        const rawPath = endIdx >= 0 ? afterHost.slice(0, endIdx) : afterHost;
        if (rawPath.includes("\\")) return true;
        pathsToCheck.push(rawPath);
      }
    }
  }
  for (const p of pathsToCheck) {
    for (const seg of p.split("/")) {
      let decoded = seg;
      try {
        decoded = decodeURIComponent(seg);
      } catch {}
      let decodedTwice = decoded;
      try {
        decodedTwice = decodeURIComponent(decoded);
      } catch {}
      for (const candidate of [seg, decoded, decodedTwice]) {
        if (
          candidate === "." ||
          candidate === ".." ||
          candidate.includes("/") ||
          candidate.includes("\\") ||
          CONTROL_CHAR_RE.test(candidate)
        ) {
          return true;
        }
      }
    }
  }
  return false;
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

function snapshotManifestInput(root, maxNodes = MAX_MANIFEST_NODES, maxSlots = MAX_MANIFEST_SLOTS) {
  if (!root || typeof root !== "object") {
    return { ok: false, error: "manifest entry must be a plain object" };
  }
  try {
    if (Array.isArray(root) || ArrayBuffer.isView(root) || !isPlainRecord(root)) {
      return { ok: false, error: "manifest entry must be a plain object" };
    }
    const ancestors = new Set([root]);
    let nodeCount = 1;
    let slotCount = 0;

    const inspectContainerKeys = (obj, isArray, isRoot, pathLabel) => {
      if (Object.getOwnPropertySymbols(obj).length > 0) {
        return { ok: false, error: `${pathLabel} must not contain symbol properties` };
      }
      const ownNames = Object.getOwnPropertyNames(obj);
      if (isArray) {
        const len = obj.length;
        if (!Number.isInteger(len) || len < 0 || slotCount + len > maxSlots) {
          return { ok: false, error: `${pathLabel} exceeds max slots (${maxSlots})` };
        }
        slotCount += len;
        for (let i = 0; i < ownNames.length; i += 1) {
          const name = ownNames[i];
          if (DANGEROUS_KEYS.has(name)) {
            return { ok: false, error: `${pathLabel} contains forbidden key '${name}'` };
          }
          if (!isCanonicalArrayIndex(name, len)) {
            return { ok: false, error: `${pathLabel} array contains unexpected own key '${name}'` };
          }
        }
        const indices = new Array(len);
        for (let i = 0; i < len; i += 1) indices[i] = i;
        return { ok: true, keys: indices, dst: new Array(len) };
      }
      if (slotCount + ownNames.length > maxSlots) {
        return { ok: false, error: `${pathLabel} exceeds max slots (${maxSlots})` };
      }
      slotCount += ownNames.length;
      const copyKeys = [];
      for (let i = 0; i < ownNames.length; i += 1) {
        const name = ownNames[i];
        if (DANGEROUS_KEYS.has(name)) {
          return {
            ok: false,
            error: isRoot
              ? `forbidden property: ${name}`
              : `${pathLabel} contains forbidden key '${name}'`,
          };
        }
        if (isRoot && !ALLOWED_KEY_SET.has(name)) {
          return { ok: false, error: `unexpected property: ${name}` };
        }
        if (Object.prototype.propertyIsEnumerable.call(obj, name)) {
          copyKeys.push(name);
        }
      }
      return { ok: true, keys: copyKeys, dst: {} };
    };

    const rootKeysRes = inspectContainerKeys(root, false, true, "manifest");
    if (!rootKeysRes.ok) return rootKeysRes;
    const rootOut = rootKeysRes.dst;

    const stack = [
      {
        src: root,
        dst: rootOut,
        keys: rootKeysRes.keys,
        index: 0,
        isArray: false,
        isRoot: true,
        pathLabel: "manifest",
      },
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

      const childLabel = frame.isRoot ? String(key) : frame.pathLabel;
      const val = frame.src[key];
      const t = typeof val;
      if (t === "function" || t === "symbol" || t === "bigint") {
        return { ok: false, error: `${childLabel} contains unsupported value type '${t}'` };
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
      if (ArrayBuffer.isView(val)) {
        return { ok: false, error: `${childLabel} must not contain binary views` };
      }
      if (ancestors.has(val)) {
        return { ok: false, error: `${childLabel} contains circular reference` };
      }
      nodeCount += 1;
      if (nodeCount > maxNodes) {
        return { ok: false, error: `${childLabel} exceeds max nodes (${maxNodes})` };
      }
      const childIsArray = Array.isArray(val);
      if (!childIsArray && !isPlainRecord(val)) {
        return { ok: false, error: `${childLabel} contains non-plain object` };
      }
      const childKeysRes = inspectContainerKeys(val, childIsArray, false, childLabel);
      if (!childKeysRes.ok) return childKeysRes;
      const childDst = childKeysRes.dst;
      if (frame.isArray) {
        frame.dst[key] = childDst;
      } else {
        Object.defineProperty(frame.dst, key, {
          value: childDst,
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
      ancestors.add(val);
      stack.push({
        src: val,
        dst: childDst,
        keys: childKeysRes.keys,
        index: 0,
        isArray: childIsArray,
        isRoot: false,
        pathLabel: childLabel,
      });
    }
    return { ok: true, value: rootOut };
  } catch {
    return { ok: false, error: "failed reading manifest property" };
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

function snapshotSystemDescriptorRef(systemDescriptor) {
  if (systemDescriptor === null || systemDescriptor === undefined) {
    return { ok: true, value: null };
  }
  try {
    if (
      typeof systemDescriptor !== "object" ||
      Array.isArray(systemDescriptor) ||
      ArrayBuffer.isView(systemDescriptor) ||
      !isPlainRecord(systemDescriptor)
    ) {
      return { ok: false, error: "systemDescriptor must be a plain object" };
    }
    const systemId = systemDescriptor.systemId;
    const profileId = systemDescriptor.profileId;
    const runtimeKind = systemDescriptor.runtimeKind;
    const rocAppPlatform = systemDescriptor.rocAppPlatform;
    const limits = systemDescriptor.limits;
    const maxRomBytes =
      limits && typeof limits === "object" && !Array.isArray(limits)
        ? limits.maxRomBytes
        : undefined;
    return {
      ok: true,
      value: { systemId, profileId, runtimeKind, rocAppPlatform, maxRomBytes },
    };
  } catch {
    return { ok: false, error: "failed reading systemDescriptor property" };
  }
}

function formatSafeLabel(value) {
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  return typeof value;
}

function validateSnapshottedManifest(m, systemDescriptor = null) {
  const sysRes = snapshotSystemDescriptorRef(systemDescriptor);
  if (!sysRes.ok) {
    return { ok: false, errors: [sysRes.error] };
  }

  const sys = sysRes.value;
  const errors = [];

  for (const key of REQUIRED_KEYS) {
    if (!Object.prototype.hasOwnProperty.call(m, key)) {
      errors.push(`missing required field: ${key}`);
    }
  }

  if (m.schema !== CARTRIDGE_MANIFEST_SCHEMA) {
    errors.push(`schema must be '${CARTRIDGE_MANIFEST_SCHEMA}'`);
  }

  let parsedSys = null;
  let parsedSlug = null;
  if (typeof m.cartridgeId !== "string") {
    errors.push("cartridgeId must be a string");
  } else {
    const match = CARTRIDGE_ID_RE.exec(m.cartridgeId);
    if (!match) {
      errors.push("cartridgeId must match '<systemId>/<slug>' in kebab-case");
    } else {
      parsedSys = match[1];
      parsedSlug = match[2];
    }
  }

  if (!isNonEmptyString(m.systemId) || !KEBAB_RE.test(m.systemId)) {
    errors.push("systemId must be a non-empty kebab-case identifier");
  } else if (parsedSys && parsedSys !== m.systemId) {
    errors.push(`cartridgeId prefix '${parsedSys}' must match systemId '${m.systemId}'`);
  }

  if (!isNonEmptyString(m.profileId) || !KEBAB_RE.test(m.profileId)) {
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
    if (!isNonEmptyString(m[field])) {
      errors.push(`${field} must be a non-empty string`);
    }
  }

  const isOriginalInRepo =
    m.upstreamRevision === "original" &&
    m.upstreamUrl === "https://github.com/developing-today/code";
  const upstreamRevValid =
    typeof m.upstreamRevision === "string" && COMMIT_SHA40_RE.test(m.upstreamRevision);

  if (isNonEmptyString(m.upstreamRevision) && !isOriginalInRepo && !upstreamRevValid) {
    errors.push(
      "upstreamRevision must be a 40-character lowercase hex commit SHA (or 'original' for in-repo developing-today/code fixtures)"
    );
  }

  if (isNonEmptyString(m.upstreamUrl)) {
    if (CONTROL_CHAR_RE.test(m.upstreamUrl)) {
      errors.push("upstreamUrl must not contain control characters");
    } else {
      let parsedUrl = null;
      try {
        parsedUrl = new URL(m.upstreamUrl);
      } catch {
        parsedUrl = null;
      }
      if (!parsedUrl || (parsedUrl.protocol !== "https:" && parsedUrl.protocol !== "http:")) {
        errors.push("upstreamUrl must be a valid http:// or https:// URL");
      } else if (parsedUrl.username || parsedUrl.password) {
        errors.push("upstreamUrl must not contain userinfo");
      } else if (parsedUrl.hostname.endsWith(".")) {
        errors.push("upstreamUrl hostname must not end with a trailing dot");
      } else if (hasUnsafeUrlPathSegments(m.upstreamUrl, parsedUrl.pathname)) {
        errors.push("upstreamUrl must not contain dot or encoded separator path segments");
      } else if (!isOriginalInRepo) {
        if (FORBIDDEN_VENDOR_REF_RE.test(parsedUrl.pathname)) {
          errors.push(
            "upstreamUrl must not use branch or tag refs (/refs/heads/, /refs/tags/, or branch/tag path segments)"
          );
        } else {
          const host = parsedUrl.hostname.toLowerCase();
          let shaMatch = null;
          if (host === "github.com" || host === "www.github.com") {
            shaMatch = GITHUB_COMMIT_PATH_RE.exec(parsedUrl.pathname);
          } else if (host === "raw.githubusercontent.com") {
            shaMatch = RAW_GITHUB_SHA_RE.exec(parsedUrl.pathname);
          } else {
            shaMatch = URL_SHA_SEGMENT_RE.exec(parsedUrl.pathname);
          }
          if (!shaMatch) {
            errors.push("upstreamUrl must be pinned to a 40-character lowercase hex commit SHA");
          } else if (upstreamRevValid && shaMatch[1] !== m.upstreamRevision) {
            errors.push(
              `upstreamUrl commit SHA '${shaMatch[1]}' does not match upstreamRevision '${m.upstreamRevision}'`
            );
          }
        }
      }
    }
  }

  if (!isValidCalendarDate(m.releaseDate)) {
    errors.push("releaseDate must be a valid YYYY-MM-DD calendar date");
  }

  const spdxRes = checkSpdxPolicy(m.spdx);
  if (!spdxRes.ok) {
    errors.push(spdxRes.reason);
  }

  const shaValid = typeof m.sha256 === "string" && SHA256_RE.test(m.sha256);
  if (!shaValid) {
    errors.push("sha256 must be a 64-character lowercase hex digest");
  }

  if (!Number.isSafeInteger(m.sizeBytes) || m.sizeBytes < 1) {
    errors.push("sizeBytes must be a positive safe integer");
  }

  if (!m.quirks || typeof m.quirks !== "object" || Array.isArray(m.quirks)) {
    errors.push("quirks must be a plain object");
  }

  if (!m.keyMap || typeof m.keyMap !== "object" || Array.isArray(m.keyMap)) {
    errors.push("keyMap must be a string-to-string object");
  } else if (Object.values(m.keyMap).some((v) => typeof v !== "string")) {
    errors.push("keyMap must be a string-to-string object");
  }

  if (typeof m.deepLink !== "string") {
    errors.push("deepLink must be a string");
  } else {
    const dm = DEEP_LINK_RE.exec(m.deepLink);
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
      if (shaValid && !m.sha256.startsWith(linkPrefix)) {
        errors.push(`deepLink sha256 prefix '${linkPrefix}' does not match entry sha256`);
      }
    }
  }

  // Optional #32083 classification fields (already snapshotted in single read).
  const hasRuntimeKind = Object.prototype.hasOwnProperty.call(m, "runtimeKind");
  const hasRocAppPlatform = Object.prototype.hasOwnProperty.call(m, "rocAppPlatform");
  const hasCompatibilityScope = Object.prototype.hasOwnProperty.call(m, "compatibilityScope");

  if (hasRuntimeKind) {
    if (!ALLOWED_MANIFEST_RUNTIME_KINDS.has(m.runtimeKind)) {
      errors.push(
        "runtimeKind on cartridge manifests must be 'cartridge-machine' or 'fixture-subset' (#32083)"
      );
    } else if (
      sys &&
      typeof sys.runtimeKind === "string" &&
      m.runtimeKind !== sys.runtimeKind
    ) {
      errors.push(
        `manifest runtimeKind '${formatSafeLabel(m.runtimeKind)}' does not match system runtimeKind '${formatSafeLabel(sys.runtimeKind)}'`
      );
    }
  }
  if (hasRocAppPlatform && m.rocAppPlatform !== false) {
    errors.push("rocAppPlatform must be false on cartridge manifests (#32083)");
  }
  if (
    hasCompatibilityScope &&
    (!isNonEmptyString(m.compatibilityScope) || m.compatibilityScope.length > 512)
  ) {
    errors.push("compatibilityScope must be a non-empty string (<= 512 chars)");
  }

  if (Object.prototype.hasOwnProperty.call(m, "boardId")) {
    const bm = typeof m.boardId === "string"
      ? /^system:([a-z0-9-]+):cart:([a-z0-9-]+)$/.exec(m.boardId)
      : null;
    if (!bm) {
      errors.push("boardId must match 'system:<systemId|profileId>:cart:<slug>'");
    } else {
      const [, bSys, bSlug] = bm;
      if (parsedSlug && bSlug !== parsedSlug) {
        errors.push(`boardId slug '${bSlug}' must match '${parsedSlug}'`);
      }
      if (bSys !== m.profileId && bSys !== m.systemId) {
        errors.push(`boardId system '${bSys}' must match profileId '${m.profileId}' or systemId '${m.systemId}'`);
      }
    }
  }

  // Optional vendor mirror & license ingest state fields (Interface Contract #2).
  const hasVendorUrl = Object.prototype.hasOwnProperty.call(m, "vendorUrl");
  const hasVendorRevision = Object.prototype.hasOwnProperty.call(m, "vendorRevision");
  const hasLicenseState = Object.prototype.hasOwnProperty.call(m, "licenseState");

  const vendorRevValid =
    hasVendorRevision && typeof m.vendorRevision === "string" && COMMIT_SHA40_RE.test(m.vendorRevision);
  if (hasVendorRevision && !vendorRevValid) {
    errors.push("vendorRevision must be a 40-character lowercase hex commit SHA");
  }

  if (hasVendorUrl) {
    if (!hasVendorRevision) {
      errors.push("vendorUrl requires a matching 40-character lowercase hex vendorRevision");
    }
    if (typeof m.vendorUrl === "string" && CONTROL_CHAR_RE.test(m.vendorUrl)) {
      errors.push("vendorUrl must not contain control characters");
    } else {
      let parsedVendorUrl = null;
      if (isNonEmptyString(m.vendorUrl)) {
        try {
          parsedVendorUrl = new URL(m.vendorUrl);
        } catch {
          parsedVendorUrl = null;
        }
      }
      if (
        !parsedVendorUrl ||
        (parsedVendorUrl.protocol !== "https:" && parsedVendorUrl.protocol !== "http:")
      ) {
        errors.push("vendorUrl must be a valid http:// or https:// URL");
      } else if (parsedVendorUrl.username || parsedVendorUrl.password) {
        errors.push("vendorUrl must not contain userinfo");
      } else if (parsedVendorUrl.hostname.endsWith(".")) {
        errors.push("vendorUrl hostname must not end with a trailing dot");
      } else if (hasUnsafeUrlPathSegments(m.vendorUrl, parsedVendorUrl.pathname)) {
        errors.push("vendorUrl must not contain dot or encoded separator path segments");
      } else if (FORBIDDEN_VENDOR_REF_RE.test(parsedVendorUrl.pathname)) {
        errors.push(
          "vendorUrl must not use branch or tag refs (/refs/heads/, /refs/tags/, or branch/tag path segments)"
        );
      } else {
        const host = parsedVendorUrl.hostname.toLowerCase();
        let shaMatch = null;
        if (host === "github.com" || host === "www.github.com") {
          shaMatch = GITHUB_COMMIT_PATH_RE.exec(parsedVendorUrl.pathname);
        } else if (host === "raw.githubusercontent.com") {
          shaMatch = RAW_GITHUB_SHA_RE.exec(parsedVendorUrl.pathname);
        } else {
          shaMatch = URL_SHA_SEGMENT_RE.exec(parsedVendorUrl.pathname);
        }
        if (!shaMatch) {
          errors.push("vendorUrl must be pinned to a 40-character lowercase hex commit SHA");
        } else if (vendorRevValid && shaMatch[1] !== m.vendorRevision) {
          errors.push(
            `vendorUrl commit SHA '${shaMatch[1]}' does not match vendorRevision '${m.vendorRevision}'`
          );
        }
      }
    }
  }

  if (hasLicenseState) {
    if (typeof m.licenseState !== "string" || !ALLOWED_LICENSE_STATES.has(m.licenseState)) {
      errors.push("licenseState must be one of 'declared', 'detected', 'disagreement', 'unknown'");
    } else if (!SHIPPABLE_LICENSE_STATES.has(m.licenseState)) {
      errors.push(
        `licenseState '${m.licenseState}' is not shippable; resolve disagreement/unknown before admitting to cartridge manifests`
      );
    }
  }

  if (sys) {
    if (sys.runtimeKind === "id-roc-platform" || sys.rocAppPlatform === true) {
      errors.push(
        "cartridge manifests cannot target an id-roc-platform systemDescriptor (#32083)"
      );
    }
    if (m.systemId !== sys.systemId) {
      errors.push(
        `manifest systemId '${formatSafeLabel(m.systemId)}' does not match system '${formatSafeLabel(sys.systemId)}'`
      );
    }
    if (m.profileId !== sys.profileId) {
      errors.push(
        `manifest profileId '${formatSafeLabel(m.profileId)}' does not match system profile '${formatSafeLabel(sys.profileId)}'`
      );
    }
    if (
      Number.isSafeInteger(m.sizeBytes) &&
      typeof sys.maxRomBytes === "number" &&
      Number.isFinite(sys.maxRomBytes) &&
      m.sizeBytes > sys.maxRomBytes
    ) {
      errors.push(
        `sizeBytes (${m.sizeBytes}) exceeds system maxRomBytes (${sys.maxRomBytes})`
      );
    }
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }
  return { ok: true, value: deepFreeze(m) };
}

/**
 * Validate a single cartridge manifest entry against Contract #2.
 * Snapshots all input properties in a single read (TOCTOU safe) before validating
 * and freezing. Optionally checks bounds, runtime kind, and profile alignment
 * against a system descriptor.
 * @param {unknown} entry
 * @param {object | null} [systemDescriptor]
 * @returns {{ ok: true, value: Readonly<object> } | { ok: false, errors: string[] }}
 */
export function validateCartridgeManifest(entry, systemDescriptor = null) {
  const snapRes = snapshotManifestInput(entry);
  if (!snapRes.ok) {
    return { ok: false, errors: [snapRes.error] };
  }
  return validateSnapshottedManifest(snapRes.value, systemDescriptor);
}

/**
 * Create an immutable, searchable cartridge catalog validated against a registry.
 * Snapshots each entry strictly once before registry lookup and validation (TOCTOU safe)
 * and formats error labels without invoking object/Symbol coercions.
 * @param {object[]} entries
 * @param {object | null} [registry]
 */
export function createCartridgeCatalog(entries = [], registry = null) {
  let len;
  try {
    if (!Array.isArray(entries)) {
      throw new TypeError("createCartridgeCatalog expects an array of manifest entries");
    }
    len = entries.length;
    if (!Number.isSafeInteger(len) || len < 0) {
      throw new TypeError("createCartridgeCatalog expects an array of manifest entries");
    }
  } catch (err) {
    if (err instanceof TypeError) throw err;
    throw new TypeError("createCartridgeCatalog expects an array of manifest entries");
  }

  let registryGet = null;
  if (registry !== null && registry !== undefined) {
    let fn;
    try {
      if (typeof registry !== "object" || Array.isArray(registry) || ArrayBuffer.isView(registry)) {
        throw new TypeError("createCartridgeCatalog expects a registry object with a get() method");
      }
      fn = registry.get;
    } catch (err) {
      if (err instanceof TypeError) throw err;
      throw new TypeError("createCartridgeCatalog expects a registry object with a get() method");
    }
    if (typeof fn !== "function") {
      throw new TypeError("createCartridgeCatalog expects a registry object with a get() method");
    }
    registryGet = fn;
  }

  const byId = new Map();
  const list = [];
  for (let i = 0; i < len; i += 1) {
    let raw;
    try {
      raw = entries[i];
    } catch {
      throw new Error(
        `Invalid cartridge manifest '<unreadable>': failed reading catalog entry at index ${i}`
      );
    }
    const snapRes = snapshotManifestInput(raw);
    if (!snapRes.ok) {
      throw new Error(`Invalid cartridge manifest '<unreadable>': ${snapRes.error}`);
    }
    const snap = snapRes.value;
    let sys = null;
    if (registryGet) {
      try {
        sys = registryGet.call(registry, snap.systemId);
      } catch {
        throw new Error(
          `Failed looking up systemId in registry: ${formatSafeLabel(snap.systemId)}`
        );
      }
      if (!sys) {
        throw new Error(
          `Unknown systemId in cartridge manifest: ${formatSafeLabel(snap.systemId)}`
        );
      }
    }
    const res = validateSnapshottedManifest(snap, sys);
    if (!res.ok) {
      throw new Error(
        `Invalid cartridge manifest '${formatSafeLabel(snap.cartridgeId)}': ${res.errors.join("; ")}`
      );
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
    search: (rawFilter) => {
      const { systemId = null, profileId = null, query = "" } =
        rawFilter !== null && typeof rawFilter === "object" ? rawFilter : {};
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
