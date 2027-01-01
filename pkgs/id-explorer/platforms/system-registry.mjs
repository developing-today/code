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

export const RUNTIME_CLASSIFICATION_SCHEMA = "id.runtime-classification/v1";

export const ALLOWED_RUNTIME_KINDS = Object.freeze([
  "cartridge-machine",
  "fixture-subset",
  "id-roc-platform",
]);

export const ALLOWED_COMPATIBILITY_TIERS = Object.freeze([
  "cartridge-runtime",
  "clean-room-subset",
  "homebrew-subset",
  "fixture-preview",
  "id-roc-catalog",
]);

const ALLOWED_STATUS_SET = new Set(ALLOWED_SYSTEM_STATUSES);
const ALLOWED_STEP_MODE_SET = new Set(ALLOWED_STEP_MODES);
const ALLOWED_DISPLAY_MODE_SET = new Set(ALLOWED_DISPLAY_MODES);
const ALLOWED_RUNTIME_KIND_SET = new Set(ALLOWED_RUNTIME_KINDS);
const ALLOWED_COMPATIBILITY_TIER_SET = new Set(ALLOWED_COMPATIBILITY_TIERS);
const CONFORMANCE_GATE_NAME = "id-platform-conformance";
const CONFORMANCE_GATE_ISSUE = 21467;
const CONTROL_OR_FORMAT_CHAR_RE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u;
const FORBIDDEN_RAW_URL_CHARS_RE = /[\s"'<>\\]/;
const FORBIDDEN_DECODED_URL_CHARS_RE = /["'<>]|[^\S ]/;
const INVALID_PERCENT_ESCAPE_RE = /%(?![0-9a-fA-F]{2})/;
const PLACEHOLDER_EVIDENCE_TOKEN_RE =
  /(?:^|[^a-z])(?:none|todo|tbd|n\/a|pending|unknown|placeholder)(?:$|[^a-z])/i;
const CONFORMANCE_EVIDENCE_REF_RE =
  /(?:^|[^0-9])21467(?:$|[^0-9])|id-platform-conformance|platform_conformance/i;

const COMMIT_SHA40_RE = /^[0-9a-f]{40}$/;
const GITHUB_TREE_OR_COMMIT_PATH_RE = /^\/[^/]+\/[^/]+\/(?:tree|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const GITHUB_VENDOR_PATH_RE = /^\/developing-today-vendored\/[^/]+\/(?:tree|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const GITHUB_BLOB_PATH_RE = /^\/[^/]+\/[^/]+\/blob\/([0-9a-f]{40})\/(?:[^/]+\/)*[^/]+$/;
const GITHUB_REF_PATH_RE = /^\/[^/]+\/[^/]+\/(?:(tree|commit|blob)\/([^/]+)(?:\/.*)?|(?:refs\/(?:heads|tags)|releases\/tag)\/.+)$/;
const RAW_HTTP_URL_RE = /^([a-zA-Z][a-zA-Z0-9+.-]*):\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/;
const MAX_URL_DECODE_ROUNDS = 4;

function decodeUrlComponentIteratively(rawValue, fieldName, errors, { checkPathSeparators }) {
  let cur = rawValue;
  for (let round = 0; round <= MAX_URL_DECODE_ROUNDS; round += 1) {
    if (CONTROL_OR_FORMAT_CHAR_RE.test(cur)) {
      errors.push(`${fieldName} must not contain control or format characters`);
      return false;
    }
    if (FORBIDDEN_DECODED_URL_CHARS_RE.test(cur)) {
      errors.push(`${fieldName} must not contain quote, angle-bracket, or non-space whitespace characters`);
      return false;
    }
    if (checkPathSeparators) {
      if (cur === "." || cur === ".." || cur.includes("/") || cur.includes("\\")) {
        errors.push(`${fieldName} must not contain path traversal segments`);
        return false;
      }
    }
    if (!cur.includes("%")) {
      return true;
    }
    if (INVALID_PERCENT_ESCAPE_RE.test(cur)) {
      errors.push(`${fieldName} contains invalid percent-encoding`);
      return false;
    }
    let next;
    if (round === 0) {
      try {
        next = decodeURIComponent(cur);
      } catch {
        errors.push(`${fieldName} contains invalid percent-encoding`);
        return false;
      }
    } else {
      try {
        next = decodeURIComponent(cur);
      } catch {
        next = cur.replace(/%([0-9a-fA-F]{2})/g, (_, hex) =>
          String.fromCharCode(Number.parseInt(hex, 16))
        );
      }
    }
    if (next === cur) {
      return true;
    }
    cur = next;
  }
  errors.push(`${fieldName} contains excessively nested percent-encoding`);
  return false;
}

function parseSafeHttpUrl(rawUrl, fieldName, errors) {
  if (!isNonEmptyString(rawUrl)) {
    errors.push(`${fieldName} must be a non-empty string`);
    return null;
  }
  if (
    rawUrl !== rawUrl.trim() ||
    CONTROL_OR_FORMAT_CHAR_RE.test(rawUrl) ||
    FORBIDDEN_RAW_URL_CHARS_RE.test(rawUrl)
  ) {
    errors.push(
      `${fieldName} must not contain control characters, whitespace, quotes, angle brackets, or backslashes`
    );
    return null;
  }
  const rawMatch = RAW_HTTP_URL_RE.exec(rawUrl);
  if (!rawMatch) {
    errors.push(`${fieldName} must be a valid http:// or https:// URL`);
    return null;
  }
  const rawAuthority = rawMatch[2] || "";
  const rawPath = rawMatch[3] || "";
  const rawQuery = rawMatch[4] || "";
  const rawHash = rawMatch[5] || "";

  if (rawPath.includes("//")) {
    errors.push(`${fieldName} must not contain empty path segments`);
    return null;
  }
  // Inspect raw path segments BEFORE new URL() collapses dot-segments ('.', '..', '%2e%2e').
  for (const rawSeg of rawPath.split("/")) {
    if (!decodeUrlComponentIteratively(rawSeg, fieldName, errors, { checkPathSeparators: true })) {
      return null;
    }
  }
  if (rawQuery && !decodeUrlComponentIteratively(rawQuery, fieldName, errors, { checkPathSeparators: false })) {
    return null;
  }
  if (rawHash && !decodeUrlComponentIteratively(rawHash, fieldName, errors, { checkPathSeparators: false })) {
    return null;
  }

  let parsedUrl = null;
  try {
    parsedUrl = new URL(rawUrl);
  } catch {
    parsedUrl = null;
  }
  if (!parsedUrl || (parsedUrl.protocol !== "https:" && parsedUrl.protocol !== "http:")) {
    errors.push(`${fieldName} must be a valid http:// or https:// URL`);
    return null;
  }
  if (parsedUrl.username || parsedUrl.password || rawAuthority.includes("@")) {
    errors.push(`${fieldName} must not contain credentials`);
    return null;
  }
  for (const seg of parsedUrl.pathname.split("/")) {
    if (!decodeUrlComponentIteratively(seg, fieldName, errors, { checkPathSeparators: true })) {
      return null;
    }
  }
  return { parsedUrl, rawAuthority, rawPath, rawQuery, rawHash };
}

function validateCommitPinnedUrl(rawUrl, pathRe, fieldName, expectedSha, errors) {
  const safe = parseSafeHttpUrl(rawUrl, fieldName, errors);
  if (!safe) return;
  const { parsedUrl, rawAuthority, rawQuery, rawHash } = safe;
  if (parsedUrl.protocol !== "https:") {
    errors.push(`${fieldName} must use https://`);
    return;
  }
  const host = parsedUrl.hostname.toLowerCase();
  if (host !== "github.com" && host !== "www.github.com") {
    errors.push(`${fieldName} must be a commit-pinned GitHub URL`);
    return;
  }
  if (parsedUrl.port || rawAuthority.includes(":")) {
    errors.push(`${fieldName} must not specify a port`);
    return;
  }
  if (rawAuthority.toLowerCase() !== host) {
    errors.push(`${fieldName} authority must match canonical GitHub host without port or credentials`);
    return;
  }
  if (rawQuery || rawHash) {
    errors.push(`${fieldName} must not contain a query string or fragment`);
    return;
  }
  const match = pathRe.exec(parsedUrl.pathname);
  if (!match) {
    errors.push(`${fieldName} must be pinned to a 40-character lowercase hex commit SHA`);
    return;
  }
  if (expectedSha && match[1] !== expectedSha) {
    errors.push(`${fieldName} commit SHA (${match[1]}) must match license.revision (${expectedSha})`);
  }
}

function validateLegacySafeUpstreamUrl(rawUrl, fieldName, expectedSha, errors) {
  const safe = parseSafeHttpUrl(rawUrl, fieldName, errors);
  if (!safe) return;
  const { parsedUrl, rawAuthority } = safe;
  const host = parsedUrl.hostname.toLowerCase();
  if (host === "github.com" || host === "www.github.com") {
    if (parsedUrl.protocol !== "https:") {
      errors.push(`${fieldName} must use https://`);
      return;
    }
    if (parsedUrl.port || rawAuthority.includes(":") || rawAuthority.toLowerCase() !== host) {
      errors.push(`${fieldName} must not specify a port or non-canonical authority`);
      return;
    }
    const refMatch = GITHUB_REF_PATH_RE.exec(parsedUrl.pathname);
    if (refMatch) {
      const refKind = refMatch[1];
      const refTarget = refMatch[2];
      if (!refKind || !refTarget || !COMMIT_SHA40_RE.test(refTarget)) {
        errors.push(`${fieldName} must not reference a mutable GitHub branch or tag ref`);
        return;
      }
      if (expectedSha && refTarget !== expectedSha) {
        errors.push(`${fieldName} commit SHA (${refTarget}) must match license.revision (${expectedSha})`);
      }
    }
  }
}

function isValidConformanceEvidenceRef(value) {
  if (typeof value !== "string") return false;
  if (CONTROL_OR_FORMAT_CHAR_RE.test(value)) return false;
  const trimmed = value.trim();
  if (!trimmed || value.length > 256) return false;
  const lowered = trimmed.toLowerCase();
  if (PLACEHOLDER_EVIDENCE_TOKEN_RE.test(lowered)) return false;
  return CONFORMANCE_EVIDENCE_REF_RE.test(lowered);
}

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

const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const MAX_DESCRIPTOR_NODES = 1024;
const MAX_DESCRIPTOR_SLOTS = 4096;

function isPlainRecord(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value) || ArrayBuffer.isView(value)) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null || Object.getPrototypeOf(proto) === null;
}

export function deepFreeze(value) {
  if (value === null || typeof value !== "object") return value;
  if (ArrayBuffer.isView(value)) return value;
  const visited = new WeakSet();
  const stack = [value];
  const postOrder = [];
  while (stack.length > 0) {
    const current = stack.pop();
    if (current === null || typeof current !== "object" || ArrayBuffer.isView(current)) continue;
    if (visited.has(current)) continue;
    visited.add(current);
    postOrder.push(current);
    if (Array.isArray(current)) {
      for (let i = 0; i < current.length; i += 1) {
        const child = current[i];
        if (
          child !== null &&
          typeof child === "object" &&
          !ArrayBuffer.isView(child) &&
          !visited.has(child)
        ) {
          stack.push(child);
        }
      }
    } else {
      const keys = Object.keys(current);
      for (let i = 0; i < keys.length; i += 1) {
        const child = current[keys[i]];
        if (
          child !== null &&
          typeof child === "object" &&
          !ArrayBuffer.isView(child) &&
          !visited.has(child)
        ) {
          stack.push(child);
        }
      }
    }
  }
  for (let i = postOrder.length - 1; i >= 0; i -= 1) {
    if (!Object.isFrozen(postOrder[i])) {
      Object.freeze(postOrder[i]);
    }
  }
  return value;
}

function isCanonicalArrayIndex(key, length) {
  if (key === "length") return true;
  if (!/^(?:0|[1-9]\d*)$/.test(key)) return false;
  const idx = Number(key);
  return Number.isInteger(idx) && idx >= 0 && idx < length;
}

function snapshotPlainObject(root, maxNodes = MAX_DESCRIPTOR_NODES, maxSlots = MAX_DESCRIPTOR_SLOTS) {
  if (!root || typeof root !== "object") {
    return { ok: false, error: "descriptor must be a plain object" };
  }
  try {
    if (Array.isArray(root) || ArrayBuffer.isView(root) || !isPlainRecord(root)) {
      return { ok: false, error: "descriptor must be a plain object" };
    }
    const ancestors = new Set([root]);
    let nodeCount = 1;
    let slotCount = 0;

    const inspectContainerKeys = (obj, isArray) => {
      if (Object.getOwnPropertySymbols(obj).length > 0) {
        return { ok: false, error: "descriptor must not contain symbol properties" };
      }
      const ownNames = Object.getOwnPropertyNames(obj);
      if (isArray) {
        const len = obj.length;
        if (!Number.isInteger(len) || len < 0 || slotCount + len > maxSlots) {
          return { ok: false, error: `descriptor exceeds max slots (${maxSlots})` };
        }
        slotCount += len;
        for (let i = 0; i < ownNames.length; i += 1) {
          const name = ownNames[i];
          if (DANGEROUS_KEYS.has(name)) {
            return { ok: false, error: `descriptor contains forbidden key '${name}'` };
          }
          if (!isCanonicalArrayIndex(name, len)) {
            return { ok: false, error: `descriptor array contains unexpected own key '${name}'` };
          }
        }
        const indices = new Array(len);
        for (let i = 0; i < len; i += 1) indices[i] = i;
        return { ok: true, keys: indices, dst: new Array(len) };
      }
      if (slotCount + ownNames.length > maxSlots) {
        return { ok: false, error: `descriptor exceeds max slots (${maxSlots})` };
      }
      slotCount += ownNames.length;
      const copyKeys = [];
      for (let i = 0; i < ownNames.length; i += 1) {
        const name = ownNames[i];
        if (DANGEROUS_KEYS.has(name)) {
          return { ok: false, error: `descriptor contains forbidden key '${name}'` };
        }
        if (Object.prototype.propertyIsEnumerable.call(obj, name)) {
          copyKeys.push(name);
        }
      }
      return { ok: true, keys: copyKeys, dst: {} };
    };

    const rootKeysRes = inspectContainerKeys(root, false);
    if (!rootKeysRes.ok) return rootKeysRes;
    const rootOut = rootKeysRes.dst;

    const stack = [{ src: root, dst: rootOut, keys: rootKeysRes.keys, index: 0, isArray: false }];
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
        return { ok: false, error: `descriptor contains unsupported value type '${t}'` };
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
        return { ok: false, error: "descriptor must not contain binary views" };
      }
      if (ancestors.has(val)) {
        return { ok: false, error: "descriptor contains circular reference" };
      }
      nodeCount += 1;
      if (nodeCount > maxNodes) {
        return { ok: false, error: `descriptor exceeds max nodes (${maxNodes})` };
      }
      const childIsArray = Array.isArray(val);
      if (!childIsArray && !isPlainRecord(val)) {
        return { ok: false, error: "descriptor contains non-plain object" };
      }
      const childKeysRes = inspectContainerKeys(val, childIsArray);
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
      });
    }
    return { ok: true, value: rootOut };
  } catch {
    return { ok: false, error: "failed reading descriptor property" };
  }
}

const isNonEmptyString = (v) => typeof v === "string" && v.trim().length > 0;
const isPositiveNumber = (v) => typeof v === "number" && Number.isFinite(v) && v > 0;

/**
 * Validate a system descriptor against Contract #1.
 * Snapshots plain data in a single read before validating so hostile getters
 * cannot flip values between validation and freezing (TOCTOU safe).
 * @param {unknown} descriptor
 * @returns {{ ok: true, value: Readonly<object> } | { ok: false, errors: string[] }}
 */
export function validateSystemDescriptor(descriptor, options = {}) {
  const requireCommitPinnedLicense = Boolean(
    options && typeof options === "object" && options.requireCommitPinnedLicense === true
  );
  const snapRes = snapshotPlainObject(descriptor);
  if (!snapRes.ok) {
    return { ok: false, errors: [snapRes.error] };
  }

  const errors = [];
  const d = snapRes.value;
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

  if (!d.limits || typeof d.limits !== "object" || Array.isArray(d.limits)) {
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

  if (!d.capabilities || typeof d.capabilities !== "object" || Array.isArray(d.capabilities)) {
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

  if (!d.license || typeof d.license !== "object" || Array.isArray(d.license)) {
    errors.push("license must be an object");
  } else {
    const lic = d.license;
    const spdxRes = checkSpdxPolicy(lic.spdx);
    if (!spdxRes.ok) errors.push(`license.${spdxRes.reason}`);
    const hasPinnedLicenseFields = lic.vendorUrl !== undefined || lic.licenseUrl !== undefined;
    const enforceStrictCommitPinning = requireCommitPinnedLicense || hasPinnedLicenseFields;
    const validShaRevision = isNonEmptyString(lic.revision) && COMMIT_SHA40_RE.test(lic.revision);
    const pinnedSha = validShaRevision ? lic.revision : null;
    if (enforceStrictCommitPinning) {
      if (!validShaRevision) {
        errors.push("license.revision must be a 40-character lowercase hex commit SHA");
      }
      validateCommitPinnedUrl(
        lic.upstreamUrl,
        GITHUB_TREE_OR_COMMIT_PATH_RE,
        "license.upstreamUrl",
        pinnedSha,
        errors
      );
      validateCommitPinnedUrl(
        lic.vendorUrl,
        GITHUB_VENDOR_PATH_RE,
        "license.vendorUrl",
        pinnedSha,
        errors
      );
      validateCommitPinnedUrl(
        lic.licenseUrl,
        GITHUB_BLOB_PATH_RE,
        "license.licenseUrl",
        pinnedSha,
        errors
      );
    } else {
      if (!isNonEmptyString(lic.revision)) {
        errors.push("license.revision must be a non-empty string");
      }
      validateLegacySafeUpstreamUrl(lic.upstreamUrl, "license.upstreamUrl", pinnedSha, errors);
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

  // Runtime classification (#32083) & #21467 promotion gate (single-read via snapshot d).
  if (d.runtimeKind === undefined && d.rocAppPlatform === undefined) {
    d.runtimeKind = "cartridge-machine";
    d.rocAppPlatform = false;
  } else {
    if (!ALLOWED_RUNTIME_KIND_SET.has(d.runtimeKind)) {
      errors.push(`runtimeKind must be one of: ${ALLOWED_RUNTIME_KINDS.join(", ")}`);
    }
    if (typeof d.rocAppPlatform !== "boolean") {
      errors.push("rocAppPlatform must be a boolean");
    }
    if (ALLOWED_RUNTIME_KIND_SET.has(d.runtimeKind) && typeof d.rocAppPlatform === "boolean") {
      const expectsRoc = d.runtimeKind === "id-roc-platform";
      if (d.rocAppPlatform !== expectsRoc) {
        errors.push(
          `runtimeKind '${formatSafeSystemIdLabel(d.runtimeKind)}' requires rocAppPlatform === ${expectsRoc} (#32083)`
        );
      }
    }
  }

  const claimsRocPlatform = d.runtimeKind === "id-roc-platform" || d.rocAppPlatform === true;
  if (claimsRocPlatform) {
    const conf = d.rocPlatformConformance;
    if (!conf || typeof conf !== "object" || Array.isArray(conf)) {
      errors.push(
        `id-roc-platform requires rocPlatformConformance evidence referencing #${CONFORMANCE_GATE_ISSUE} (${CONFORMANCE_GATE_NAME})`
      );
    } else {
      if (conf.gate !== CONFORMANCE_GATE_NAME) {
        errors.push(
          `rocPlatformConformance.gate must be '${CONFORMANCE_GATE_NAME}' (#${CONFORMANCE_GATE_ISSUE})`
        );
      }
      if (!Number.isSafeInteger(conf.issue) || conf.issue !== CONFORMANCE_GATE_ISSUE) {
        errors.push(`rocPlatformConformance.issue must be ${CONFORMANCE_GATE_ISSUE}`);
      }
      if (!isNonEmptyString(conf.catalog) || conf.catalog.length > 128) {
        errors.push("rocPlatformConformance.catalog must be a non-empty string (<= 128 chars)");
      }
      const eligibleOk = Number.isSafeInteger(conf.eligibleCount) && conf.eligibleCount >= 1;
      if (!eligibleOk) {
        errors.push("rocPlatformConformance.eligibleCount must be a positive safe integer");
      }
      const runnableOk =
        Number.isSafeInteger(conf.runnableCount) &&
        eligibleOk &&
        conf.runnableCount >= 0 &&
        conf.runnableCount <= conf.eligibleCount;
      if (!runnableOk) {
        errors.push(
          "rocPlatformConformance.runnableCount must be a safe integer in 0..eligibleCount"
        );
      }
      if (eligibleOk && runnableOk && conf.runnableCount * 2 <= conf.eligibleCount) {
        errors.push(
          `rocPlatformConformance requires a strict catalog majority (runnableCount * 2 > eligibleCount; got ${conf.runnableCount}/${conf.eligibleCount})`
        );
      }
      if (!Array.isArray(conf.exclusions)) {
        errors.push("rocPlatformConformance.exclusions must be an array");
      } else {
        let excludedTotal = 0;
        let exclusionsValid = true;
        for (let i = 0; i < conf.exclusions.length; i += 1) {
          const item = conf.exclusions[i];
          if (!item || typeof item !== "object" || Array.isArray(item)) {
            errors.push(`rocPlatformConformance.exclusions[${i}] must be a plain object`);
            exclusionsValid = false;
            continue;
          }
          if (!isNonEmptyString(item.reason) || item.reason.length > 256) {
            errors.push(
              `rocPlatformConformance.exclusions[${i}].reason must be a non-empty string (<= 256 chars)`
            );
            exclusionsValid = false;
          }
          if (!Number.isSafeInteger(item.count) || item.count < 1) {
            errors.push(
              `rocPlatformConformance.exclusions[${i}].count must be a positive safe integer`
            );
            exclusionsValid = false;
          } else {
            excludedTotal += item.count;
          }
        }
        if (eligibleOk && runnableOk && exclusionsValid) {
          const expectedExcluded = conf.eligibleCount - conf.runnableCount;
          if (excludedTotal !== expectedExcluded) {
            errors.push(
              `rocPlatformConformance.exclusions count sum (${excludedTotal}) must equal eligibleCount - runnableCount (${expectedExcluded})`
            );
          }
        }
      }
      if (!isValidConformanceEvidenceRef(conf.evidenceRef)) {
        errors.push(
          `rocPlatformConformance.evidenceRef must be a non-empty string (<= 256 chars) referencing #${CONFORMANCE_GATE_ISSUE} (${CONFORMANCE_GATE_NAME})`
        );
      }
    }
  } else if (d.rocPlatformConformance !== undefined) {
    errors.push(
      `runtimeKind '${formatSafeSystemIdLabel(d.runtimeKind)}' must not include rocPlatformConformance (#32083)`
    );
  }

  if (d.compatibility !== undefined) {
    const compat = d.compatibility;
    if (!compat || typeof compat !== "object" || Array.isArray(compat)) {
      errors.push("compatibility must be a plain object");
    } else {
      if (!isNonEmptyString(compat.upstreamName) || compat.upstreamName.length > 128) {
        errors.push("compatibility.upstreamName must be a non-empty string (<= 128 chars)");
      }
      if (!ALLOWED_COMPATIBILITY_TIER_SET.has(compat.tier)) {
        errors.push(
          `compatibility.tier must be one of: ${ALLOWED_COMPATIBILITY_TIERS.join(", ")}`
        );
      } else if (!claimsRocPlatform && compat.tier === "id-roc-catalog") {
        errors.push(
          `runtimeKind '${formatSafeSystemIdLabel(d.runtimeKind)}' must not use compatibility.tier 'id-roc-catalog' (#32083)`
        );
      } else if (claimsRocPlatform && compat.tier !== "id-roc-catalog") {
        errors.push(
          "runtimeKind 'id-roc-platform' requires compatibility.tier 'id-roc-catalog' (#32083)"
        );
      }
      if (!isNonEmptyString(compat.guestFormat) || compat.guestFormat.length > 256) {
        errors.push("compatibility.guestFormat must be a non-empty string (<= 256 chars)");
      }
      if (!isNonEmptyString(compat.scope) || compat.scope.length > 512) {
        errors.push("compatibility.scope must be a non-empty string (<= 512 chars)");
      }
    }
  } else if (claimsRocPlatform) {
    errors.push(
      "runtimeKind 'id-roc-platform' requires compatibility metadata with tier 'id-roc-catalog' (#32083)"
    );
  }

  if (errors.length > 0) {
    return { ok: false, errors };
  }
  return { ok: true, value: deepFreeze(d) };
}

export function formatSafeSystemIdLabel(value) {
  if (typeof value === "string") return value;
  if (value === null) return "null";
  return typeof value;
}

export function assertDescriptorForSystem(rawDescriptor, allowedSystemIds, adapterName) {
  const descRes = validateSystemDescriptor(rawDescriptor);
  if (!descRes.ok) {
    throw new Error(`Invalid ${adapterName} system descriptor: ${descRes.errors.join("; ")}`);
  }
  const allowed = typeof allowedSystemIds === "string" ? [allowedSystemIds] : [...allowedSystemIds];
  if (!allowed.includes(descRes.value.systemId)) {
    throw new Error(
      `Unsupported systemId '${descRes.value.systemId}' for ${adapterName} adapter`,
    );
  }
  if (
    BUILTIN_CARTRIDGE_SYSTEM_IDS.has(descRes.value.systemId) &&
    (descRes.value.runtimeKind === "id-roc-platform" || descRes.value.rocAppPlatform === true)
  ) {
    throw new Error(
      `Built-in cartridge machine '${descRes.value.systemId}' cannot be promoted to id-roc-platform via ${adapterName} adapter override (#32083)`,
    );
  }
  return descRes.value;
}

const DESCRIPTOR_HINT_KEYS = ["limits", "capabilities", "license", "cabinetRoute", "displayName"];

function isDirectDescriptorCandidate(options) {
  if ("descriptor" in options || "systemDescriptor" in options) {
    return false;
  }
  for (let i = 0; i < DESCRIPTOR_HINT_KEYS.length; i += 1) {
    if (DESCRIPTOR_HINT_KEYS[i] in options) return true;
  }
  return false;
}

/**
 * Single-read Contract #3 createAdapter(options) resolver for single-system adapters.
 * Reads `options.systemId`, `options.systemDescriptor`, and `options.descriptor` at most once,
 * rejects mismatched systemId / foreign descriptors / conflicting { descriptor, systemId },
 * and fails fast on revoked Proxies.
 */
export function resolveSingleSystemAdapterDescriptor(
  options,
  expectedSystemId,
  adapterName,
  defaultDescriptor,
) {
  if (options === undefined || options === null || typeof options !== "object") {
    return { descriptor: defaultDescriptor, isDirectDescriptor: false };
  }
  // Array.isArray throws immediately on revoked Proxy (fail-fast).
  if (Array.isArray(options)) {
    return { descriptor: defaultDescriptor, isDirectDescriptor: false };
  }
  if (isDirectDescriptorCandidate(options)) {
    return {
      descriptor: assertDescriptorForSystem(options, expectedSystemId, adapterName),
      isDirectDescriptor: true,
    };
  }
  const rawSystemId = options.systemId;
  const rawSystemDescriptor = options.systemDescriptor;
  const rawDescriptor = options.descriptor;

  if (rawSystemId !== undefined && rawSystemId !== expectedSystemId) {
    throw new Error(
      `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for ${adapterName} adapter`,
    );
  }
  if (rawSystemDescriptor !== undefined && rawDescriptor !== undefined) {
    assertDescriptorForSystem(rawDescriptor, expectedSystemId, adapterName);
  }
  const chosen = rawSystemDescriptor !== undefined ? rawSystemDescriptor : rawDescriptor;
  if (chosen !== undefined) {
    return {
      descriptor: assertDescriptorForSystem(chosen, expectedSystemId, adapterName),
      isDirectDescriptor: false,
    };
  }
  return { descriptor: defaultDescriptor, isDirectDescriptor: false };
}

/**
 * Create an immutable system registry over validated descriptors.
 * @param {object[]} descriptors
 */
export function createSystemRegistry(descriptors = [], options = {}) {
  let len;
  try {
    if (!Array.isArray(descriptors)) {
      throw new TypeError("createSystemRegistry expects an array of descriptors");
    }
    len = descriptors.length;
    if (!Number.isSafeInteger(len) || len < 0) {
      throw new TypeError("createSystemRegistry expects an array of descriptors");
    }
  } catch (err) {
    if (err instanceof TypeError) throw err;
    throw new TypeError("createSystemRegistry expects an array of descriptors");
  }
  const byId = new Map();
  const list = [];
  for (let i = 0; i < len; i += 1) {
    let raw;
    try {
      raw = descriptors[i];
    } catch {
      throw new Error(
        `Invalid system descriptor: failed reading descriptor entry at index ${i}`
      );
    }
    const res = validateSystemDescriptor(raw, options);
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
    listByRuntimeKind: (runtimeKind) =>
      frozenList.filter((entry) => entry.runtimeKind === runtimeKind),
    findByExtension: (ext) => {
      const normalized = typeof ext === "string" ? ext.toLowerCase() : "";
      return frozenList.filter((entry) => entry.extensions.includes(normalized));
    },
  });
}

// All three profiles link to the CC0 cartridge archive, independent of the host license.
const CHIP8_ARCHIVE_LICENSE = deepFreeze({
  spdx: "CC0-1.0",
  upstreamUrl: "https://github.com/JohnEarnest/chip8Archive/tree/761e3ffc63f43e6a849e80714122feff2afca208",
  revision: "761e3ffc63f43e6a849e80714122feff2afca208",
  vendorUrl: "https://github.com/developing-today-vendored/chip8Archive/tree/761e3ffc63f43e6a849e80714122feff2afca208",
  licenseUrl: "https://github.com/JohnEarnest/chip8Archive/blob/761e3ffc63f43e6a849e80714122feff2afca208/Readme.md",
  noticesPath: "pkgs/id-explorer/platforms/notices/chip8-archive.json",
});

// Index 0 MUST remain wasm4 (pinned by adapters/wasm4.mjs and system-registry.test.mjs).
export const BUILTIN_SYSTEMS = Object.freeze([
  // Native guest-WASM execution (browser-wasm-sync): WASM-4 cartridges are already
  // WebAssembly modules executed directly by the host WASM engine with allowlisted
  // env imports and bounded 64 KiB linear memory. Wrapping guest WASM inside a Zig
  // WASM interpreter would cause a 10-50x performance regression with zero
  // architectural or security benefit.
  deepFreeze({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    displayName: "WASM-4",
    runtimeId: "wasm4",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "WASM-4",
      tier: "cartridge-runtime",
      guestFormat: "WASM-4 WebAssembly cartridge (.wasm)",
      scope:
        "Clean-room public WASM-4 cart ABI (160x160 2bpp, 64 KiB linear memory, 1 KiB disk, 4 gamepads, allowlisted env imports, clean-room 8x8 font). Runs WASM-4 cartridges only; not an ID/Roc app platform.",
    },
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
      upstreamUrl: "https://github.com/aduros/wasm4/tree/912008e790966f6302c95e352f465b602c5c6fd5",
      revision: "912008e790966f6302c95e352f465b602c5c6fd5",
      vendorUrl: "https://github.com/developing-today-vendored/wasm4/tree/912008e790966f6302c95e352f465b602c5c6fd5",
      licenseUrl: "https://github.com/aduros/wasm4/blob/912008e790966f6302c95e352f465b602c5c6fd5/LICENSE.txt",
      noticesPath: "pkgs/id-explorer/platforms/notices/wasm4.json",
    },
    cabinetRoute: "/try/system/wasm4/",
  }),
  deepFreeze({
    systemId: "chip8",
    profileId: "chip8",
    displayName: "CHIP-8",
    runtimeId: "chip8-roc",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "CHIP-8",
      tier: "cartridge-runtime",
      guestFormat: "CHIP-8 bytecode ROM (.ch8, .c8)",
      scope:
        "Pure Roc CHIP-8 bytecode VM (64x32 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs CHIP-8 bytecode only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    status: "active",
    extensions: [".ch8", ".c8"],
    limits: {
      maxRomBytes: 3584,
      maxMemoryBytes: 4096,
      maxFuelPerFrame: 1000,
      targetHz: 60,
      width: 64,
      height: 32,
      planes: 1,
      audioPatternBytes: 0,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "1bpp-mono",
      input: ["hex-keypad"],
      stepMode: "instruction",
      audio: "beep",
      save: true,
      resetSameRom: true,
    },
    license: CHIP8_ARCHIVE_LICENSE,
    cabinetRoute: "/try/system/chip8/",
  }),
  deepFreeze({
    systemId: "superchip",
    profileId: "superchip",
    displayName: "Super-CHIP",
    runtimeId: "chip8-roc",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Super-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "Super-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc Super-CHIP bytecode VM (128x64 hi-res 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs Super-CHIP bytecode only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    status: "active",
    extensions: [".ch8"],
    limits: {
      maxRomBytes: 3584,
      maxMemoryBytes: 4096,
      maxFuelPerFrame: 1000,
      targetHz: 60,
      width: 128,
      height: 64,
      planes: 1,
      audioPatternBytes: 0,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "1bpp-mono",
      input: ["hex-keypad"],
      stepMode: "instruction",
      audio: "beep",
      save: true,
      resetSameRom: true,
    },
    license: CHIP8_ARCHIVE_LICENSE,
    cabinetRoute: "/try/system/superchip/",
  }),
  deepFreeze({
    systemId: "xochip",
    profileId: "xochip",
    displayName: "XO-CHIP",
    runtimeId: "chip8-roc",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "XO-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "XO-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc XO-CHIP bytecode VM (128x64 2-plane 4-color, 64 KiB RAM, 65024 B ROM cap, 16 B audio pattern). Runs XO-CHIP bytecode only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    status: "active",
    extensions: [".ch8"],
    limits: {
      maxRomBytes: 65024,
      maxMemoryBytes: 65536,
      maxFuelPerFrame: 1000,
      targetHz: 60,
      width: 128,
      height: 64,
      planes: 2,
      audioPatternBytes: 16,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "2bpp-4color",
      input: ["hex-keypad"],
      stepMode: "instruction",
      audio: "pattern",
      save: true,
      resetSameRom: true,
    },
    license: CHIP8_ARCHIVE_LICENSE,
    cabinetRoute: "/try/system/xochip/",
  }),
  deepFreeze({
    systemId: "tic80",
    profileId: "tic80-v1",
    displayName: "TIC-80",
    runtimeId: "tic80-lua-subset",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "TIC-80",
      tier: "clean-room-subset",
      guestFormat: "TIC-80 binary cartridge (.tic, Lua script chunks only)",
      scope:
        "Clean-room sandboxed Lua-subset AST interpreter (240x136 4bpp, 96 KiB RAM, event-driven WebAudio tone synthesis). Accepts one bank-zero CODE_ZIP Lua chunk up to 65535 expanded bytes. Rejects mixed code containers and non-Lua languages. Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/tic80.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/tic80.mjs",
    status: "active",
    extensions: [".tic"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 98304,
      maxFuelPerFrame: 250000,
      targetHz: 60,
      width: 240,
      height: 136,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-4", "keyboard"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/nesbox/TIC-80/tree/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
      revision: "3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
      vendorUrl: "https://github.com/developing-today-vendored/TIC-80/tree/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
      licenseUrl: "https://github.com/nesbox/TIC-80/blob/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/tic80.json",
    },
    cabinetRoute: "/try/system/tic80/",
  }),
  deepFreeze({
    systemId: "uxn",
    profileId: "uxn-varvara-v1",
    displayName: "Uxn / Varvara",
    runtimeId: "uxn",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Uxn / Varvara",
      tier: "clean-room-subset",
      guestFormat: "Uxn bytecode ROM (.rom)",
      scope:
        "Clean-room Uxn CPU (all 32 opcodes + short/return/keep modes) compiled to import-free wasm32-freestanding with default-deny Varvara device subset (System without expansion, Screen, Controller, Mouse, event-driven WebAudio Audio0..3 tone synthesis; Console, File0/1, Datetime, Expansion, and Net denied). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/uxn.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/uxn.mjs",
    status: "active",
    extensions: [".rom"],
    limits: {
      maxRomBytes: 65280,
      maxMemoryBytes: 65536,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 256,
      height: 160,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "2bpp-2layer-4color",
      input: ["controller", "keyboard", "mouse"],
      stepMode: "instruction",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/asiekierka/uxnds/tree/1f543bca0e6f9884b51556d3bbff57a33405cd63",
      revision: "1f543bca0e6f9884b51556d3bbff57a33405cd63",
      vendorUrl: "https://github.com/developing-today-vendored/uxnds/tree/1f543bca0e6f9884b51556d3bbff57a33405cd63",
      licenseUrl: "https://github.com/asiekierka/uxnds/blob/1f543bca0e6f9884b51556d3bbff57a33405cd63/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/uxn.json",
    },
    cabinetRoute: "/try/system/uxn/",
  }),
  deepFreeze({
    systemId: "zmachine",
    profileId: "zmachine-v3-v5-v8",
    displayName: "Z-machine (v3/v5/v8)",
    runtimeId: "zmachine",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Z-Machine",
      tier: "clean-room-subset",
      guestFormat: "Z-code interactive fiction story (.z3, .z5, .z8)",
      scope:
        "Clean-room Z-Machine 1.1 text-stream subset supporting v3, v5, and v8 only (fail-closed on v1/v2/v4/v6/v7; audio omitted). Turn-stepped story VM only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/zmachine.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/zmachine.mjs",
    status: "active",
    extensions: [".z3", ".z5", ".z8"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 524288,
      maxFuelPerFrame: 100000,
      targetHz: 60,
      width: 320,
      height: 200,
    },
    capabilities: {
      display: "text-stream",
      displayFormat: "zscii-text-preview",
      input: ["keyboard-text"],
      stepMode: "turn",
      audio: "none",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/curiousdannii/ifvms.js/tree/6ac63e6b61144d4353a168df16c4ad5c22526f88",
      revision: "6ac63e6b61144d4353a168df16c4ad5c22526f88",
      vendorUrl: "https://github.com/developing-today-vendored/ifvms.js/tree/6ac63e6b61144d4353a168df16c4ad5c22526f88",
      licenseUrl: "https://github.com/curiousdannii/ifvms.js/blob/6ac63e6b61144d4353a168df16c4ad5c22526f88/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/zmachine.json",
    },
    cabinetRoute: "/try/system/zmachine/",
  }),
  deepFreeze({
    systemId: "glulx",
    profileId: "glulx-v3",
    displayName: "Glulx 32-bit VM",
    runtimeId: "glulx",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Glulx",
      tier: "clean-room-subset",
      guestFormat: "Glulx story / Blorb archive (.ulx, .gblorb, .blb)",
      scope:
        "Clean-room 32-bit Glulx v2/v3 bytecode interpreter with default-deny mediated Glk text-buffer subset (line input, text output, gestalt, select, exit; file/sound/external Glk selectors denied). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/glulx.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/glulx.mjs",
    status: "active",
    extensions: [".ulx", ".gblorb", ".blb"],
    limits: {
      maxRomBytes: 2097152,
      maxMemoryBytes: 4194304,
      maxFuelPerFrame: 100000,
      targetHz: 60,
      width: 320,
      height: 200,
    },
    capabilities: {
      display: "text-stream",
      displayFormat: "glk-text-preview",
      input: ["keyboard-text"],
      stepMode: "turn",
      audio: "none",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/erkyrath/quixe/tree/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
      revision: "d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
      vendorUrl: "https://github.com/developing-today-vendored/quixe/tree/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
      licenseUrl: "https://github.com/erkyrath/quixe/blob/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/glulx.json",
    },
    cabinetRoute: "/try/system/glulx/",
  }),
  deepFreeze({
    systemId: "pico8",
    profileId: "pico8-v1",
    displayName: "PICO-8-compatible",
    runtimeId: "pico8-lua-subset",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "PICO-8",
      tier: "clean-room-subset",
      guestFormat: "PICO-8 text or RGBA cartridge (.p8 and .p8.png)",
      scope:
        "Clean-room sandboxed PICO-8 Lua-subset interpreter for .p8 text and noninterlaced RGBA8 .p8.png carts with plain ASCII Lua (128x128 16-color, 32 KiB RAM, event-driven WebAudio tone synthesis). Rejects compressed Lua, embedded PNG audio and #include. No official PICO-8 binary or BBS access. Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/pico8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/pico8.mjs",
    status: "active",
    extensions: [".p8", ".png"],
    limits: {
      maxRomBytes: 262144,
      maxMemoryBytes: 32768,
      maxFuelPerFrame: 250000,
      targetHz: 30,
      width: 128,
      height: 128,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-2"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/picolove/picolove/tree/97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
      revision: "97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
      vendorUrl: "https://github.com/developing-today-vendored/pico8-picolove/tree/97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
      licenseUrl: "https://github.com/picolove/picolove/blob/97075db4a8e50107ed3e2a864667b6ebe25cdbbf/LICENCE.md",
      noticesPath: "pkgs/id-explorer/platforms/notices/pico8.json",
    },
    cabinetRoute: "/try/system/pico8/",
  }),
  // Native guest-WASM execution (browser-wasm-sync): MicroW8 cartridges (.wasm / .uw8)
  // are already WebAssembly modules executed directly by the host WASM engine with
  // allowlisted env imports and bounded 256 KiB linear memory. Wrapping guest WASM
  // inside a Zig WASM interpreter would cause a 10-50x performance regression with
  // zero architectural or security benefit.
  deepFreeze({
    systemId: "microw8",
    profileId: "microw8-v1",
    displayName: "MicroW8",
    runtimeId: "microw8",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "MicroW8",
      tier: "cartridge-runtime",
      guestFormat: "MicroW8 WebAssembly / compressed cartridge (.wasm, .uw8)",
      scope:
        "Clean-room MicroW8 cart ABI (320x240 8bpp, 256 KiB memory cap / 4 WASM pages, anti-bomb .uw8 validation, allowlisted env math/gfx helpers, optional snd(i32)->f32 44.1 kHz PCM synthesis). Runs MicroW8 cartridges only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/microw8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/microw8.mjs",
    status: "active",
    extensions: [".wasm", ".uw8"],
    limits: {
      maxRomBytes: 262144,
      maxMemoryBytes: 262144,
      maxFuelPerFrame: 1000000,
      targetHz: 60,
      width: 320,
      height: 240,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "8bpp-256color",
      input: ["gamepad-8", "mouse"],
      stepMode: "frame",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/exoticorn/microw8/tree/b3dbc026f30349f89e088e2fafcc012f792d887c",
      revision: "b3dbc026f30349f89e088e2fafcc012f792d887c",
      vendorUrl: "https://github.com/developing-today-vendored/microw8/tree/b3dbc026f30349f89e088e2fafcc012f792d887c",
      licenseUrl: "https://github.com/exoticorn/microw8/blob/b3dbc026f30349f89e088e2fafcc012f792d887c/UNLICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/microw8.json",
    },
    cabinetRoute: "/try/system/microw8/",
  }),
  deepFreeze({
    systemId: "pyxel",
    profileId: "pyxel-subset-v1",
    displayName: "Pyxel (Subset)",
    runtimeId: "pyxel-ast-subset",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Pyxel",
      tier: "clean-room-subset",
      guestFormat: "Pyxel application archive / script (.pyxapp, .py)",
      scope:
        "Clean-room sandboxed Python/Pyxel AST subset (not full CPython or browser CPython WASM runtimes; fixed_bytecode_vm = false; blocks arbitrary stdlib imports, dunders, fs/net/exec/wall-clock; event-driven WebAudio tone synthesis). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/pyxel.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/pyxel.mjs",
    status: "experimental",
    extensions: [".pyxapp"],
    limits: {
      maxRomBytes: 2097152,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 250000,
      targetHz: 30,
      width: 256,
      height: 256,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-4", "keyboard", "pointer"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/kitao/pyxel/tree/f1cc9a06d5bcc268976ae0391185e4dfcf943927",
      revision: "f1cc9a06d5bcc268976ae0391185e4dfcf943927",
      vendorUrl: "https://github.com/developing-today-vendored/pyxel/tree/f1cc9a06d5bcc268976ae0391185e4dfcf943927",
      licenseUrl: "https://github.com/kitao/pyxel/blob/f1cc9a06d5bcc268976ae0391185e4dfcf943927/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/pyxel.json",
    },
    cabinetRoute: "/try/system/pyxel/",
  }),
  deepFreeze({
    systemId: "vircon32",
    profileId: "vircon32-v1",
    displayName: "Vircon32 virtual console (clean-room subset)",
    runtimeId: "vircon32-cleanroom-cpu",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Vircon32",
      tier: "clean-room-subset",
      guestFormat: "Clean-room V32-CART subset binary (.v32)",
      scope:
        "Clean-room 32-bit word-addressed CPU/GPU subset (640x360 RGBA, event-driven WebAudio tone synthesis) compiled to import-free wasm32-freestanding. Explicitly NOT binary-compatible with upstream Vircon32 .v32 cartridges, ISA, or BIOS assets. Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/vircon32.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/vircon32.mjs",
    status: "experimental",
    extensions: [".v32"],
    limits: {
      maxRomBytes: 4194304,
      maxMemoryBytes: 1048576,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 640,
      height: 360,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-1", "keyboard"],
      stepMode: "instruction",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/vircon32/ComputerSoftware/tree/2752f5452402316c1416a7febaa7393bef698e94",
      revision: "2752f5452402316c1416a7febaa7393bef698e94",
      vendorUrl: "https://github.com/developing-today-vendored/vircon32-ComputerSoftware/tree/2752f5452402316c1416a7febaa7393bef698e94",
      licenseUrl: "https://github.com/vircon32/ComputerSoftware/blob/2752f5452402316c1416a7febaa7393bef698e94/License.md",
      noticesPath: "pkgs/id-explorer/platforms/notices/vircon32.json",
    },
    cabinetRoute: "/try/system/vircon32/",
  }),
  deepFreeze({
    systemId: "liko12",
    profileId: "liko12-diskos-v1",
    displayName: "LIKO-12 (DiskOS Subset)",
    runtimeId: "liko12-lua-subset",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "LIKO-12",
      tier: "clean-room-subset",
      guestFormat: "LIKO-12 virtual disk (.lk12)",
      scope:
        "Clean-room sandboxed DiskOS Lua-subset AST interpreter (192x128 16-color, fixed_bytecode_vm = false, event-driven WebAudio tone synthesis). Excludes LuaJIT, bytecode, FFI, native DLL bindings, and LOVE host APIs. Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/liko12.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/liko12.mjs",
    status: "experimental",
    extensions: [".lk12"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 4194304,
      maxFuelPerFrame: 250000,
      targetHz: 60,
      width: 192,
      height: 128,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-2", "keyboard", "pointer"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/LIKO-12/LIKO-12/tree/a222562d110cda1c0267369044daeec407eb99dc",
      revision: "a222562d110cda1c0267369044daeec407eb99dc",
      vendorUrl: "https://github.com/developing-today-vendored/LIKO-12/tree/a222562d110cda1c0267369044daeec407eb99dc",
      licenseUrl: "https://github.com/LIKO-12/LIKO-12/blob/a222562d110cda1c0267369044daeec407eb99dc/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/liko12.json",
    },
    cabinetRoute: "/try/system/liko12/",
  }),
  deepFreeze({
    systemId: "zzt",
    profileId: "zzt-classic-v1",
    displayName: "ZZT-OOP world engine (clean-room classic)",
    runtimeId: "zzt-oop-cleanroom",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "ZZT",
      tier: "clean-room-subset",
      guestFormat: "Classic ZZT world file (.zzt)",
      scope:
        "Clean-room classic ZZT board parser and bounded ZZT-OOP interpreter (60x25 boards, dual 640x400 CGA16 framebuffer and 80x25 text screen, event-driven WebAudio tone synthesis, no DOS binaries). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/zzt.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/zzt.mjs",
    status: "experimental",
    extensions: [".zzt"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 524288,
      maxFuelPerFrame: 10000,
      targetHz: 18,
      width: 640,
      height: 400,
    },
    capabilities: {
      display: "tile-text",
      displayFormat: "80x25-cga16-dual",
      input: ["keyboard"],
      stepMode: "turn",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/asiekierka/reconstruction-of-zzt/tree/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
      revision: "ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
      vendorUrl: "https://github.com/developing-today-vendored/reconstruction-of-zzt/tree/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
      licenseUrl: "https://github.com/asiekierka/reconstruction-of-zzt/blob/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c/LICENSE.TXT",
      noticesPath: "pkgs/id-explorer/platforms/notices/zzt.json",
    },
    cabinetRoute: "/try/system/zzt/",
  }),
  deepFreeze({
    systemId: "makecode-arcade",
    profileId: "pxt-arcade-subset-v1",
    displayName: "Arcade Block Simulator (compatible subset)",
    runtimeId: "arcade-sim-cleanroom",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "MakeCode Arcade",
      tier: "clean-room-subset",
      guestFormat: "Offline Arcade Block Simulator bundle (.mkcd, schema id.arcade-bundle/v1)",
      scope:
        "Clean-room strictly offline JSON bundle subset (id.arcade-bundle/v1, 160x120 16-color, event-driven WebAudio tone synthesis); not affiliated with Microsoft/MakeCode and does not execute TypeScript, UF2, or PNG carts. Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/makecode-arcade.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/makecode-arcade.mjs",
    status: "experimental",
    extensions: [".mkcd"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 524288,
      maxFuelPerFrame: 50000,
      targetHz: 30,
      width: 160,
      height: 120,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-1", "keyboard"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/microsoft/pxt-arcade/tree/29da381f035c6e5278de0ee89469629e3543e1f7",
      revision: "29da381f035c6e5278de0ee89469629e3543e1f7",
      vendorUrl: "https://github.com/developing-today-vendored/makecode-pxt-arcade/tree/29da381f035c6e5278de0ee89469629e3543e1f7",
      licenseUrl: "https://github.com/microsoft/pxt-arcade/blob/29da381f035c6e5278de0ee89469629e3543e1f7/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/makecode-arcade.json",
    },
    cabinetRoute: "/try/system/makecode-arcade/",
  }),
  deepFreeze({
    systemId: "lowres-nx",
    profileId: "lowres-nx-basic-v1",
    displayName: "LowRes NX (BASIC Subset)",
    runtimeId: "lowres-nx-basic",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "LowRes NX",
      tier: "clean-room-subset",
      guestFormat: "LowRes NX structured BASIC program (.nx)",
      scope:
        "Clean-room sandboxed structured-BASIC subset interpreter (160x128 16-color, fixed_bytecode_vm = false, frame-yielding WAIT VBL, event-driven WebAudio tone synthesis, zero upstream C/ObjC code). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/lowres-nx.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/lowres-nx.mjs",
    status: "experimental",
    extensions: [".nx"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 262144,
      maxFuelPerFrame: 250000,
      targetHz: 60,
      width: 160,
      height: 128,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "4bpp-16color",
      input: ["gamepad-2", "keyboard", "pointer"],
      stepMode: "frame",
      audio: "tone",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/timoinutilis/lowres-nx/tree/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
      revision: "63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
      vendorUrl: "https://github.com/developing-today-vendored/lowres-nx/tree/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
      licenseUrl: "https://github.com/timoinutilis/lowres-nx/blob/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/lowres-nx.json",
    },
    cabinetRoute: "/try/system/lowres-nx/",
  }),
  deepFreeze({
    systemId: "nes",
    profileId: "ntsc-nrom-homebrew",
    displayName: "NES (Homebrew)",
    runtimeId: "nes-6502-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Nintendo Entertainment System (NES)",
      tier: "homebrew-subset",
      guestFormat: "iNES 1.0 / NES 2.0 homebrew ROM (.nes)",
      scope:
        "Clean-room Zig WASM 2A03/2C02 core (256x240 RGBA8888, mappers 0/1/2/3/4/7/11/66 incl. MMC1, MMC3 + scanline IRQ, AxROM, Color Dreams, GxROM; no trainer; 2A03 5-channel APU 44.1 kHz stereo PCM). Runs supported NES homebrew ROMs only; not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/nes.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/nes.mjs",
    status: "experimental",
    extensions: [".nes"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 4194304,
      maxFuelPerFrame: 60000,
      targetHz: 60,
      width: 256,
      height: 240,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-8"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/lukexor/tetanes/tree/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
      revision: "a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
      vendorUrl: "https://github.com/developing-today-vendored/tetanes/tree/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
      licenseUrl: "https://github.com/lukexor/tetanes/blob/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc/LICENSE-APACHE",
      noticesPath: "pkgs/id-explorer/platforms/notices/nes.json",
    },
    cabinetRoute: "/try/system/nes/",
  }),
  deepFreeze({
    systemId: "gb",
    profileId: "dmg-homebrew",
    displayName: "Game Boy (DMG) Homebrew",
    runtimeId: "gb-sm83-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Game Boy (DMG)",
      tier: "homebrew-subset",
      guestFormat: "Game Boy DMG homebrew ROM (.gb)",
      scope:
        "Clean-room Zig WASM Sharp SM83 firmware-free DMG homebrew subset (160x144, mappers ROM-only/MBC1/MBC3/MBC5, rejects CGB-only ROMs, no Nintendo boot ROM, 4-channel stereo APU 44.1 kHz PCM). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/gb.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/gb.mjs",
    status: "experimental",
    extensions: [".gb"],
    limits: {
      maxRomBytes: 2097152,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 100000,
      targetHz: 60,
      width: 160,
      height: 144,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-8"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/LIJI32/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
      revision: "ea667ad79aa28409f034b1fd6da7304e1844750d",
      vendorUrl: "https://github.com/developing-today-vendored/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
      licenseUrl: "https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/gb.json",
    },
    cabinetRoute: "/try/system/gb/",
  }),
  deepFreeze({
    systemId: "gbc",
    profileId: "cgb-homebrew",
    displayName: "Game Boy Color (CGB) Homebrew",
    runtimeId: "gb-sm83-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Game Boy Color (CGB)",
      tier: "homebrew-subset",
      guestFormat: "Game Boy Color / DMG-compat homebrew ROM (.gbc, .gb)",
      scope:
        "Clean-room Zig WASM Sharp SM83 firmware-free CGB homebrew subset (160x144 RGB555, mappers ROM-only/MBC1/MBC3/MBC5, accepts DMG-compat ROMs, no Nintendo boot ROM, 4-channel stereo APU 44.1 kHz PCM). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/gbc.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/gb.mjs",
    status: "experimental",
    extensions: [".gbc", ".gb"],
    limits: {
      maxRomBytes: 2097152,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 160,
      height: 144,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-8"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/LIJI32/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
      revision: "ea667ad79aa28409f034b1fd6da7304e1844750d",
      vendorUrl: "https://github.com/developing-today-vendored/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
      licenseUrl: "https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/gb.json",
    },
    cabinetRoute: "/try/system/gbc/",
  }),
  deepFreeze({
    systemId: "gba",
    profileId: "gba-hle-homebrew",
    displayName: "Game Boy Advance (Homebrew)",
    runtimeId: "gba-arm7tdmi-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Game Boy Advance",
      tier: "homebrew-subset",
      guestFormat: "Game Boy Advance homebrew ROM (.gba)",
      scope:
        "Clean-room Zig WASM ARM7TDMI (ARM+Thumb) firmware-free HLE core (240x160 BGR555, video modes 0/1/2/3/4/5, affine BG2/BG3 & affine/double-size OBJ, HLE boot/SWI with zero Nintendo BIOS bytes, 4-channel PSG + DirectSound A/B FIFO 44.1 kHz stereo PCM). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/gba.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/gba.mjs",
    status: "experimental",
    extensions: [".gba"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 400000,
      targetHz: 60,
      width: 240,
      height: 160,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-10"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/skylersaleh/SkyEmu/tree/c40cef7797143a37ae57dc771cd32899e02191f9",
      revision: "c40cef7797143a37ae57dc771cd32899e02191f9",
      vendorUrl: "https://github.com/developing-today-vendored/SkyEmu/tree/c40cef7797143a37ae57dc771cd32899e02191f9",
      licenseUrl: "https://github.com/skylersaleh/SkyEmu/blob/c40cef7797143a37ae57dc771cd32899e02191f9/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/gba.json",
    },
    cabinetRoute: "/try/system/gba/",
  }),
  deepFreeze({
    systemId: "dos",
    profileId: "dos-homebrew",
    displayName: "DOS 8086 (Homebrew .COM/.EXE)",
    runtimeId: "dos-8086-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "DOS (8086 Real-Mode)",
      tier: "homebrew-subset",
      guestFormat: "DOS 8086 .COM / MZ .EXE executable (.com, .exe)",
      scope:
        "Clean-room Zig WASM Intel 8086 Real-Mode .COM/.EXE homebrew subset (320x200 VGA Mode 13h 256-color DAC, INT 10h/16h/21h HLE, zero SeaBIOS/FreeDOS, PIT 8253 PC Speaker + OPL2 YM3812 FM 44.1 kHz stereo PCM). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/dos.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/dos.mjs",
    status: "experimental",
    extensions: [".com", ".exe"],
    limits: {
      maxRomBytes: 524288,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 320,
      height: 200,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-8", "keyboard"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/copy/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
      revision: "d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
      vendorUrl: "https://github.com/developing-today-vendored/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
      licenseUrl: "https://github.com/copy/v86/blob/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/dos.json",
    },
    cabinetRoute: "/try/system/dos/",
  }),
  deepFreeze({
    systemId: "snes",
    profileId: "snes-homebrew",
    displayName: "Super Nintendo / SNES (Homebrew)",
    runtimeId: "snes-65816-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Super Nintendo Entertainment System (SNES)",
      tier: "homebrew-subset",
      guestFormat: "SNES LoROM homebrew cartridge (.sfc, .smc)",
      scope:
        "Clean-room Zig WASM WDC 65816 + LoROM + 256x224 BG1 PPU + SPC700 IPL/S-DSP 8-voice BRR ADPCM + Joypad1 homebrew subset (128 KiB WRAM, 64 KiB VRAM, 64 KiB ARAM, 512 B BGR555 CGRAM, 32 KiB SRAM, optional 512-byte SMC header stripping). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/snes.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/snes.mjs",
    status: "experimental",
    extensions: [".sfc", ".smc"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 256,
      height: 224,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-12"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/angelo-wf/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
      revision: "9db90b86e46a377609305e298dd92d71cd1d4c8a",
      vendorUrl: "https://github.com/developing-today-vendored/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
      licenseUrl: "https://github.com/angelo-wf/LakeSnes/blob/9db90b86e46a377609305e298dd92d71cd1d4c8a/LICENSE.txt",
      noticesPath: "pkgs/id-explorer/platforms/notices/snes.json",
    },
    cabinetRoute: "/try/system/snes/",
  }),
  deepFreeze({
    systemId: "genesis",
    profileId: "genesis-homebrew",
    displayName: "Sega Genesis / Mega Drive (Homebrew)",
    runtimeId: "genesis-m68k-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Sega Genesis / Mega Drive",
      tier: "homebrew-subset",
      guestFormat: "Sega Genesis / Mega Drive homebrew ROM (.md, .bin, .gen)",
      scope:
        "Clean-room Zig WASM Motorola 68000 + VDP + SN76489 PSG + YM2612 OPN2 FM/DAC homebrew subset (320x224 9-bit CRAM, 64 KiB 68K RAM, 64 KiB VRAM, Plane A/B 4bpp tiles, Level 6 VBlank IRQ, Joypad 1 TH-muxed input, zero proprietary Sega TMSS/BIOS bytes). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/genesis.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/genesis.mjs",
    status: "experimental",
    extensions: [".md", ".bin", ".gen"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 200000,
      targetHz: 60,
      width: 320,
      height: 224,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-8"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/pixel-clover/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
      revision: "79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
      vendorUrl: "https://github.com/developing-today-vendored/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
      licenseUrl: "https://github.com/pixel-clover/sandopolis/blob/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/genesis.json",
    },
    cabinetRoute: "/try/system/genesis/",
  }),
  deepFreeze({
    systemId: "psx",
    profileId: "psx-homebrew",
    displayName: "PlayStation (PS-X EXE Homebrew)",
    runtimeId: "psx-r3000a-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Sony PlayStation (PSX)",
      tier: "homebrew-subset",
      guestFormat: "PlayStation PS-X EXE homebrew executable (.exe, .psx)",
      scope:
        "Clean-room Zig WASM MIPS R3000A + GPU GP0/GP1 + 24-voice SPU ADPCM + OpenBIOS HLE homebrew subset (320x240 BGR555 VRAM, 2 MiB main RAM, 512 KiB SPU RAM, Joypad MMIO, zero Sony BIOS bytes). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/psx.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/psx.mjs",
    status: "experimental",
    extensions: [".exe", ".psx"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 250000,
      targetHz: 60,
      width: 320,
      height: 240,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-14"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/allkern/psxe/tree/8459c63ed78c703f46e3c51daa65a2fdf96d02e6",
      revision: "8459c63ed78c703f46e3c51daa65a2fdf96d02e6",
      vendorUrl: "https://github.com/developing-today-vendored/psxe/tree/8459c63ed78c703f46e3c51daa65a2fdf96d02e6",
      licenseUrl: "https://github.com/allkern/psxe/blob/8459c63ed78c703f46e3c51daa65a2fdf96d02e6/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/psx.json",
    },
    cabinetRoute: "/try/system/psx/",
  }),
  deepFreeze({
    systemId: "n64",
    profileId: "n64-homebrew",
    displayName: "Nintendo 64 (Homebrew)",
    runtimeId: "n64-r4300i-wasm",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: {
      upstreamName: "Nintendo 64",
      tier: "homebrew-subset",
      guestFormat: "Nintendo 64 big-endian homebrew ROM (.z64)",
      scope:
        "Clean-room Zig WASM MIPS R4300i big-endian firmware-free HLE homebrew subset (4 MiB RDRAM, 320x240 VI RGBA5551/RGBA8888 framebuffer, AI RDRAM stereo PCM DMA, SI/PIF Controller 1 MMIO, zero Nintendo IPL3/CIC bytes, RSP/RDP omitted). Not an ID/Roc app platform.",
    },
    declarationPath: "pkgs/id/platforms/fantasy-console/n64.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/n64.mjs",
    status: "experimental",
    extensions: [".z64"],
    limits: {
      maxRomBytes: 1048576,
      maxMemoryBytes: 16777216,
      maxFuelPerFrame: 300000,
      targetHz: 60,
      width: 320,
      height: 240,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: "rgba8888",
      input: ["gamepad-14"],
      stepMode: "instruction",
      audio: "pcm",
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/ares-emulator/ares/tree/6925524f48444ff7bb637d6c4ce92a09e349de05",
      revision: "6925524f48444ff7bb637d6c4ce92a09e349de05",
      vendorUrl: "https://github.com/developing-today-vendored/ares/tree/6925524f48444ff7bb637d6c4ce92a09e349de05",
      licenseUrl: "https://github.com/ares-emulator/ares/blob/6925524f48444ff7bb637d6c4ce92a09e349de05/LICENSE",
      noticesPath: "pkgs/id-explorer/platforms/notices/n64.json",
    },
    cabinetRoute: "/try/system/n64/",
  }),
]);

const BUILTIN_CARTRIDGE_SYSTEM_IDS = new Set(
  BUILTIN_SYSTEMS.filter((entry) => entry.rocAppPlatform === false).map((entry) => entry.systemId)
);

export const defaultRegistry = createSystemRegistry(BUILTIN_SYSTEMS, {
  requireCommitPinnedLicense: true,
});
