import nodeAssert from "node:assert/strict";
import { resolve } from "node:path";
import { after as nodeAfter, test as nodeTest } from "node:test";
import { SUPER_E2E_ROOT, normalizeMilestones, normalizeTiers } from "./env.mjs";

export const COLLECTOR_SYMBOL = Symbol.for("super-e2e.collector");
const CANONICAL_SELFTEST_PATH = resolve(SUPER_E2E_ROOT, "harness/selftest.test.mjs");

export class MissingArtifactError extends Error {
  constructor(message, options) {
    super(message, options);
    this.name = "MissingArtifactError";
  }
}

export class OracleAssertionError extends Error {
  constructor(oracleId, message, details) {
    super(`[${oracleId}] ${message}`);
    this.name = "OracleAssertionError";
    this.oracleId = oracleId;
    this.details = details;
  }
}

export class ProtocolViolationError extends Error {
  constructor(message, details) {
    super(message);
    this.name = "ProtocolViolationError";
    this.details = details;
  }
}

export class TimeoutError extends Error {
  constructor(message) {
    super(message);
    this.name = "TimeoutError";
  }
}

export const KNOWN_ORACLES = Object.freeze([
  "ORA-GIT-CI",
  "ORA-PORT-CAP",
  "ORA-BAO-STREAM",
  "ORA-GRAPH-QUERY",
  "ORA-SCALE-LAT",
  "ORA-MULTI-HOST",
  "ORA-WS-BINARY",
  "ORA-RUN-REPLAY",
  "ORA-RANK-TRUST",
  "ORA-WORLD-AUTH",
  "ORA-ACCESS-ACL",
  "ORA-AVATAR-CHAT",
  "ORA-FLOORPLAN-TOPO",
  "ORA-PHYSICS-COLL",
  "ORA-BACKROOM-PROPS",
  "ORA-WAREHOUSE-TUBE",
  "ORA-ATMOS-AUDIO",
  "ORA-OFFLINE-SYNC",
  "ORA-A11Y-MOBILE",
  "ORA-LIVE-DEPLOY",
]);

const KNOWN_ORACLE_SET = new Set(KNOWN_ORACLES);

export const FEATURE_INVENTORY = Object.freeze([
  "A1-01", "A1-02", "A1-03", "A1-04", "A1-05", "A1-06", "A1-07", "A1-08", "A1-09", "A1-10",
  "A2-01", "A2-02", "A2-03", "A2-04", "A2-05", "A2-06", "A2-07", "A2-08", "A2-09",
  "A2-10", "A2-11", "A2-12", "A2-13", "A2-14", "A2-15", "A2-16", "A2-17", "A2-18",
  "A3-01", "A3-02", "A3-03", "A3-04", "A3-05", "A3-06", "A3-07", "A3-08", "A3-09", "A3-10",
  "A4-W01", "A4-W02", "A4-W03", "A4-W04", "A4-W05", "A4-W06", "A4-W07", "A4-W08",
  "A4-A01", "A4-A02", "A4-A03", "A4-A04", "A4-A05", "A4-A06", "A4-A07",
  "A4-M01", "A4-M02", "A4-M03", "A4-M04", "A4-M05", "A4-M06", "A4-M07", "A4-M08",
  "A4-P01", "A4-P02", "A4-P03", "A4-P04", "A4-P05",
  "A4-C01", "A4-C02", "A4-C03", "A4-C04",
  "A4-B01", "A4-B02", "A4-B03", "A4-B04", "A4-B05",
  "A4-T01", "A4-T02", "A4-T03", "A4-T04", "A4-T05", "A4-T06", "A4-T07", "A4-T08", "A4-T09",
  "A4-S01", "A4-S02", "A4-S03",
  "A4-E01", "A4-E02",
  "A4-O01", "A4-O02", "A4-O03", "A4-O04",
]);

export const QUALITY_BAR_IDS = Object.freeze(["QB-01", "QB-02", "QB-03", "QB-04", "QB-05", "QB-06"]);

export const EDGE_CASE_INVENTORY = Object.freeze(
  Array.from({ length: 18 }, (_, i) => `EC-${String(i + 1).padStart(2, "0")}`),
);

export const PBT_IDS = Object.freeze(
  Array.from({ length: 12 }, (_, i) => `PBT-${String(i + 1).padStart(2, "0")}`),
);

export const MBT_IDS = Object.freeze(
  Array.from({ length: 7 }, (_, i) => `MBT-${String(i + 1).padStart(2, "0")}`),
);

export const VALID_SPEC_FEATURES = new Set([
  ...FEATURE_INVENTORY,
  ...QUALITY_BAR_IDS,
  ...EDGE_CASE_INVENTORY,
  ...PBT_IDS,
  ...MBT_IDS,
  "LIVE-SMOKE",
]);

export const COVERAGE_FLOORS = Object.freeze({
  features: 93,
  edgeCases: 18,
  tier1: 465,
  tier2: 465,
  tier3: 95,
  tier4: 50,
  total: 1069,
});

function failOracle(oracleId, condition, message, details) {
  if (!condition) {
    throw new OracleAssertionError(oracleId, message, details);
  }
}

function deepEqualOk(actual, expected) {
  try {
    nodeAssert.deepEqual(actual, expected);
    return true;
  } catch {
    return false;
  }
}

function isNonEmptyString(value) {
  return typeof value === "string" && value.trim().length > 0;
}

function isFiniteNonNeg(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function isFinitePos(value) {
  return typeof value === "number" && Number.isFinite(value) && value > 0;
}

function isNonNegSafeInt(value) {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

const U64_MAX = 18446744073709551615n;
const GITHUB_ISSUE_URL_PREFIX = "https://github.com/developing-today/code/issues/";

function isValidIssueRef(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  let digits = null;
  if (trimmed.startsWith("#")) {
    digits = trimmed.slice(1);
  } else if (trimmed.startsWith(GITHUB_ISSUE_URL_PREFIX)) {
    digits = trimmed.slice(GITHUB_ISSUE_URL_PREFIX.length);
  } else {
    return false;
  }
  if (!/^[1-9][0-9]*$/.test(digits)) return false;
  try {
    const n = BigInt(digits);
    return n >= 1n && n <= U64_MAX;
  } catch {
    return false;
  }
}

function compareCanonical(a, b) {
  const sa = JSON.stringify(a);
  const sb = JSON.stringify(b);
  return sa < sb ? -1 : sa > sb ? 1 : 0;
}

function canonicalizeValue(value) {
  if (value === undefined) return ["undef"];
  if (value === null) return ["null"];
  if (typeof value === "boolean") return ["bool", value];
  if (typeof value === "string") return ["str", value];
  if (typeof value === "bigint") return ["bigint", value.toString()];
  if (typeof value === "number") {
    if (Number.isNaN(value)) return ["num", "NaN"];
    if (Object.is(value, -0)) return ["num", "-0"];
    if (value === Infinity) return ["num", "Inf"];
    if (value === -Infinity) return ["num", "-Inf"];
    return ["num", value];
  }
  if (value instanceof Date) {
    return ["date", Number.isNaN(value.getTime()) ? "NaN" : value.getTime()];
  }
  if (value instanceof RegExp) {
    return ["regexp", value.source, value.flags];
  }
  if (value instanceof Map) {
    return [
      "map",
      Array.from(value.entries())
        .map(([k, v]) => [canonicalizeValue(k), canonicalizeValue(v)])
        .sort(compareCanonical),
    ];
  }
  if (value instanceof Set) {
    return ["set", Array.from(value.values()).map(canonicalizeValue).sort(compareCanonical)];
  }
  if (Array.isArray(value)) {
    return ["arr", value.map(canonicalizeValue)];
  }
  if (typeof value === "object") {
    return [
      "obj",
      Object.keys(value)
        .sort()
        .map((key) => [key, canonicalizeValue(value[key])]),
    ];
  }
  return [typeof value, String(value)];
}

function canonicalJsonString(value) {
  return JSON.stringify(canonicalizeValue(value));
}

function isValidFen(raw) {
  if (typeof raw !== "string" || raw.length === 0 || raw !== raw.trim()) return false;
  const fields = raw.split(" ");
  if (fields.length !== 6) return false;
  const [placement, turn, castling, ep, halfmove, fullmove] = fields;
  const ranks = placement.split("/");
  if (ranks.length !== 8) return false;
  let whiteKings = 0;
  let blackKings = 0;
  for (const rank of ranks) {
    let squares = 0;
    let prevDigit = false;
    for (const ch of rank) {
      if (ch >= "1" && ch <= "8") {
        if (prevDigit) return false;
        squares += Number(ch);
        prevDigit = true;
      } else if ("pnbrqkPNBRQK".includes(ch)) {
        if (ch === "K") whiteKings += 1;
        else if (ch === "k") blackKings += 1;
        squares += 1;
        prevDigit = false;
      } else {
        return false;
      }
    }
    if (squares !== 8) return false;
  }
  if (whiteKings !== 1 || blackKings !== 1) return false;
  if (turn !== "w" && turn !== "b") return false;
  if (castling !== "-") {
    if (!/^[KQkq]{1,4}$/.test(castling) || new Set(castling).size !== castling.length) return false;
  }
  if (ep !== "-" && !/^[a-h][36]$/.test(ep)) return false;
  if (!/^(?:0|[1-9]\d*)$/.test(halfmove)) return false;
  if (!/^[1-9]\d*$/.test(fullmove)) return false;
  return true;
}

function decodeHtmlEntitiesOnce(str) {
  return str
    .replace(/&#x([0-9a-f]+);?/gi, (_, hex) => {
      const cp = Number.parseInt(hex, 16);
      return cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : "";
    })
    .replace(/&#(\d+);?/g, (_, dec) => {
      const cp = Number.parseInt(dec, 10);
      return cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : "";
    })
    .replace(/&([a-z]+);?/gi, (full, name) => {
      switch (name.toLowerCase()) {
        case "tab":
          return "\t";
        case "newline":
          return "\n";
        case "colon":
          return ":";
        case "sol":
          return "/";
        case "plus":
          return "+";
        case "lt":
          return "<";
        case "gt":
          return ">";
        case "quot":
          return '"';
        case "apos":
          return "'";
        case "amp":
          return "&";
        case "equals":
          return "=";
        case "nbsp":
          return " ";
        default:
          return full;
      }
    });
}

function isPlainObject(v) {
  return Boolean(v && typeof v === "object" && !Array.isArray(v));
}

function isPointObj(v) {
  return isPlainObject(v) && typeof v.x === "number" && Number.isFinite(v.x) && typeof v.y === "number" && Number.isFinite(v.y);
}

const VALID_RUN_KINDS = new Set([
  "start",
  "pause",
  "resume",
  "restart",
  "input",
  "tick",
  "setting",
  "checkpoint",
  "end",
]);
const VALID_TRUST_LEVELS = new Set(["audited", "verified", "self_reported", "offline"]);
const VALID_TRUST_FILTERS = new Set(["verified_tier", "verified", "audited", "self_reported", "offline", "step_assisted", "all"]);
const TRUST_RANK_ORDER = Object.assign(Object.create(null), {
  audited: 0,
  verified: 1,
  self_reported: 2,
  offline: 3,
});
const VALID_TUBE_BANNERS = new Set(["INITIALIZED", "REGISTERED", "WELCOME"]);
const CONTENT_ID_RE = /^content\/raw-blake3-256\.([0-9a-f]{64})$/;
const HEX64_LOWER_RE = /^[0-9a-f]{64}$/;
const IRIS_LABEL_RE = /^\d+\. \d+\.$/;
const CONTROL_OR_BIDI_RE = /[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/;
const ZERO_WIDTH_RE =
  /[\p{Cc}\p{Cf}\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180e\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]/gu;
function stripInvisibleAndMarks(text) {
  return text
    .replace(ZERO_WIDTH_RE, "")
    .normalize("NFKC")
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(ZERO_WIDTH_RE, "")
    .normalize("NFKC")
    .replace(ZERO_WIDTH_RE, "");
}
const EVENT_HANDLER_NAMES =
  "abort|activate|afterprint|animation[a-z]*|auxclick|before[a-z]*|begin[a-z]*|blur|cancel|canplay[a-z]*|change|click|close|command|composition[a-z]*|contentvisibilityautostatechange|contextmenu|copy|cuechange|cut|dblclick|drag[a-z]*|durationchange|emptied|end|ended|error|focus[a-z]*|formdata|gotpointercapture|hashchange|input|invalid|key[a-z]*|languagechange|load[a-z]*|lostpointercapture|message[a-z]*|mouse[a-z]*|offline|online|open|page[a-z]*|paste|pause|play[a-z]*|pointer[a-z]*|popstate|progress|ratechange|rejectionhandled|repeat[a-z]*|reset|resize|scroll[a-z]*|search|securitypolicyviolation|seek[a-z]*|select[a-z]*|slotchange|snapchange|stalled|start|storage|submit|suspend|timeupdate|toggle|touch[a-z]*|transition[a-z]*|unhandledrejection|unload|volumechange|waiting|wheel";
const XSS_PAYLOAD_RE = new RegExp(
  `<\\s*(?:script|iframe|object|embed|svg|img|video|audio|style|link|meta|base)\\b|<[^>]*\\bon[a-z]+\\s*=|[/"'\`\\\\]\\s*on(?!ly\\b)[a-z]+\\s*=|\\bon(?:${EVENT_HANDLER_NAMES})\\s*=|(?:javascript|vbscript)\\s*:|data\\s*:\\s*(?:text\\/html|image\\/svg\\+xml|application\\/xhtml\\+xml)`,
  "i",
);

function hasXssPayload(raw) {
  let decoded = raw;
  let converged = false;
  for (let i = 0; i < 16; i++) {
    const next = decodeHtmlEntitiesOnce(decoded);
    if (next === decoded) {
      converged = true;
      break;
    }
    decoded = next;
  }
  if (!converged) return true;
  const rawClean = raw.replace(ZERO_WIDTH_RE, "").replace(/\u00a0/g, " ");
  const decodedClean = decoded.replace(ZERO_WIDTH_RE, "").replace(/\u00a0/g, " ");
  if (
    XSS_PAYLOAD_RE.test(raw) ||
    XSS_PAYLOAD_RE.test(rawClean) ||
    XSS_PAYLOAD_RE.test(decoded) ||
    XSS_PAYLOAD_RE.test(decodedClean)
  ) {
    return true;
  }
  const compact = decodedClean.replace(/[\x00-\x20\x7f]+/g, "");
  return /(?:javascript|vbscript):|data:(?:text\/html|image\/svg\+xml|application\/xhtml\+xml)/i.test(compact);
}

export const ORACLE_VALIDATORS = Object.freeze({
  "ORA-GIT-CI"(obs = {}, msg = "Git/CI/Docs/Security hygiene check failed") {
    failOracle("ORA-GIT-CI", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    for (const k of ["preflightExit", "moduleReachExit", "prodLinesExit", "researchCheckExit", "exitCode"]) {
      if (obs[k] !== undefined) {
        checked++;
        failOracle("ORA-GIT-CI", obs[k] === 0, `${msg}: ${k}=${obs[k]} expected 0`, obs);
      }
    }
    if (obs.shadowRefPresent !== undefined) {
      checked++;
      failOracle("ORA-GIT-CI", obs.shadowRefPresent === false, `${msg}: shadow refs/heads/origin/main present`);
    }
    if (obs.leakedSecrets !== undefined) {
      checked++;
      failOracle(
        "ORA-GIT-CI",
        Array.isArray(obs.leakedSecrets) && obs.leakedSecrets.length === 0,
        `${msg}: secret leak detected (${JSON.stringify(obs.leakedSecrets)})`,
        obs,
      );
    }
    if (obs.docProofs !== undefined) {
      checked++;
      failOracle(
        "ORA-GIT-CI",
        Array.isArray(obs.docProofs) && obs.docProofs.length > 0,
        `${msg}: docProofs must be a non-empty array`,
      );
      for (const item of obs.docProofs) {
        failOracle("ORA-GIT-CI", isPlainObject(item), `${msg}: docProofs entry must be a non-null object`, item);
        const hasIdentity = ["id", "name", "url", "path"].some((f) => isNonEmptyString(item[f]));
        failOracle("ORA-GIT-CI", hasIdentity, `${msg}: docProofs entry missing non-empty id/name/url/path`, item);
        for (const flag of ["checked", "ok", "pass"]) {
          if (item[flag] !== undefined) {
            failOracle(
              "ORA-GIT-CI",
              typeof item[flag] === "boolean",
              `${msg}: docProofs.${flag} must be a strict boolean`,
              item,
            );
          }
        }
        failOracle(
          "ORA-GIT-CI",
          item.checked !== false && item.ok !== false && item.pass !== false,
          `${msg}: docProofs entry failed/unchecked`,
          item,
        );
        const hasPassingFlag = item.checked === true || item.ok === true || item.pass === true;
        const hasEvidence = ["proof", "evidence", "commit", "runId"].some((f) => isNonEmptyString(item[f]));
        failOracle(
          "ORA-GIT-CI",
          hasPassingFlag || hasEvidence,
          `${msg}: docProofs entry '${item.id || item.name || item.url || item.path}' requires checked/ok/pass===true or non-empty proof/evidence/commit/runId`,
          item,
        );
        if (item.checked) {
          failOracle(
            "ORA-GIT-CI",
            isNonEmptyString(item.proof),
            `${msg}: checked doc entry '${item.id || item.name || item.url || item.path}' lacks executable proof`,
            item,
          );
        }
      }
    }
    failOracle("ORA-GIT-CI", checked > 0, `${msg}: empty observation`);
  },

  "ORA-PORT-CAP"(obs = {}, msg = "Store-port or capability boundary violated") {
    failOracle("ORA-PORT-CAP", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.crossPortShortcutAllowed !== undefined) {
      checked++;
      failOracle("ORA-PORT-CAP", obs.crossPortShortcutAllowed === false, `${msg}: cross-port shortcut allowed`);
    }
    if (obs.unauthorizedAllowed !== undefined) {
      checked++;
      failOracle("ORA-PORT-CAP", obs.unauthorizedAllowed === false, `${msg}: unauthorized request admitted`);
    }
    if (obs.tokenAuthStatus !== undefined) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        typeof obs.tokenValid === "boolean",
        `${msg}: tokenAuthStatus requires explicit boolean tokenValid`,
        obs,
      );
      const expected = obs.tokenValid ? [200, 201, 204] : [401, 403];
      failOracle(
        "ORA-PORT-CAP",
        expected.includes(obs.tokenAuthStatus),
        `${msg}: tokenValid=${obs.tokenValid} returned HTTP ${obs.tokenAuthStatus}`,
        obs,
      );
    }
    if (obs.ed25519Valid !== undefined && (obs.accepted !== undefined || obs.ed25519Valid !== true)) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        typeof obs.ed25519Valid === "boolean" &&
          (obs.accepted === undefined || typeof obs.accepted === "boolean") &&
          (obs.ed25519Valid === true || obs.accepted === false),
        `${msg}: invalid or non-boolean Ed25519 signature was accepted`,
        obs,
      );
    }
    if (obs.cborCanonical !== undefined && (obs.accepted !== undefined || obs.cborCanonical !== true)) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        typeof obs.cborCanonical === "boolean" &&
          (obs.accepted === undefined || typeof obs.accepted === "boolean") &&
          (obs.cborCanonical === true || obs.accepted === false),
        `${msg}: non-canonical or non-boolean CBOR was accepted`,
        obs,
      );
    }
    if (obs.forkDetected === true) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        obs.frozen === true || obs.rejected === true,
        `${msg}: JournalForkProof did not freeze/reject conflicting sequence`,
        obs,
      );
    }
    if (obs.errorCode !== undefined) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        isNonEmptyString(obs.errorCode),
        `${msg}: missing typed refusal code`,
      );
    }
    if (obs.ports !== undefined) {
      checked++;
      failOracle(
        "ORA-PORT-CAP",
        Array.isArray(obs.ports) &&
          obs.ports.length > 0 &&
          obs.ports.every(isNonEmptyString) &&
          new Set(obs.ports).size === obs.ports.length,
        `${msg}: ports must be non-empty distinct strings`,
      );
    }
    failOracle("ORA-PORT-CAP", checked > 0, `${msg}: empty observation`);
  },

  "ORA-BAO-STREAM"(obs = {}, msg = "Large-blob BLAKE3/Bao streaming contract failed") {
    failOracle("ORA-BAO-STREAM", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    let contentDigest = null;
    if (obs.contentId !== undefined) {
      checked++;
      const m = typeof obs.contentId === "string" ? CONTENT_ID_RE.exec(obs.contentId) : null;
      failOracle("ORA-BAO-STREAM", Boolean(m), `${msg}: invalid contentId '${String(obs.contentId)}'`);
      contentDigest = m[1];
    }
    if (obs.expectedDigest !== undefined || obs.actualDigest !== undefined) {
      checked++;
      failOracle(
        "ORA-BAO-STREAM",
        typeof obs.expectedDigest === "string" &&
          typeof obs.actualDigest === "string" &&
          HEX64_LOWER_RE.test(obs.expectedDigest) &&
          HEX64_LOWER_RE.test(obs.actualDigest),
        `${msg}: expectedDigest and actualDigest must both be 64-char lowercase hex`,
        obs,
      );
      failOracle(
        "ORA-BAO-STREAM",
        obs.expectedDigest === obs.actualDigest,
        `${msg}: digest mismatch (${obs.actualDigest} !== ${obs.expectedDigest})`,
      );
    }
    if (contentDigest !== null) {
      if (obs.expectedDigest !== undefined) {
        failOracle(
          "ORA-BAO-STREAM",
          contentDigest === obs.expectedDigest,
          `${msg}: contentId digest ${contentDigest} != expectedDigest ${obs.expectedDigest}`,
        );
      }
      if (obs.actualDigest !== undefined) {
        failOracle(
          "ORA-BAO-STREAM",
          contentDigest === obs.actualDigest,
          `${msg}: contentId digest ${contentDigest} != actualDigest ${obs.actualDigest}`,
        );
      }
    }
    if (obs.tampered !== undefined) {
      failOracle("ORA-BAO-STREAM", typeof obs.tampered === "boolean", `${msg}: tampered must be boolean`, obs);
    }
    if (obs.tampered === true) {
      checked++;
      failOracle(
        "ORA-BAO-STREAM",
        obs.accepted === false &&
          obs.rejected === true &&
          (obs.baoVerified === false || obs.baoVerified === undefined),
        `${msg}: 1-bit tamper was NOT strictly rejected`,
        obs,
      );
    } else if (obs.baoVerified !== undefined) {
      checked++;
      failOracle("ORA-BAO-STREAM", obs.baoVerified === true, `${msg}: Bao tree verification failed`);
    }
    if (obs.rangeRequested !== undefined) {
      failOracle("ORA-BAO-STREAM", typeof obs.rangeRequested === "boolean", `${msg}: rangeRequested must be boolean`, obs);
    }
    if (obs.outOfRange !== undefined) {
      failOracle("ORA-BAO-STREAM", typeof obs.outOfRange === "boolean", `${msg}: outOfRange must be boolean`, obs);
    }
    if (obs.rangeRequested === true) {
      checked++;
      if (obs.outOfRange === true) {
        failOracle("ORA-BAO-STREAM", obs.status === 416, `${msg}: out-of-range expected 416, got ${obs.status}`);
        failOracle(
          "ORA-BAO-STREAM",
          typeof obs.acceptRanges === "string" && obs.acceptRanges.toLowerCase() === "bytes",
          `${msg}: 416 missing Accept-Ranges: bytes (got '${obs.acceptRanges}')`,
        );
        const cr416 =
          typeof obs.contentRange === "string"
            ? /^bytes \*\/(0|[1-9]\d*)$/.exec(obs.contentRange)
            : null;
        failOracle(
          "ORA-BAO-STREAM",
          Boolean(cr416),
          `${msg}: 416 invalid Content-Range '${obs.contentRange}'`,
        );
        if (obs.totalBytes !== undefined) {
          const validTotal =
            typeof obs.totalBytes === "bigint"
              ? obs.totalBytes >= 0n
              : typeof obs.totalBytes === "number"
                ? Number.isSafeInteger(obs.totalBytes) && obs.totalBytes >= 0
                : typeof obs.totalBytes === "string" && /^(?:0|[1-9]\d*)$/.test(obs.totalBytes);
          failOracle(
            "ORA-BAO-STREAM",
            validTotal && BigInt(cr416[1]) === BigInt(obs.totalBytes),
            `${msg}: 416 Content-Range total '${cr416[1]}' != totalBytes '${obs.totalBytes}'`,
          );
        }
      } else {
        failOracle("ORA-BAO-STREAM", obs.status === 206, `${msg}: Range GET expected 206, got ${obs.status}`);
        failOracle(
          "ORA-BAO-STREAM",
          typeof obs.acceptRanges === "string" && obs.acceptRanges.toLowerCase() === "bytes",
          `${msg}: missing Accept-Ranges: bytes (got '${obs.acceptRanges}')`,
        );
        const crMatch =
          typeof obs.contentRange === "string"
            ? /^bytes (0|[1-9]\d*)-(0|[1-9]\d*)\/(0|[1-9]\d*)$/.exec(obs.contentRange)
            : null;
        failOracle(
          "ORA-BAO-STREAM",
          Boolean(crMatch),
          `${msg}: invalid Content-Range '${obs.contentRange}' (exact numeric total required)`,
        );
        const start = BigInt(crMatch[1]);
        const end = BigInt(crMatch[2]);
        const total = BigInt(crMatch[3]);
        failOracle(
          "ORA-BAO-STREAM",
          start <= end && total > 0n && end < total,
          `${msg}: logically invalid Content-Range '${obs.contentRange}'`,
        );
        if (obs.totalBytes !== undefined) {
          const validTotal =
            typeof obs.totalBytes === "bigint"
              ? obs.totalBytes >= 0n
              : typeof obs.totalBytes === "number"
                ? Number.isSafeInteger(obs.totalBytes) && obs.totalBytes >= 0
                : typeof obs.totalBytes === "string" && /^(?:0|[1-9]\d*)$/.test(obs.totalBytes);
          failOracle(
            "ORA-BAO-STREAM",
            validTotal && total === BigInt(obs.totalBytes),
            `${msg}: 206 Content-Range total '${crMatch[3]}' != totalBytes '${obs.totalBytes}'`,
          );
        }
        if (obs.expectedSliceDigest !== undefined || obs.actualSliceDigest !== undefined) {
          failOracle(
            "ORA-BAO-STREAM",
            typeof obs.expectedSliceDigest === "string" &&
              typeof obs.actualSliceDigest === "string" &&
              HEX64_LOWER_RE.test(obs.expectedSliceDigest) &&
              HEX64_LOWER_RE.test(obs.actualSliceDigest) &&
              obs.expectedSliceDigest === obs.actualSliceDigest,
            `${msg}: 206 slice BLAKE3 mismatch or non-64-hex digest pair`,
          );
        }
      }
    }
    if (obs.peakRssBytes !== undefined) {
      checked++;
      const cap = obs.maxRssBytes ?? 64 * 1024 * 1024;
      failOracle(
        "ORA-BAO-STREAM",
        isFiniteNonNeg(obs.peakRssBytes) && isFiniteNonNeg(cap) && obs.peakRssBytes <= cap,
        `${msg}: peak RSS ${obs.peakRssBytes} invalid or exceeded ceiling ${cap}`,
      );
    }
    failOracle("ORA-BAO-STREAM", checked > 0, `${msg}: empty observation`);
  },

  "ORA-GRAPH-QUERY"(obs = {}, msg = "Graph query differential or cursor authority failed") {
    failOracle("ORA-GRAPH-QUERY", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.actualRows !== undefined && obs.refEvalRows !== undefined) {
      checked++;
      failOracle(
        "ORA-GRAPH-QUERY",
        Array.isArray(obs.actualRows) && Array.isArray(obs.refEvalRows),
        `${msg}: actualRows and refEvalRows must be arrays`,
        { actual: obs.actualRows, expected: obs.refEvalRows },
      );
      if (obs.ordered === false) {
        const norm = (rows) => rows.map((r) => canonicalJsonString(r)).sort();
        failOracle(
          "ORA-GRAPH-QUERY",
          deepEqualOk(norm(obs.actualRows), norm(obs.refEvalRows)),
          `${msg}: unordered row set mismatch against ref_eval`,
          { actual: obs.actualRows, expected: obs.refEvalRows },
        );
      } else {
        failOracle(
          "ORA-GRAPH-QUERY",
          deepEqualOk(obs.actualRows.map(canonicalizeValue), obs.refEvalRows.map(canonicalizeValue)),
          `${msg}: row mismatch against ref_eval`,
          { actual: obs.actualRows, expected: obs.refEvalRows },
        );
      }
    }
    if (obs.concatenatedPages !== undefined && obs.fullScan !== undefined) {
      checked++;
      failOracle(
        "ORA-GRAPH-QUERY",
        Array.isArray(obs.concatenatedPages) && Array.isArray(obs.fullScan),
        `${msg}: concatenatedPages and fullScan must be arrays`,
      );
      failOracle(
        "ORA-GRAPH-QUERY",
        deepEqualOk(obs.concatenatedPages.map(canonicalizeValue), obs.fullScan.map(canonicalizeValue)),
        `${msg}: keyset pages do not concatenate to full scan`,
      );
    }
    if (obs.epochChanged === true || obs.revoked === true) {
      checked++;
      failOracle(
        "ORA-GRAPH-QUERY",
        obs.cursorRejected === true,
        `${msg}: stale KeysetCursor succeeded after epoch/revocation change`,
        obs,
      );
      const validErrs = ["CursorMismatch", "CursorExpired", "Expired", "StaleMask", "SnapshotChanged", "UnauthorizedGraph"];
      failOracle(
        "ORA-GRAPH-QUERY",
        validErrs.includes(obs.cursorError),
        `${msg}: missing or unexpected cursor error '${obs.cursorError}'`,
        obs,
      );
    }
    if (obs.disclosureProfile === "LowDisclosure" && obs.unauthorized === true) {
      checked++;
      failOracle(
        "ORA-GRAPH-QUERY",
        Array.isArray(obs.rows) && obs.rows.length === 0 && obs.scannedRows === 0 && !obs.leakedError,
        `${msg}: LowDisclosure leaked unauthorized graph existence or scan work`,
        obs,
      );
    }
    if (obs.deltaFinalState !== undefined && obs.freshQueryState !== undefined) {
      checked++;
      failOracle(
        "ORA-GRAPH-QUERY",
        deepEqualOk(obs.deltaFinalState, obs.freshQueryState),
        `${msg}: QueryFeed delta state diverged from fresh query`,
      );
    }
    failOracle("ORA-GRAPH-QUERY", checked > 0, `${msg}: empty observation`);
  },

  "ORA-SCALE-LAT"(obs = {}, msg = "Scale/latency SLA or bottleneck logging rule failed") {
    failOracle("ORA-SCALE-LAT", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    const hasValidIssuePlan = () => isValidIssueRef(obs.openLatencyIssue) && isNonEmptyString(obs.remediationPlan);
    if (obs.wanRttMs !== undefined) {
      checked++;
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(obs.wanRttMs) && isFiniteNonNeg(obs.localComputeUs),
        `${msg}: wanRttMs requires finite non-negative wanRttMs and localComputeUs`,
      );
    }
    if (obs.localComputeUs !== undefined) {
      checked++;
      const localLimitUs = obs.maxAllowedLocalUs ?? 10_000;
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(obs.localComputeUs) && isFiniteNonNeg(localLimitUs),
        `${msg}: localComputeUs and maxAllowedLocalUs must be finite and non-negative`,
      );
      failOracle(
        "ORA-SCALE-LAT",
        obs.localComputeUs <= localLimitUs,
        `${msg}: localComputeUs ${obs.localComputeUs}us > ceiling ${localLimitUs}us`,
        obs,
      );
      if (obs.localComputeUs >= 100_000) {
        failOracle(
          "ORA-SCALE-LAT",
          hasValidIssuePlan(),
          `${msg}: localComputeUs ${obs.localComputeUs}us >= 100ms requires valid GitHub issue ref & remediationPlan`,
          obs,
        );
      }
    }
    if (obs.p50Us !== undefined) {
      checked++;
      failOracle("ORA-SCALE-LAT", isFiniteNonNeg(obs.p50Us), `${msg}: p50Us must be finite and non-negative`);
    }
    if (obs.p99Us !== undefined) {
      checked++;
      failOracle("ORA-SCALE-LAT", isFiniteNonNeg(obs.p99Us), `${msg}: p99Us must be finite and non-negative`);
      if (obs.p50Us !== undefined) {
        failOracle(
          "ORA-SCALE-LAT",
          obs.p50Us <= obs.p99Us,
          `${msg}: inconsistent latency percentiles p50=${obs.p50Us} > p99=${obs.p99Us}`,
        );
      }
      const p99LimitUs = obs.maxAllowedP99Us ?? 10_000;
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(p99LimitUs) && obs.p99Us <= p99LimitUs,
        `${msg}: local p99 ${obs.p99Us}us > ceiling ${p99LimitUs}us or invalid cap`,
        obs,
      );
      if (obs.p99Us >= 100_000) {
        failOracle(
          "ORA-SCALE-LAT",
          hasValidIssuePlan(),
          `${msg}: path latency ${obs.p99Us / 1000}ms >= 100ms requires valid GitHub issue ref & remediationPlan`,
          obs,
        );
      }
    }
    if (obs.maxObservedMs !== undefined) {
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(obs.maxObservedMs),
        `${msg}: maxObservedMs must be finite and non-negative`,
      );
    }
    const maxObservedMs =
      obs.maxObservedMs ??
      (typeof obs.p99Us === "number" ? obs.p99Us / 1000 : typeof obs.localComputeUs === "number" ? obs.localComputeUs / 1000 : undefined);
    if (typeof maxObservedMs === "number" && maxObservedMs >= 100) {
      checked++;
      failOracle(
        "ORA-SCALE-LAT",
        hasValidIssuePlan(),
        `${msg}: latency ${maxObservedMs}ms >= 100ms requires valid GitHub issue ref & <10ms/<1ms plan`,
        obs,
      );
    }
    if (typeof obs.p50Us === "number" && obs.requireSub1ms) {
      checked++;
      failOracle("ORA-SCALE-LAT", obs.p50Us < 1000, `${msg}: p50 ${obs.p50Us}us >= 1000us`);
    }
    if (obs.requestedCount !== undefined && obs.attainedCount !== undefined) {
      checked++;
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(obs.requestedCount) &&
          isFiniteNonNeg(obs.attainedCount) &&
          (obs.attainedCount >= obs.requestedCount || obs.wallDocumented === true),
        `${msg}: attained ${obs.attainedCount} < requested ${obs.requestedCount} without wall documentation`,
      );
    }
    if (obs.viewportEntityCount !== undefined) {
      checked++;
      const maxEntities = obs.maxViewportEntities ?? 500;
      failOracle(
        "ORA-SCALE-LAT",
        isFiniteNonNeg(obs.viewportEntityCount) &&
          isFiniteNonNeg(maxEntities) &&
          obs.viewportEntityCount <= maxEntities,
        `${msg}: O(1) viewport entity count invalid or exceeded (${obs.viewportEntityCount})`,
      );
    }
    failOracle("ORA-SCALE-LAT", checked > 0, `${msg}: empty observation`);
  },

  "ORA-MULTI-HOST"(obs = {}, msg = "Multi-host output/protocol parity failed") {
    failOracle("ORA-MULTI-HOST", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    const streamEntries = [
      ["cliOutput", obs.cliOutput],
      ["webOutput", obs.webOutput],
      ["wasmOutput", obs.wasmOutput],
      ["tuiOutput", obs.tuiOutput],
    ].filter(([, v]) => v !== undefined);
    for (const [k, v] of streamEntries) {
      failOracle(
        "ORA-MULTI-HOST",
        v !== null && (typeof v !== "string" || isNonEmptyString(v)),
        `${msg}: ${k} must be non-null and non-empty if string`,
      );
    }
    const streams = streamEntries.map(([, v]) => v);
    if (streams.length === 1) {
      failOracle("ORA-MULTI-HOST", false, `${msg}: multi-host output parity requires at least 2 host outputs`);
    }
    if (streams.length >= 2) {
      checked++;
      for (let i = 1; i < streams.length; i++) {
        failOracle(
          "ORA-MULTI-HOST",
          deepEqualOk(streams[i], streams[0]),
          `${msg}: multi-host stream mismatch between host 0 and host ${i}`,
          { host0: streams[0], hostN: streams[i] },
        );
      }
    }
    const exitEntries = [
      ["cliExitCode", obs.cliExitCode],
      ["webExitCode", obs.webExitCode],
      ["wasmExitCode", obs.wasmExitCode],
      ["tuiExitCode", obs.tuiExitCode],
    ].filter(([, v]) => v !== undefined);
    for (const [k, v] of exitEntries) {
      failOracle("ORA-MULTI-HOST", typeof v === "number" && Number.isInteger(v), `${msg}: ${k} must be a finite integer`);
    }
    const exits = exitEntries.map(([, v]) => v);
    if (exits.length >= 2) {
      checked++;
      for (let i = 1; i < exits.length; i++) {
        failOracle("ORA-MULTI-HOST", exits[i] === exits[0], `${msg}: exit code mismatch (${exits[i]} !== ${exits[0]})`);
      }
    }
    if (obs.mcuStrip === true && obs.bufferBytes !== undefined) {
      checked++;
      failOracle("ORA-MULTI-HOST", obs.bufferBytes === 9600, `${msg}: MCU RGB565 strip must be 9600B, got ${obs.bufferBytes}`);
    }
    if (obs.appCount !== undefined) {
      checked++;
      const min = obs.minApps ?? 285;
      failOracle(
        "ORA-MULTI-HOST",
        isFiniteNonNeg(obs.appCount) && isFiniteNonNeg(min) && obs.appCount >= min,
        `${msg}: discovered appCount ${obs.appCount} invalid or < ${min}`,
      );
    }
    failOracle("ORA-MULTI-HOST", checked > 0, `${msg}: empty observation`);
  },

  "ORA-WS-BINARY"(obs = {}, msg = "WebSocket framing or backpressure contract failed") {
    failOracle("ORA-WS-BINARY", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (Array.isArray(obs.seqs)) {
      checked++;
      failOracle("ORA-WS-BINARY", obs.seqs.length > 0, `${msg}: seqs cannot be empty`);
      for (let i = 0; i < obs.seqs.length; i++) {
        failOracle(
          "ORA-WS-BINARY",
          Number.isInteger(obs.seqs[i]) && obs.seqs[i] >= 0,
          `${msg}: WS seq[${i}] must be a non-negative integer (got ${String(obs.seqs[i])})`,
        );
        if (i > 0) {
          const ok = obs.strictIncrement ? obs.seqs[i] === obs.seqs[i - 1] + 1 : obs.seqs[i] > obs.seqs[i - 1];
          failOracle("ORA-WS-BINARY", ok, `${msg}: non-monotonic WS seq ${obs.seqs[i - 1]} -> ${obs.seqs[i]}`);
        }
      }
    }
    if (obs.slowConsumer === true) {
      checked++;
      failOracle(
        "ORA-WS-BINARY",
        [1008, 1009, 4000, 4001, 4002, 4009].includes(obs.closedCode),
        `${msg}: slow consumer not closed with cap code (got ${obs.closedCode})`,
      );
      failOracle(
        "ORA-WS-BINARY",
        obs.siblingAlive === true,
        `${msg}: slow consumer must explicitly confirm siblingAlive=true`,
      );
    }
    if (obs.oversized === true || obs.malformedFrame === true) {
      checked++;
      const badCloseCodes = [1002, 1003, 1007, 1008, 1009, 4000, 4001, 4002, 4009];
      failOracle(
        "ORA-WS-BINARY",
        obs.rejected === true || badCloseCodes.includes(obs.closedCode),
        `${msg}: invalid/oversized WS frame was not rejected with error code (got closedCode=${obs.closedCode})`,
      );
    }
    if (obs.resnapshotHash !== undefined || obs.expectedHash !== undefined) {
      checked++;
      failOracle(
        "ORA-WS-BINARY",
        isNonEmptyString(obs.resnapshotHash) &&
          isNonEmptyString(obs.expectedHash) &&
          obs.resnapshotHash === obs.expectedHash,
        `${msg}: reconnect snapshot hash missing, empty, or mismatch`,
      );
    }
    failOracle("ORA-WS-BINARY", checked > 0, `${msg}: empty observation`);
  },

  "ORA-RUN-REPLAY"(obs = {}, msg = "Universal id.run/v1 lifecycle or replay verification failed") {
    failOracle("ORA-RUN-REPLAY", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.header !== undefined) {
      checked++;
      const h = obs.header;
      failOracle("ORA-RUN-REPLAY", Boolean(h && isNonEmptyString(h.runId) && isNonEmptyString(h.appId)), `${msg}: run header missing runId/appId`, h);
      failOracle(
        "ORA-RUN-REPLAY",
        (Number.isInteger(h.seed) || isNonEmptyString(h.seed)) && h.settings !== null && typeof h.settings === "object" && !Array.isArray(h.settings),
        `${msg}: run header requires non-null seed and settings object`,
        h,
      );
      if (h.buildSha256 !== undefined) {
        failOracle(
          "ORA-RUN-REPLAY",
          typeof h.buildSha256 === "string" && /^[0-9a-f]{64}$/i.test(h.buildSha256),
          `${msg}: invalid buildSha256 '${h.buildSha256}'`,
        );
      }
      if (h.offline !== undefined) {
        failOracle("ORA-RUN-REPLAY", typeof h.offline === "boolean", `${msg}: header.offline must be boolean`);
      }
    }
    if (Array.isArray(obs.frames)) {
      checked++;
      failOracle("ORA-RUN-REPLAY", obs.frames.length > 0, `${msg}: frames cannot be empty`);
      let prevSeq = 0;
      let paused = false;
      let ended = false;
      for (const f of obs.frames) {
        failOracle("ORA-RUN-REPLAY", f && typeof f === "object", `${msg}: frame must be an object`, f);
        failOracle("ORA-RUN-REPLAY", Number.isInteger(f.seq) && f.seq > prevSeq, `${msg}: non-monotonic seq ${f.seq} <= ${prevSeq}`, f);
        prevSeq = f.seq;
        failOracle("ORA-RUN-REPLAY", VALID_RUN_KINDS.has(f.kind), `${msg}: invalid frame kind '${f.kind}'`, f);
        if (f.kind === "end") {
          ended = true;
        } else if (f.kind === "restart") {
          paused = false;
          ended = false;
        } else if (f.kind === "pause") {
          failOracle("ORA-RUN-REPLAY", !ended, `${msg}: pause emitted after end at seq ${f.seq}`, f);
          paused = true;
        } else if (f.kind === "input") {
          failOracle("ORA-RUN-REPLAY", !ended, `${msg}: input emitted after end at seq ${f.seq}`, f);
        } else if (f.kind === "resume") {
          failOracle("ORA-RUN-REPLAY", !ended, `${msg}: resume emitted after end at seq ${f.seq}`, f);
          paused = false;
        } else if (f.kind === "start") {
          paused = false;
          ended = false;
        } else if (f.kind === "tick") {
          failOracle("ORA-RUN-REPLAY", !ended, `${msg}: tick emitted after end at seq ${f.seq}`, f);
          failOracle(
            "ORA-RUN-REPLAY",
            f.mode === "play" || f.mode === "next_tick",
            `${msg}: tick frame must specify mode 'play' or 'next_tick' (got '${f.mode}')`,
            f,
          );
          if (paused && f.mode === "play") {
            failOracle("ORA-RUN-REPLAY", false, `${msg}: play tick emitted while Paused at seq ${f.seq}`, f);
          }
        }
        if (f.dtMs !== undefined) {
          failOracle("ORA-RUN-REPLAY", isFiniteNonNeg(f.dtMs), `${msg}: invalid dtMs ${f.dtMs}`);
        }
      }
    }
    if (obs.corruptedStep !== undefined) {
      checked++;
      failOracle(
        "ORA-RUN-REPLAY",
        isNonNegSafeInt(obs.corruptedStep),
        `${msg}: corruptedStep must be a non-negative safe integer (got '${obs.corruptedStep}')`,
      );
      const stepRe = new RegExp(`^State diverged at (?:update|step) ${obs.corruptedStep}(?:$|\\s|[,:;)]|\\.(?!\\d))`, "i");
      const matchedMsg = isNonEmptyString(obs.haltedMessage) && stepRe.test(obs.haltedMessage);
      failOracle(
        "ORA-RUN-REPLAY",
        obs.haltedAtStep === obs.corruptedStep && matchedMsg,
        `${msg}: expected halt at step ${obs.corruptedStep} with divergence message, got step=${obs.haltedAtStep} msg='${obs.haltedMessage}'`,
      );
    } else if (obs.liveStateHash !== undefined || obs.replayStateHash !== undefined) {
      checked++;
      failOracle(
        "ORA-RUN-REPLAY",
        isNonEmptyString(obs.liveStateHash) &&
          isNonEmptyString(obs.replayStateHash) &&
          obs.liveStateHash === obs.replayStateHash,
        `${msg}: replay stateHash '${obs.replayStateHash}' missing, empty, or != live '${obs.liveStateHash}'`,
      );
    }
    if (obs.pausedPlayTickRejected !== undefined) {
      checked++;
      failOracle("ORA-RUN-REPLAY", obs.pausedPlayTickRejected === true, `${msg}: play tick allowed while Paused`);
    }
    failOracle("ORA-RUN-REPLAY", checked > 0, `${msg}: empty observation`);
  },

  "ORA-RANK-TRUST"(obs = {}, msg = "Leaderboard ranking, provenance or Pool exclusion violated") {
    failOracle("ORA-RANK-TRUST", obs && typeof obs === "object", `${msg}: observation object required`);
    if (obs.includeOffline !== undefined) {
      failOracle("ORA-RANK-TRUST", typeof obs.includeOffline === "boolean", `${msg}: includeOffline must be boolean`, obs);
    }
    if (obs.ascending !== undefined) {
      failOracle("ORA-RANK-TRUST", typeof obs.ascending === "boolean", `${msg}: ascending must be boolean`, obs);
    }
    if (obs.requireAsteriskForOffline !== undefined) {
      failOracle(
        "ORA-RANK-TRUST",
        typeof obs.requireAsteriskForOffline === "boolean",
        `${msg}: requireAsteriskForOffline must be boolean`,
        obs,
      );
    }
    if (obs.groupByTrust !== undefined) {
      failOracle("ORA-RANK-TRUST", typeof obs.groupByTrust === "boolean", `${msg}: groupByTrust must be boolean`, obs);
    }
    if (obs.trustFilter !== undefined) {
      failOracle(
        "ORA-RANK-TRUST",
        obs.trustFilter === null || obs.trustFilter === "" || VALID_TRUST_FILTERS.has(obs.trustFilter),
        `${msg}: invalid trustFilter '${obs.trustFilter}'`,
        obs,
      );
    }
    if (obs.rows !== undefined) {
      failOracle("ORA-RANK-TRUST", Array.isArray(obs.rows), `${msg}: rows must be an array`, obs.rows);
    }
    const groupByTrust =
      obs.groupByTrust !== undefined
        ? obs.groupByTrust
        : obs.trustFilter !== undefined
          ? !obs.trustFilter || obs.trustFilter === "all" || obs.trustFilter === "offline"
          : true;
    let checked = 0;

    // HARD VETO: Backroom Pool Table has NO score and NO leaderboard (normalized against encoding/traversal/case/query)
    let isPoolApp = false;
    if (obs.appId !== undefined) {
      failOracle("ORA-RANK-TRUST", typeof obs.appId === "string", `${msg}: appId must be a string`, obs);
      let decoded = obs.appId;
      let pctSettled = false;
      for (let i = 0; i < 16; i++) {
        let next;
        try {
          next = decodeURIComponent(decoded);
        } catch {
          failOracle("ORA-RANK-TRUST", false, `${msg}: malformed percent-encoding in appId '${obs.appId}'`, obs);
        }
        if (next === decoded) {
          pctSettled = true;
          break;
        }
        decoded = next;
      }
      failOracle(
        "ORA-RANK-TRUST",
        pctSettled && !/%[0-9a-f]{2}/i.test(decoded),
        `${msg}: percent-encoding in appId '${obs.appId}' did not settle within 16 passes`,
        obs,
      );
      const decodedBase = decoded.split("?")[0].split("#")[0];
      failOracle(
        "ORA-RANK-TRUST",
        !/[\x00-\x1f\x7f-\x9f\\]/.test(decodedBase),
        `${msg}: forbidden control char, backslash, or traversal in appId '${obs.appId}'`,
        obs,
      );
      const normalizeAppSegments = (raw) => {
        const base = raw.split("?")[0].split("#")[0];
        const pathSegments = base.split("/");
        const rawSegments = pathSegments.flatMap((s) => s.split(/[;:]/));
        failOracle(
          "ORA-RANK-TRUST",
          !/[\x00-\x1f\x7f-\x9f\\]/.test(base) && !pathSegments.includes("..") && !rawSegments.includes(".."),
          `${msg}: forbidden control char, backslash, or traversal in appId '${obs.appId}'`,
          obs,
        );
        const normSeg = (s) =>
          s
            .trim()
            .replace(/^\.+|\.+$/g, "")
            .trim()
            .toLowerCase()
            .replace(/[\s_.]+/g, "-")
            .replace(/-+/g, "-")
            .replace(/^-+|-+$/g, "");
        const segments = rawSegments.map(normSeg).filter(Boolean);
        const flattened = normSeg(base.replace(/[/\\\uff0f]+/g, "-"));
        if (flattened) segments.push(flattened);
        return segments;
      };
      const baseCleaned = stripInvisibleAndMarks(decoded);
      const cleaned = baseCleaned
        .replace(/[\u2010-\u2015\u2212\ufe58\ufe63\uff0d]/g, "-")
        .replace(/\uff0f/g, "/")
        .replace(/\u3002/g, ".");
      const isPoolSegments = (segs) =>
        segs.some((s) => {
          const flat = s.replaceAll("-", "");
          return (
            s === "super-backroom-pool" ||
            s === "backroom-pool" ||
            s === "super-pool" ||
            s === "pool" ||
            s === "pool-table" ||
            s === "backroom-pool-table" ||
            s === "super-pool-table" ||
            s === "super-backroom-pool-table" ||
            flat === "superbackroompool" ||
            flat === "backroompool" ||
            flat === "superpool" ||
            flat === "pool" ||
            flat === "pooltable" ||
            flat === "backroompooltable" ||
            flat === "superpooltable" ||
            flat === "superbackroompooltable"
          );
        });
      isPoolApp = isPoolSegments(normalizeAppSegments(cleaned));
    }
    if (isPoolApp) {
      let poolChecked = 0;
      if (obs.writeResponse !== undefined) {
        poolChecked++;
        failOracle(
          "ORA-RANK-TRUST",
          obs.writeResponse?.disabled === true && obs.writeResponse?.reason === "pool_has_no_score",
          `${msg}: HARD VETO — super-backroom-pool must return {disabled:true, reason:'pool_has_no_score'}`,
          obs.writeResponse,
        );
      }
      if (obs.rows !== undefined) {
        poolChecked++;
        failOracle(
          "ORA-RANK-TRUST",
          obs.rows.length === 0,
          `${msg}: HARD VETO — super-backroom-pool leaked ${obs.rows.length} leaderboard rows`,
          obs.rows,
        );
      }
      if (obs.scoreboardDomCount !== undefined) {
        poolChecked++;
        failOracle(
          "ORA-RANK-TRUST",
          obs.scoreboardDomCount === 0,
          `${msg}: HARD VETO — super-backroom-pool rendered ${obs.scoreboardDomCount} scoreboard DOM nodes`,
        );
      }
      if (obs.tampered === true || obs.overRateLimit === true) {
        poolChecked++;
        failOracle(
          "ORA-RANK-TRUST",
          obs.rejected === true || [400, 403, 409, 429].includes(obs.status),
          `${msg}: tampered or rate-abused leaderboard write was accepted on pool app`,
          obs,
        );
      }
      failOracle("ORA-RANK-TRUST", poolChecked > 0, `${msg}: pool check requires writeResponse, rows, scoreboardDomCount, or tampered`);
      return;
    }

    if (Array.isArray(obs.rows)) {
      checked++;
      let prevScore = null;
      let prevRank = 0;
      let prevTier = null;
      let prevRankedScore = null;
      let prevRankedTier = null;
      for (const r of obs.rows) {
        failOracle("ORA-RANK-TRUST", isPlainObject(r), `${msg}: row must be a plain object`, r);
        failOracle("ORA-RANK-TRUST", VALID_TRUST_LEVELS.has(r.trust), `${msg}: invalid trust '${r.trust}'`, r);
        failOracle("ORA-RANK-TRUST", typeof r.nextTickAssisted === "boolean", `${msg}: nextTickAssisted must be boolean`, r);
        failOracle(
          "ORA-RANK-TRUST",
          r.offline === undefined || typeof r.offline === "boolean",
          `${msg}: offline must be boolean when provided`,
          r,
        );
        failOracle(
          "ORA-RANK-TRUST",
          r.adjusted === undefined || typeof r.adjusted === "boolean",
          `${msg}: adjusted must be boolean when provided`,
          r,
        );
        failOracle(
          "ORA-RANK-TRUST",
          !(r.offline === true && r.trust !== "offline"),
          `${msg}: contradictory offline=true on non-offline trust '${r.trust}'`,
          r,
        );
        failOracle(
          "ORA-RANK-TRUST",
          !(r.offline === false && r.trust === "offline"),
          `${msg}: contradictory offline=false on offline trust`,
          r,
        );
        failOracle("ORA-RANK-TRUST", typeof r.score === "number" && Number.isFinite(r.score), `${msg}: score must be a finite number`, r);
        if (obs.includeOffline === false) {
          failOracle("ORA-RANK-TRUST", r.trust !== "offline", `${msg}: offline row leaked when includeOffline=false`, r);
        }
        if (obs.queryCohort) {
          failOracle("ORA-RANK-TRUST", r.cohort === obs.queryCohort, `${msg}: cohort mismatch '${r.cohort}' != '${obs.queryCohort}'`, r);
        }
        const isOffline = r.trust === "offline" || r.offline === true;
        const tier =
          TRUST_RANK_ORDER[r.trust] * 8 +
          (r.nextTickAssisted ? 4 : 0) +
          (isOffline ? 2 : 0) +
          (r.adjusted === true ? 1 : 0);
        if (prevTier !== null) {
          failOracle(
            "ORA-RANK-TRUST",
            tier >= prevTier,
            `${msg}: tier precedence violated (${r.trust}, nextTickAssisted=${r.nextTickAssisted}, offline=${r.offline}, adjusted=${r.adjusted}, tier=${tier}) after tier=${prevTier}`,
            r,
          );
          if (tier === prevTier) {
            const scoreOk = obs.ascending ? r.score >= prevScore : r.score <= prevScore;
            failOracle(
              "ORA-RANK-TRUST",
              scoreOk,
              `${msg}: unsorted score ${r.score} after ${prevScore} within (${r.trust}, nextTickAssisted=${r.nextTickAssisted}, offline=${r.offline}, adjusted=${r.adjusted})`,
              r,
            );
          }
        }
        if (r.rank !== undefined) {
          const strictBreak =
            prevRank > 0 && (r.score !== prevRankedScore || (groupByTrust && tier !== prevRankedTier));
          const rankOk = Number.isInteger(r.rank) && r.rank >= 1 && (strictBreak ? r.rank > prevRank : r.rank >= prevRank);
          failOracle(
            "ORA-RANK-TRUST",
            rankOk,
            `${msg}: invalid rank ${r.rank} after rank=${prevRank} (prevRankedScore=${prevRankedScore}, score=${r.score}, prevRankedTier=${prevRankedTier}, tier=${tier})`,
            r,
          );
          prevRank = r.rank;
          prevRankedScore = r.score;
          prevRankedTier = tier;
        }
        prevTier = tier;
        prevScore = r.score;
        if (r.trust === "offline" && obs.requireAsteriskForOffline !== false) {
          const titleOk =
            isNonEmptyString(r.title) &&
            stripInvisibleAndMarks(r.title).replace(/\*/g, "").trim().length > 0;
          const badgeHasStar = typeof r.badge === "string" && r.badge.includes("*");
          const hasStar = titleOk && (r.title.includes("*") || badgeHasStar);
          failOracle("ORA-RANK-TRUST", hasStar, `${msg}: offline row requires non-empty title (beyond '*') and '*' marker in title or badge`, r);
        }
      }
    }
    if (obs.tampered === true || obs.overRateLimit === true) {
      checked++;
      failOracle(
        "ORA-RANK-TRUST",
        obs.rejected === true || [400, 403, 409, 429].includes(obs.status),
        `${msg}: tampered or rate-abused leaderboard write was accepted`,
        obs,
      );
    }
    failOracle("ORA-RANK-TRUST", checked > 0, `${msg}: empty observation`);
  },

  "ORA-WORLD-AUTH"(obs = {}, msg = "Authoritative world persistence or convergence violated") {
    failOracle("ORA-WORLD-AUTH", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.roomOccupants !== undefined) {
      failOracle(
        "ORA-WORLD-AUTH",
        isNonNegSafeInt(obs.roomOccupants),
        `${msg}: roomOccupants must be a non-negative safe integer (got '${obs.roomOccupants}')`,
      );
      if (obs.roomOccupants > 0) {
        checked++;
        failOracle("ORA-WORLD-AUTH", obs.gateClosed === false, `${msg}: room gate must be explicitly false while occupants=${obs.roomOccupants} > 0`);
        failOracle("ORA-WORLD-AUTH", obs.rotationApplied === false, `${msg}: arcade rotationApplied must be explicitly false while occupants=${obs.roomOccupants} > 0`);
      } else if (obs.roomOccupants === 0 && (obs.gateClosed !== undefined || obs.rotationApplied !== undefined)) {
        checked++;
        if (obs.gateClosed !== undefined) {
          failOracle("ORA-WORLD-AUTH", typeof obs.gateClosed === "boolean", `${msg}: gateClosed must be boolean`);
        }
        if (obs.rotationApplied !== undefined) {
          failOracle("ORA-WORLD-AUTH", typeof obs.rotationApplied === "boolean", `${msg}: rotationApplied must be boolean`);
        }
      }
    }
    if (Array.isArray(obs.clientStates) && obs.clientStates.length >= 2) {
      checked++;
      const ref = obs.clientStates[0];
      for (let i = 1; i < obs.clientStates.length; i++) {
        failOracle(
          "ORA-WORLD-AUTH",
          deepEqualOk(obs.clientStates[i], ref),
          `${msg}: client ${i} diverged from client 0`,
          { c0: ref, ci: obs.clientStates[i] },
        );
      }
    }
    if (obs.evicted === true || obs.reconnected === true) {
      if (obs.restoredState !== undefined && obs.expectedState !== undefined) {
        checked++;
        failOracle(
          "ORA-WORLD-AUTH",
          deepEqualOk(obs.restoredState, obs.expectedState),
          `${msg}: state lost/corrupted across eviction or reconnect`,
          { restored: obs.restoredState, expected: obs.expectedState },
        );
      }
    }
    if (obs.staleRev === true) {
      checked++;
      failOracle(
        "ORA-WORLD-AUTH",
        obs.rejected === true && isNonEmptyString(obs.conflictError),
        `${msg}: stale-revision edit must explicitly set rejected=true and non-empty conflictError`,
      );
    }
    failOracle("ORA-WORLD-AUTH", checked > 0, `${msg}: empty observation`);
  },

  "ORA-ACCESS-ACL"(obs = {}, msg = "Access control, instance ACL, LockedRoom or zero-NPC boundary violated") {
    failOracle("ORA-ACCESS-ACL", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.npcs !== undefined) {
      checked++;
      failOracle(
        "ORA-ACCESS-ACL",
        Array.isArray(obs.npcs) && obs.npcs.length === 0,
        `${msg}: zero NPCs allowed at launch, found ${obs.npcs?.length}`,
      );
    }
    if (obs.lockedRoomEntered !== undefined) {
      checked++;
      failOracle("ORA-ACCESS-ACL", obs.lockedRoomEntered === false, `${msg}: LockedRoom was breached`);
    }
    if (obs.room !== undefined && obs.testingLockedRoom) {
      checked++;
      failOracle("ORA-ACCESS-ACL", obs.room !== "LockedRoom", `${msg}: player entered LockedRoom`);
    }
    if (obs.authorized === false) {
      checked++;
      const explicitlyDenied =
        obs.admitted === false || (obs.status !== undefined && [401, 403, 404].includes(obs.status));
      failOracle(
        "ORA-ACCESS-ACL",
        explicitlyDenied &&
          obs.admitted !== true &&
          (obs.status === undefined || [401, 403, 404].includes(obs.status)),
        `${msg}: unauthorized principal must be explicitly denied (admitted=false or status 401/403/404, got admitted=${obs.admitted} status=${obs.status})`,
        obs,
      );
    }
    if (obs.blockOverridesAllow === true) {
      checked++;
      failOracle("ORA-ACCESS-ACL", obs.admitted === false, `${msg}: blockUsers did not override allowUsers/friends`);
    }
    if (Array.isArray(obs.privateDrafts) && obs.exportedLogs !== undefined) {
      checked++;
      failOracle("ORA-ACCESS-ACL", obs.privateDrafts.length > 0, `${msg}: privateDrafts cannot be empty`);
      const text = typeof obs.exportedLogs === "string" ? obs.exportedLogs : JSON.stringify(obs.exportedLogs);
      for (const secret of obs.privateDrafts) {
        failOracle("ORA-ACCESS-ACL", isNonEmptyString(secret) && !text.includes(secret), `${msg}: private draft/token leaked into world logs`);
      }
    }
    failOracle("ORA-ACCESS-ACL", checked > 0, `${msg}: empty observation`);
  },

  "ORA-AVATAR-CHAT"(obs = {}, msg = "Avatar mapping, chat sanitization or EventTheme contract failed") {
    failOracle("ORA-AVATAR-CHAT", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.p2A !== undefined && obs.p2B !== undefined) {
      checked++;
      failOracle(
        "ORA-AVATAR-CHAT",
        isNonEmptyString(obs.p2A) && isNonEmptyString(obs.p2B) && obs.p2A === obs.p2B,
        `${msg}: non-deterministic or empty p2: trait derivation`,
      );
    }
    if (obs.sanitizedText !== undefined) {
      checked++;
      failOracle("ORA-AVATAR-CHAT", typeof obs.sanitizedText === "string", `${msg}: sanitizedText must be a string`);
      failOracle("ORA-AVATAR-CHAT", !CONTROL_OR_BIDI_RE.test(obs.sanitizedText), `${msg}: control or BiDi chars survived sanitization`);
      failOracle("ORA-AVATAR-CHAT", !hasXssPayload(obs.sanitizedText), `${msg}: XSS payload survived sanitization`);
    }
    if (obs.forgedAchievement === true) {
      checked++;
      failOracle("ORA-AVATAR-CHAT", obs.accepted === false, `${msg}: forged achievement broadcast accepted`);
    }
    if (obs.partialTheme === true || obs.missingTheme === true) {
      checked++;
      failOracle(
        "ORA-AVATAR-CHAT",
        obs.fallbackUsed === true || obs.activeTheme === "default",
        `${msg}: missing/partial EventTheme failed to fall back to default`,
      );
    }
    if (obs.scaleClasses) {
      checked++;
      const { small, standard, large } = obs.scaleClasses;
      failOracle(
        "ORA-AVATAR-CHAT",
        isFiniteNonNeg(small) && small > 0 && isFiniteNonNeg(standard) && isFiniteNonNeg(large) && small < standard && standard < large,
        `${msg}: scale class values/ordering invalid`,
        obs.scaleClasses,
      );
    }
    failOracle("ORA-AVATAR-CHAT", checked > 0, `${msg}: empty observation`);
  },

  "ORA-FLOORPLAN-TOPO"(obs = {}, msg = "Opaque-box floorplan topology (01..05 PNGs) violated") {
    failOracle("ORA-FLOORPLAN-TOPO", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.movedNorth === true) {
      checked++;
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        typeof obs.screenYBefore === "number" &&
          Number.isFinite(obs.screenYBefore) &&
          typeof obs.screenYAfter === "number" &&
          Number.isFinite(obs.screenYAfter) &&
          obs.screenYAfter < obs.screenYBefore,
        `${msg}: moving North requires finite screenYBefore/After with screenYAfter < screenYBefore (${obs.screenYBefore} -> ${obs.screenYAfter})`,
      );
    }
    if (obs.arrivalText !== undefined) {
      checked++;
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        isNonEmptyString(obs.arrivalText),
        `${msg}: Reception arrivalText must be a non-empty string`,
      );
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        !/\b(back\s*room|warehouse|0,\s*0|pneumatic\s+tube|tube\s+system|pool\s+table)\b/i.test(obs.arrivalText),
        `${msg}: Reception arrival text leaked secret Backroom/Warehouse spoilers`,
      );
    }
    if (obs.backroom !== undefined) {
      checked++;
      const b = obs.backroom;
      failOracle("ORA-FLOORPLAN-TOPO", isPlainObject(b), `${msg}: backroom must be a non-null object`, b);
      for (const k of ["arcadeDoor", "pool", "chess", "fridge", "sink", "crtDesk"]) {
        failOracle("ORA-FLOORPLAN-TOPO", isPointObj(b[k]), `${msg}: backroom.${k} must be an object with finite x,y`, b);
      }
      failOracle("ORA-FLOORPLAN-TOPO", b.pool.x > b.arcadeDoor.x, `${msg}: Pool must be East of Arcade door`, b);
      failOracle("ORA-FLOORPLAN-TOPO", b.pool.y < b.chess.y, `${msg}: Pool must be North of Chess table`, b);
      failOracle("ORA-FLOORPLAN-TOPO", b.chessChairs === 2, `${msg}: Chess must have 2 chairs, got ${b.chessChairs}`, b);
      failOracle("ORA-FLOORPLAN-TOPO", b.arcadeDoor.x < b.fridge.x && b.fridge.x < b.sink.x, `${msg}: Fridge must sit West of SE Sink`, b);
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        b.fridge.y > b.chess.y && b.sink.y > b.chess.y,
        `${msg}: Fridge and SE Sink must sit South of Chess table`,
        b,
      );
      failOracle("ORA-FLOORPLAN-TOPO", b.crtDesk.x > b.pool.x && b.crtDesk.y < b.pool.y, `${msg}: CRT desk must be NE of Pool`, b);
      failOracle("ORA-FLOORPLAN-TOPO", b.swCornerEmpty === true, `${msg}: SW Backroom corner must remain blank/empty`, b);
    }
    if (obs.ovalPad !== undefined) {
      checked++;
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        isPlainObject(obs.ovalPad) &&
          isFinitePos(obs.ovalPad.width) &&
          isFinitePos(obs.ovalPad.height) &&
          obs.ovalPad.width > obs.ovalPad.height,
        `${msg}: (0,0) oval must have finite positive width > height`,
        obs.ovalPad,
      );
      if (obs.mapPillar !== undefined) {
        failOracle("ORA-FLOORPLAN-TOPO", isPointObj(obs.mapPillar) && isPointObj(obs.ovalPad), `${msg}: mapPillar and ovalPad must have finite x,y`);
        const dx = obs.mapPillar.x - obs.ovalPad.x;
        const dy = obs.mapPillar.y - obs.ovalPad.y;
        const maxDist = obs.maxPillarDistance ?? 400;
        failOracle(
          "ORA-FLOORPLAN-TOPO",
          isFinitePos(maxDist) && dx > 0 && dy > 0 && Math.hypot(dx, dy) <= maxDist,
          `${msg}: Map pillar must sit near South-East of (0,0) oval (dx=${dx}, dy=${dy}, max=${maxDist})`,
        );
        if (obs.circumambulate360 !== undefined) {
          failOracle("ORA-FLOORPLAN-TOPO", obs.circumambulate360 === true, `${msg}: Map pillar not 360-degree walkable`);
        }
      }
    }
    if (Array.isArray(obs.irisLabels)) {
      checked++;
      failOracle("ORA-FLOORPLAN-TOPO", obs.irisLabels.length > 0, `${msg}: irisLabels cannot be empty`);
      for (const lbl of obs.irisLabels) {
        failOracle(
          "ORA-FLOORPLAN-TOPO",
          typeof lbl === "string" && IRIS_LABEL_RE.test(lbl),
          `${msg}: Iris label '${lbl}' missing single space or trailing X. Y. dots`,
        );
      }
    }
    if (obs.wallClampCheck !== undefined) {
      checked++;
      const wc = obs.wallClampCheck;
      failOracle("ORA-FLOORPLAN-TOPO", isPlainObject(wc), `${msg}: wallClampCheck must be a non-null object`, wc);
      const finiteCoords =
        typeof wc.camXBefore === "number" &&
        Number.isFinite(wc.camXBefore) &&
        typeof wc.camXAfter === "number" &&
        Number.isFinite(wc.camXAfter) &&
        typeof wc.camYBefore === "number" &&
        Number.isFinite(wc.camYBefore) &&
        typeof wc.camYAfter === "number" &&
        Number.isFinite(wc.camYAfter);
      failOracle(
        "ORA-FLOORPLAN-TOPO",
        finiteCoords && wc.camXAfter === wc.camXBefore && wc.camYAfter === wc.camYBefore,
        `${msg}: camera failed to clamp with finite X/Y at exterior wall`,
        wc,
      );
    }
    if (obs.soccerGateCount !== undefined) {
      checked++;
      failOracle("ORA-FLOORPLAN-TOPO", obs.soccerGateCount === 3, `${msg}: expected exactly 3 soccer gates, got ${obs.soccerGateCount}`);
    }
    if (obs.lockedRoomEntered !== undefined) {
      checked++;
      failOracle("ORA-FLOORPLAN-TOPO", obs.lockedRoomEntered === false, `${msg}: LockedRoom entered`);
    }
    failOracle("ORA-FLOORPLAN-TOPO", checked > 0, `${msg}: empty observation`);
  },

  "ORA-PHYSICS-COLL"(obs = {}, msg = "Physics, collision, jump, chair/table, alcohol or soccer rule failed") {
    failOracle("ORA-PHYSICS-COLL", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.onTable !== undefined) {
      checked++;
      failOracle("ORA-PHYSICS-COLL", obs.onTable === false, `${msg}: avatar illegally stood/landed on table!`);
    }
    if (obs.lockedRoomEntered !== undefined) {
      checked++;
      failOracle("ORA-PHYSICS-COLL", obs.lockedRoomEntered === false, `${msg}: physics allowed entry into LockedRoom`);
    }
    if (obs.airCeilingImpulses !== undefined) {
      checked++;
      failOracle("ORA-PHYSICS-COLL", obs.airCeilingImpulses === 0, `${msg}: invisible air ceiling detected (${obs.airCeilingImpulses} impulses)`);
    }
    if (obs.ballZ !== undefined && obs.wallHeight !== undefined && obs.ballCrossed !== undefined) {
      checked++;
      failOracle(
        "ORA-PHYSICS-COLL",
        isFiniteNonNeg(obs.ballZ) &&
          isFiniteNonNeg(obs.wallHeight) &&
          typeof obs.wallRaised === "boolean" &&
          typeof obs.ballCrossed === "boolean",
        `${msg}: ballZ/wallHeight must be finite non-negative and wallRaised/ballCrossed must be boolean`,
      );
      const shouldCross = !obs.wallRaised || obs.ballZ > obs.wallHeight;
      failOracle(
        "ORA-PHYSICS-COLL",
        obs.ballCrossed === shouldCross,
        `${msg}: ballZ=${obs.ballZ} wallHeight=${obs.wallHeight} wallRaised=${obs.wallRaised} -> ballCrossed=${obs.ballCrossed}`,
      );
    }
    if (obs.chairMoveFallRate !== undefined) {
      checked++;
      failOracle(
        "ORA-PHYSICS-COLL",
        isFiniteNonNeg(obs.chairMoveFallRate) && obs.chairMoveFallRate >= 0.5 && obs.chairMoveFallRate <= 1.0,
        `${msg}: moving on chair fall rate ${obs.chairMoveFallRate} outside [0.5, 1.0]`,
      );
    }
    if (obs.heldKeysAfterBlur !== undefined) {
      checked++;
      failOracle(
        "ORA-PHYSICS-COLL",
        Array.isArray(obs.heldKeysAfterBlur) && obs.heldKeysAfterBlur.length === 0,
        `${msg}: heldKeysAfterBlur must be an empty array`,
      );
    }
    if (obs.conflictingAxesZero !== undefined) {
      checked++;
      failOracle("ORA-PHYSICS-COLL", obs.conflictingAxesZero === true, `${msg}: conflicting W+S/A+D failed to zero axis`);
    }
    failOracle("ORA-PHYSICS-COLL", checked > 0, `${msg}: empty observation`);
  },

  "ORA-BACKROOM-PROPS"(obs = {}, msg = "Backroom persistent props contract failed") {
    failOracle("ORA-BACKROOM-PROPS", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.poolScoreboardDom !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", obs.poolScoreboardDom === 0, `${msg}: Pool rendered forbidden scoreboard DOM`);
    }
    if (obs.poolLeaderboardRows !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", obs.poolLeaderboardRows === 0, `${msg}: Pool leaked leaderboard rows`);
    }
    if (Array.isArray(obs.poolBalls)) {
      checked++;
      const validBall = (b) =>
        b === null ||
        (isPlainObject(b) &&
          typeof b.x === "number" &&
          Number.isFinite(b.x) &&
          typeof b.y === "number" &&
          Number.isFinite(b.y) &&
          (b.z === undefined || (typeof b.z === "number" && Number.isFinite(b.z))));
      failOracle(
        "ORA-BACKROOM-PROPS",
        obs.poolBalls.length === 16 &&
          obs.poolBalls.every(validBall) &&
          obs.poolBalls.some((b) => b !== null),
        `${msg}: Pool must have 16 ball slots (non-array objects with finite x,y coords or null pocketed) with >= 1 non-null ball`,
      );
    }
    if (obs.flipTablePressed === true) {
      checked++;
      failOracle(
        "ORA-BACKROOM-PROPS",
        obs.flipped === true &&
          isValidFen(obs.chessFenBefore) &&
          isValidFen(obs.chessFenAfter) &&
          obs.chessFenAfter === obs.chessFenBefore,
        `${msg}: Flip Table failed or altered/invalid persistent chess FEN`,
      );
    }
    if (obs.illegalChessMove === true) {
      checked++;
      failOracle(
        "ORA-BACKROOM-PROPS",
        obs.illegalChessRejected === true &&
          isValidFen(obs.chessFenBefore) &&
          isValidFen(obs.chessFenAfter) &&
          obs.chessFenAfter === obs.chessFenBefore,
        `${msg}: illegal chess move was not rejected or FEN invalid/changed`,
      );
    }
    if (obs.fridgeItems !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", Array.isArray(obs.fridgeItems) && obs.fridgeItems.length === 0, `${msg}: Fridge must always be empty`);
    }
    if (obs.fridgePlugged !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", obs.fridgePlugged === true, `${msg}: Fridge must be plugged in`);
    }
    if (obs.crtPluggedIn !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", obs.crtPluggedIn === false, `${msg}: IBM CRT must remain unplugged`);
    }
    if (obs.crtPoweredOn !== undefined) {
      checked++;
      failOracle("ORA-BACKROOM-PROPS", obs.crtPoweredOn === false, `${msg}: unplugged IBM CRT turned on!`);
    }
    if (obs.keysDepressed !== undefined) {
      checked++;
      failOracle(
        "ORA-BACKROOM-PROPS",
        isNonNegSafeInt(obs.keysDepressed) && obs.keysDepressed >= 1,
        `${msg}: Model F/M keyboard keysDepressed must be integer >= 1`,
      );
    }
    failOracle("ORA-BACKROOM-PROPS", checked > 0, `${msg}: empty observation`);
  },

  "ORA-WAREHOUSE-TUBE"(obs = {}, msg = "Warehouse or pneumatic tube contract failed") {
    failOracle("ORA-WAREHOUSE-TUBE", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.uninitSingleAction === true) {
      checked++;
      failOracle("ORA-WAREHOUSE-TUBE", obs.singleActionInertOnUninit === true, `${msg}: single Action at uninit tube was not inert`);
    }
    if (obs.banner !== undefined) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        VALID_TUBE_BANNERS.has(obs.banner),
        `${msg}: tube banner '${obs.banner}' must be exact uppercase INITIALIZED|REGISTERED|WELCOME`,
      );
    }
    if (Array.isArray(obs.bannerSequence)) {
      checked++;
      failOracle("ORA-WAREHOUSE-TUBE", obs.bannerSequence.length > 0, `${msg}: bannerSequence cannot be empty`);
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        obs.bannerSequence.every((b) => VALID_TUBE_BANNERS.has(b)),
        `${msg}: bannerSequence contains invalid banner entry`,
        obs.bannerSequence,
      );
      failOracle("ORA-WAREHOUSE-TUBE", obs.bannerSequence[0] === "INITIALIZED", `${msg}: first open must emit INITIALIZED`);
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        obs.bannerSequence.filter((b) => b === "INITIALIZED").length === 1,
        `${msg}: INITIALIZED emitted more than once`,
      );
    }
    if (obs.mapAtOrigin !== undefined) {
      checked++;
      const map = obs.mapAtOrigin;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        map?.heading === "MAP  /  0,0" && map.x === "0" && map.y === "0",
        `${msg}: Warehouse map must open at (0,0) with a map heading`,
      );
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        map?.searchVisible === true && map.canvasVisible === true,
        `${msg}: Warehouse map search and canvas must be visible`,
      );
    }
    if (obs.irisLabel !== undefined) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        typeof obs.irisLabel === "string" && IRIS_LABEL_RE.test(obs.irisLabel),
        `${msg}: Iris label '${obs.irisLabel}' must use X. Y. dots`,
      );
    }
    if (obs.negativeOrMissingCoord === true) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        typeof obs.responseText === "string" && /not found/i.test(obs.responseText),
        `${msg}: missing/negative coord did not show Not found`,
      );
    }
    if (obs.repeatGreatDistance === true) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        typeof obs.responseText === "string" && /alrighty/i.test(obs.responseText),
        `${msg}: repeat >100 coord did not respond alrighty`,
      );
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        obs.greatDistanceWarnCount === 1,
        `${msg}: great distance must warn exactly once (got ${obs.greatDistanceWarnCount})`,
      );
    }
    if (obs.largeAvatarInTube === true) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        obs.largeAvatarSmooshed === true && obs.postExitScaleMatches === true,
        `${msg}: large avatar failed smoosh/restore contract`,
      );
    }
    if (obs.returningToUnvisitedWalkin === true) {
      checked++;
      failOracle("ORA-WAREHOUSE-TUBE", obs.returnAllowed === false, `${msg}: Iris allowed return to unvisited walk-in`);
    }
    if (obs.autopilotCancelled !== undefined) {
      checked++;
      failOracle("ORA-WAREHOUSE-TUBE", obs.autopilotCancelled === true, `${msg}: Go autopilot did not cancel on steer/jiggle`);
    }
    if (obs.viewportEntities !== undefined) {
      checked++;
      failOracle(
        "ORA-WAREHOUSE-TUBE",
        isFiniteNonNeg(obs.viewportEntities) && obs.viewportEntities <= 500,
        `${msg}: warehouse failed O(1) viewport bound (${obs.viewportEntities})`,
      );
    }
    failOracle("ORA-WAREHOUSE-TUBE", checked > 0, `${msg}: empty observation`);
  },

  "ORA-ATMOS-AUDIO"(obs = {}, msg = "Atmosphere, skylights or spatial audio contract failed") {
    failOracle("ORA-ATMOS-AUDIO", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.skylightCount !== undefined) {
      checked++;
      failOracle("ORA-ATMOS-AUDIO", obs.skylightCount === 3, `${msg}: expected 3 ceiling skylights, got ${obs.skylightCount}`);
    }
    if (obs.reducedMotion === true && obs.lightning === true) {
      checked++;
      failOracle("ORA-ATMOS-AUDIO", obs.flashLuminanceDelta === 0, `${msg}: lightning flashed under prefers-reduced-motion`);
    }
    if (obs.gainDirect !== undefined && obs.gainAttenuated !== undefined) {
      checked++;
      failOracle(
        "ORA-ATMOS-AUDIO",
        isFiniteNonNeg(obs.gainDirect) && isFiniteNonNeg(obs.gainAttenuated) && obs.gainAttenuated < obs.gainDirect,
        `${msg}: obstacle/distance failed to attenuate audio (${obs.gainAttenuated} >= ${obs.gainDirect})`,
      );
    }
    if (obs.muted === true && obs.gainMuted !== undefined) {
      checked++;
      failOracle("ORA-ATMOS-AUDIO", obs.gainMuted === 0, `${msg}: muted audio produced non-zero gain ${obs.gainMuted}`);
    }
    if (obs.neCrushedOccupant !== undefined) {
      checked++;
      failOracle("ORA-ATMOS-AUDIO", obs.neCrushedOccupant === false, `${msg}: NE pull-down gate crushed occupant`);
    }
    failOracle("ORA-ATMOS-AUDIO", checked > 0, `${msg}: empty observation`);
  },

  "ORA-OFFLINE-SYNC"(obs = {}, msg = "Offline continuity or reconnect reconciliation failed") {
    failOracle("ORA-OFFLINE-SYNC", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.disconnectedPeers === true) {
      checked++;
      failOracle(
        "ORA-OFFLINE-SYNC",
        obs.peersFrozen === true && obs.peersGreyscale === true,
        `${msg}: offline peers must freeze and render greyscale`,
        obs,
      );
    }
    if (obs.hideOfflineActive === true) {
      checked++;
      failOracle("ORA-OFFLINE-SYNC", obs.visibleOfflinePeers === 0, `${msg}: Hide Offline filter left ${obs.visibleOfflinePeers} peers visible`);
    }
    if (obs.offlineTubeAttempt === true) {
      checked++;
      failOracle(
        "ORA-OFFLINE-SYNC",
        typeof obs.tubeBanner === "string" && /maintenance/i.test(obs.tubeBanner) && obs.teleported === false,
        `${msg}: offline tube must stay in Maintenance Mode with teleported=false`,
        obs,
      );
    }
    if (obs.offlinePlayBadge !== undefined) {
      checked++;
      failOracle(
        "ORA-OFFLINE-SYNC",
        typeof obs.offlinePlayBadge === "string" &&
          obs.offlinePlayBadge.includes("*") &&
          obs.offlinePlayBadge.replace(/[\u200b-\u200f\u2060\ufeff\u00ad]/g, "").replace(/\*/g, "").trim().length > 0,
        `${msg}: offline play badge must include title and '*' marker (got '${obs.offlinePlayBadge}')`,
      );
    }
    if (obs.gateClosedWhileOffline === true || obs.illegalOfflinePath === true) {
      checked++;
      failOracle("ORA-OFFLINE-SYNC", obs.reconcileStatus === "conflict", `${msg}: expected conflict on invalid offline path, got ${obs.reconcileStatus}`);
      failOracle(
        "ORA-OFFLINE-SYNC",
        isNonEmptyString(obs.resetPromptText) && /(?:go back|return)\s+online/i.test(obs.resetPromptText),
        `${msg}: missing Go back online reset prompt ('${obs.resetPromptText}')`,
      );
    }
    if (obs.clearWithUnsynced === true) {
      checked++;
      failOracle("ORA-OFFLINE-SYNC", obs.clearUnsyncedWarned === true, `${msg}: clearing unsynced cache did not warn user`);
    }
    failOracle("ORA-OFFLINE-SYNC", checked > 0, `${msg}: empty observation`);
  },

  "ORA-A11Y-MOBILE"(obs = {}, msg = "Multi-device responsiveness or accessibility contract failed") {
    failOracle("ORA-A11Y-MOBILE", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.scrollWidth !== undefined && obs.innerWidth !== undefined) {
      checked++;
      failOracle(
        "ORA-A11Y-MOBILE",
        isFiniteNonNeg(obs.scrollWidth) &&
          isFinitePos(obs.innerWidth) &&
          obs.scrollWidth <= obs.innerWidth,
        `${msg}: invalid or overflowing scrollWidth=${obs.scrollWidth} innerWidth=${obs.innerWidth}`,
      );
    }
    for (const flag of ["controlsVisible", "focusRestored", "blurReleasedKeys", "ariaLabeled", "reducedMotionStatic"]) {
      if (obs[flag] !== undefined) {
        checked++;
        failOracle("ORA-A11Y-MOBILE", obs[flag] === true, `${msg}: expected ${flag}=true`);
      }
    }
    if (obs.landmarksCount !== undefined) {
      checked++;
      failOracle(
        "ORA-A11Y-MOBILE",
        isNonNegSafeInt(obs.landmarksCount) && obs.landmarksCount > 0,
        `${msg}: accessible landmark count must be integer > 0`,
      );
    }
    failOracle("ORA-A11Y-MOBILE", checked > 0, `${msg}: empty observation`);
  },

  "ORA-LIVE-DEPLOY"(obs = {}, msg = "Live deployed Workers smoke check failed") {
    failOracle("ORA-LIVE-DEPLOY", obs && typeof obs === "object", `${msg}: observation object required`);
    let checked = 0;
    if (obs.versionStatus !== undefined) {
      checked++;
      failOracle("ORA-LIVE-DEPLOY", obs.versionStatus === 200, `${msg}: /version HTTP ${obs.versionStatus}`);
      failOracle(
        "ORA-LIVE-DEPLOY",
        obs.versionJson !== undefined && isNonEmptyString(obs.versionJson?.version),
        `${msg}: missing non-empty versionJson.version string`,
        obs.versionJson,
      );
    }
    if (obs.pageStatus !== undefined) {
      checked++;
      failOracle("ORA-LIVE-DEPLOY", obs.pageStatus === 200, `${msg}: live page HTTP ${obs.pageStatus}`);
    }
    if (obs.assetErrors !== undefined) {
      checked++;
      failOracle(
        "ORA-LIVE-DEPLOY",
        Array.isArray(obs.assetErrors) && obs.assetErrors.length === 0,
        `${msg}: live page asset errors: ${JSON.stringify(obs.assetErrors)}`,
      );
    }
    if (obs.wsRoundtripOk !== undefined) {
      checked++;
      failOracle("ORA-LIVE-DEPLOY", obs.wsRoundtripOk === true, `${msg}: live WS roundtrip failed`);
    }
    failOracle("ORA-LIVE-DEPLOY", checked > 0, `${msg}: empty observation`);
  },
});

export function assertOracle(oracleId, observation, message) {
  if (!KNOWN_ORACLE_SET.has(oracleId)) {
    throw new OracleAssertionError(oracleId, `Unknown oracle ID '${oracleId}'`);
  }
  const validator = ORACLE_VALIDATORS[oracleId];
  validator(observation, message);
}

export function validateCaseSpec(spec) {
  if (!spec || typeof spec !== "object") {
    throw new Error("defineSuperCase: spec object is required");
  }
  if (!spec.id || typeof spec.id !== "string") {
    throw new Error("defineSuperCase: string 'id' is required");
  }
  if (!spec.feature || !VALID_SPEC_FEATURES.has(spec.feature)) {
    throw new Error(`defineSuperCase(${spec.id}): invalid or unknown feature '${spec.feature}'`);
  }
  if (![1, 2, 3, 4, "live-smoke"].includes(spec.tier)) {
    throw new Error(`defineSuperCase(${spec.id}): invalid tier '${spec.tier}'`);
  }
  if (!["m1", "m2", "m3", "m4", "m5"].includes(spec.milestone)) {
    throw new Error(`defineSuperCase(${spec.id}): invalid milestone '${spec.milestone}'`);
  }
  const oracles = Array.isArray(spec.oracle) ? spec.oracle : [spec.oracle];
  if (oracles.length === 0 || oracles.some((o) => !KNOWN_ORACLE_SET.has(o))) {
    throw new Error(`defineSuperCase(${spec.id}): invalid oracle(s) '${JSON.stringify(spec.oracle)}'`);
  }
  const edgeCases = Array.isArray(spec.edgeCases) ? spec.edgeCases : [];
  for (const ec of edgeCases) {
    if (!EDGE_CASE_INVENTORY.includes(ec)) {
      throw new Error(`defineSuperCase(${spec.id}): unknown edgeCase '${ec}'`);
    }
  }
  return {
    id: spec.id,
    feature: spec.feature,
    tier: spec.tier,
    milestone: spec.milestone,
    oracles,
    edgeCases,
    pbtId: spec.pbtId ?? null,
    mbtId: spec.mbtId ?? null,
    stack: spec.stack ?? "id-explorer",
    title: spec.title ?? spec.id,
  };
}

export function matchesActiveFilter(meta, env = process.env) {
  const milestones = normalizeMilestones(env.SUPER_E2E_MILESTONE ?? "all");
  const tiers = normalizeTiers(env.SUPER_E2E_TIER ?? "all");
  const filter = String(env.SUPER_E2E_FILTER ?? "").trim().toLowerCase();

  if (!milestones.includes(meta.milestone)) return false;
  if (!tiers.includes(meta.tier)) return false;
  if (filter) {
    const haystack = `${meta.id} ${meta.feature} ${meta.title} ${meta.oracles.join(" ")}`.toLowerCase();
    if (!haystack.includes(filter)) return false;
  }
  return true;
}

function createTrackingAssert(onAssert) {
  return new Proxy(nodeAssert, {
    get(target, prop, receiver) {
      const val = Reflect.get(target, prop, receiver);
      if (typeof val === "function") {
        return (...args) => {
          onAssert();
          return val.apply(target, args);
        };
      }
      return val;
    },
    apply(target, thisArg, args) {
      onAssert();
      return Reflect.apply(target, thisArg, args);
    },
  });
}

export function defineSuperCase(spec, fn) {
  if (typeof fn !== "function") {
    throw new Error(`defineSuperCase(${spec?.id}): test callback function required`);
  }
  const meta = validateCaseSpec(spec);

  // Discovery mode: record metadata only without registering node:test cases.
  const collector = globalThis[COLLECTOR_SYMBOL];
  if (collector && Array.isArray(collector.cases)) {
    collector.cases.push({ ...meta, file: collector.currentFile || null });
    return meta;
  }

  // Filter BEFORE registering with node:test so inactive milestones are never skipped/faked.
  if (!matchesActiveFilter(meta, process.env)) {
    return meta;
  }

  const label = `${meta.id} [${meta.milestone}|T${meta.tier}|${meta.feature}] (${meta.oracles.join(",")})`;
  nodeTest(label, async (t) => {
    let assertions = 0;
    const recordAssertion = () => {
      assertions += 1;
    };
    const trackedAssert = createTrackingAssert(recordAssertion);
    const ctx = {
      t,
      meta,
      assert: trackedAssert,
      recordAssertion,
      assertOracle(oracleId, observation, message) {
        if (!meta.oracles.includes(oracleId) || !KNOWN_ORACLE_SET.has(oracleId)) {
          throw new OracleAssertionError(oracleId, `Undeclared or unknown oracle '${oracleId}'`);
        }
        assertOracle(oracleId, observation, message);
        recordAssertion();
      },
      getAssertionCount() {
        return assertions;
      },
    };
    await fn(ctx);
    if (assertions === 0) {
      throw new OracleAssertionError(
        meta.oracles[0],
        `Vacuous test blocked: '${meta.id}' completed with 0 assertions`,
      );
    }
  });

  return meta;
}

export function registerSuperCases(entries) {
  const registered = [];
  for (const [spec, fn] of entries) {
    registered.push(defineSuperCase(spec, fn));
  }
  return registered;
}

export function onSuiteCleanup(fn) {
  if (typeof fn !== "function") {
    throw new Error("onSuiteCleanup: cleanup callback function required");
  }
  const collector = globalThis[COLLECTOR_SYMBOL];
  if (collector && Array.isArray(collector.cases)) {
    return false;
  }
  nodeAfter(fn);
  return true;
}

const REGEX_BEFORE_KEYWORDS = new Set([
  "return",
  "throw",
  "case",
  "delete",
  "void",
  "typeof",
  "yield",
  "await",
  "in",
  "of",
  "instanceof",
  "new",
  "else",
  "do",
  "export",
  "default",
]);
const EXPR_BRACE_KEYWORDS = new Set([
  "return",
  "throw",
  "case",
  "delete",
  "void",
  "typeof",
  "yield",
  "await",
  "in",
  "of",
  "instanceof",
  "new",
  "default",
]);
const CONTROL_PAREN_KEYWORDS = new Set(["if", "while", "for", "with", "switch", "catch"]);

function stripJsCommentsAndRegex(sourceText) {
  let out = "";
  let outNoStrings = "";
  let i = 0;
  let canStartRegex = true;
  let prevIdent = "";
  let prevTokenWasDot = false;
  let prevTokenWasArrow = false;
  let prevTokenEndsExpr = false;
  let prevTokenAllowsExprBrace = false;
  let pendingAsyncExpr = false;
  let sawNewline = false;
  let bracketDepth = 0;
  const parenStack = [];
  const braceStack = [];
  const exprBodyHeaderStack = [];

  function pruneExprHeaders() {
    while (exprBodyHeaderStack.length > 0) {
      const top = exprBodyHeaderStack[exprBodyHeaderStack.length - 1];
      if (
        braceStack.length < top.braceDepth ||
        parenStack.length < top.parenDepth ||
        bracketDepth < top.bracketDepth
      ) {
        exprBodyHeaderStack.pop();
      } else {
        break;
      }
    }
  }

  function emitBoth(text) {
    out += text;
    outNoStrings += text;
  }

  function emitStringChar(c) {
    out += c;
    outNoStrings += c === "\n" || c === "\r" ? c : " ";
  }

  function consumeTemplateBody() {
    while (i < sourceText.length) {
      const tc = sourceText[i];
      if (tc === "\\" && i + 1 < sourceText.length) {
        emitStringChar(tc);
        emitStringChar(sourceText[i + 1]);
        i += 2;
        continue;
      }
      if (tc === "$" && sourceText[i + 1] === "{") {
        emitBoth("${");
        i += 2;
        braceStack.push("tmpl");
        canStartRegex = true;
        prevIdent = "";
        prevTokenWasDot = false;
        prevTokenWasArrow = false;
        prevTokenEndsExpr = false;
        prevTokenAllowsExprBrace = true;
        pendingAsyncExpr = false;
        sawNewline = false;
        return;
      }
      if (tc === "`") {
        emitBoth("`");
        i += 1;
        canStartRegex = false;
        prevIdent = "";
        prevTokenWasDot = false;
        prevTokenWasArrow = false;
        prevTokenEndsExpr = true;
        prevTokenAllowsExprBrace = false;
        pendingAsyncExpr = false;
        sawNewline = false;
        return;
      }
      emitStringChar(tc);
      i += 1;
    }
  }

  while (i < sourceText.length) {
    const ch = sourceText[i];
    const next = sourceText[i + 1];

    // Comments
    if (ch === "/" && next === "/") {
      emitBoth("  ");
      i += 2;
      while (i < sourceText.length && sourceText[i] !== "\n" && sourceText[i] !== "\r") {
        emitBoth(" ");
        i += 1;
      }
      continue;
    }
    if (ch === "/" && next === "*") {
      emitBoth("  ");
      i += 2;
      while (i < sourceText.length && !(sourceText[i] === "*" && sourceText[i + 1] === "/")) {
        const cc = sourceText[i];
        emitBoth(cc === "\n" || cc === "\r" ? cc : " ");
        if (cc === "\n" || cc === "\r") sawNewline = true;
        i += 1;
      }
      if (i < sourceText.length) {
        emitBoth("  ");
        i += 2;
      }
      continue;
    }

    // Regex literal (never spans raw unescaped \n or \r)
    if (ch === "/" && canStartRegex) {
      let j = i + 1;
      let inClass = false;
      let closed = false;
      while (j < sourceText.length) {
        const rc = sourceText[j];
        if (rc === "\n" || rc === "\r") break;
        if (rc === "\\") {
          if (j + 1 >= sourceText.length || sourceText[j + 1] === "\n" || sourceText[j + 1] === "\r") break;
          j += 2;
          continue;
        }
        if (rc === "[") {
          inClass = true;
          j += 1;
          continue;
        }
        if (rc === "]") {
          inClass = false;
          j += 1;
          continue;
        }
        if (rc === "/" && !inClass) {
          j += 1;
          while (j < sourceText.length && /[a-zA-Z]/.test(sourceText[j])) j += 1;
          closed = true;
          break;
        }
        j += 1;
      }
      if (closed) {
        emitBoth(" ".repeat(j - i));
        i = j;
        canStartRegex = false;
        prevIdent = "";
        prevTokenWasDot = false;
        prevTokenWasArrow = false;
        prevTokenEndsExpr = true;
        prevTokenAllowsExprBrace = false;
        pendingAsyncExpr = false;
        sawNewline = false;
        continue;
      }
      emitBoth("/");
      i += 1;
      canStartRegex = true;
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = true;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }

    // String literals (keep quotes, blank body in outNoStrings)
    if (ch === "'" || ch === '"') {
      const quote = ch;
      emitBoth(ch);
      i += 1;
      while (i < sourceText.length) {
        const sc = sourceText[i];
        if (sc === "\\" && i + 1 < sourceText.length) {
          emitStringChar(sc);
          emitStringChar(sourceText[i + 1]);
          i += 2;
          continue;
        }
        if (sc === quote) {
          emitBoth(sc);
          i += 1;
          break;
        }
        emitStringChar(sc);
        i += 1;
      }
      canStartRegex = false;
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = true;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }

    // Template literals (track ${ ... } nesting, keep expressions unblanked)
    if (ch === "`") {
      emitBoth("`");
      i += 1;
      consumeTemplateBody();
      continue;
    }

    // Braces (unified stack: "tmpl", "expr", "block")
    if (ch === "{") {
      const topHeader = exprBodyHeaderStack[exprBodyHeaderStack.length - 1];
      const matchesExprFnClass =
        topHeader !== undefined &&
        topHeader.parenDepth === parenStack.length &&
        topHeader.braceDepth === braceStack.length &&
        topHeader.bracketDepth === bracketDepth;
      if (matchesExprFnClass) {
        exprBodyHeaderStack.pop();
      }
      const kind = matchesExprFnClass || (prevTokenAllowsExprBrace && !prevTokenWasArrow) ? "expr" : "block";
      braceStack.push(kind);
      emitBoth("{");
      i += 1;
      canStartRegex = true;
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }
    if (ch === "}") {
      const kind = braceStack.pop();
      pruneExprHeaders();
      emitBoth("}");
      i += 1;
      if (kind === "tmpl") {
        consumeTemplateBody();
        continue;
      }
      if (kind === "expr") {
        canStartRegex = false;
        prevTokenEndsExpr = true;
      } else {
        canStartRegex = true;
        prevTokenEndsExpr = false;
      }
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }

    if (/\s/.test(ch)) {
      emitBoth(ch);
      if (ch === "\n" || ch === "\r") sawNewline = true;
      i += 1;
      continue;
    }

    if (/[A-Za-z_$]/.test(ch)) {
      let id = ch;
      i += 1;
      while (i < sourceText.length && /[\w$]/.test(sourceText[i])) {
        id += sourceText[i];
        i += 1;
      }
      emitBoth(id);
      if (prevTokenWasDot) {
        prevIdent = "";
        canStartRegex = false;
        prevTokenEndsExpr = true;
        prevTokenAllowsExprBrace = false;
        pendingAsyncExpr = false;
      } else {
        const startsExpr = prevTokenAllowsExprBrace || prevTokenWasArrow;
        if (
          (id === "function" && (startsExpr || (pendingAsyncExpr && !sawNewline))) ||
          (id === "class" && startsExpr)
        ) {
          exprBodyHeaderStack.push({
            parenDepth: parenStack.length,
            braceDepth: braceStack.length,
            bracketDepth,
          });
        }
        pendingAsyncExpr = id === "async" && startsExpr;
        prevIdent = id;
        canStartRegex = REGEX_BEFORE_KEYWORDS.has(id);
        prevTokenEndsExpr = !REGEX_BEFORE_KEYWORDS.has(id);
        prevTokenAllowsExprBrace = EXPR_BRACE_KEYWORDS.has(id);
      }
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      sawNewline = false;
      continue;
    }

    if (/[0-9]/.test(ch)) {
      let num = ch;
      i += 1;
      while (i < sourceText.length && /[\w.]/.test(sourceText[i])) {
        num += sourceText[i];
        i += 1;
      }
      emitBoth(num);
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      canStartRegex = false;
      prevTokenEndsExpr = true;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }

    // Multi-char operators before single-char fallbacks
    if ((ch === "+" && next === "+") || (ch === "-" && next === "-")) {
      emitBoth(ch + next);
      i += 2;
      if (prevTokenEndsExpr && !sawNewline) {
        canStartRegex = false;
        prevTokenEndsExpr = true;
      } else {
        canStartRegex = true;
        prevTokenEndsExpr = false;
      }
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }
    if (ch === "=" && next === ">") {
      emitBoth("=>");
      i += 2;
      canStartRegex = true;
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = true;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }
    if (ch === "?" && next === "." && !(sourceText[i + 2] >= "0" && sourceText[i + 2] <= "9")) {
      emitBoth("?.");
      i += 2;
      canStartRegex = false;
      prevIdent = "";
      prevTokenWasDot = true;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }
    if (ch === "." && next === "." && sourceText[i + 2] === ".") {
      emitBoth("...");
      i += 3;
      canStartRegex = true;
      prevIdent = "";
      prevTokenWasDot = false;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = true;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }
    if (ch === "." && !(next >= "0" && next <= "9")) {
      emitBoth(".");
      i += 1;
      canStartRegex = false;
      prevIdent = "";
      prevTokenWasDot = true;
      prevTokenWasArrow = false;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = false;
      pendingAsyncExpr = false;
      sawNewline = false;
      continue;
    }

    emitBoth(ch);
    if (ch === "(") {
      parenStack.push(CONTROL_PAREN_KEYWORDS.has(prevIdent));
      canStartRegex = true;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = true;
    } else if (ch === ")") {
      const isControl = parenStack.length > 0 ? parenStack.pop() : false;
      pruneExprHeaders();
      canStartRegex = isControl;
      prevTokenEndsExpr = !isControl;
      prevTokenAllowsExprBrace = false;
    } else if (ch === "]") {
      if (bracketDepth > 0) bracketDepth -= 1;
      pruneExprHeaders();
      canStartRegex = false;
      prevTokenEndsExpr = true;
      prevTokenAllowsExprBrace = false;
    } else if (ch === ";") {
      canStartRegex = true;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = false;
    } else if (",=:![&|?~^+-*%<>/".includes(ch)) {
      if (ch === "[") bracketDepth += 1;
      canStartRegex = true;
      prevTokenEndsExpr = false;
      prevTokenAllowsExprBrace = true;
    }
    prevIdent = "";
    prevTokenWasDot = false;
    prevTokenWasArrow = false;
    pendingAsyncExpr = false;
    sawNewline = false;
    i += 1;
  }
  return { code: out, codeNoStrings: outNoStrings };
}

const FORBIDDEN_MOD_RE = /^(?:node:)?(?:http|https|http2|net|tls|dgram|child_process|module)$/;
const FALSY_OPTION_VALUES = new Set(["false", "undefined", "null", "0"]);

function lineAt(text, idx) {
  return text.slice(0, idx).split("\n").length;
}

function escapeRegExp(str) {
  return str.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function isOutsideString(code, codeNoStrings, idx) {
  return idx >= 0 && idx < code.length && code[idx] === codeNoStrings[idx];
}

function readBalanced(text, openIdx, openChar, closeChar) {
  let depth = 0;
  let inQuote = null;
  for (let i = openIdx; i < text.length; i++) {
    const c = text[i];
    if (inQuote) {
      if (c === "\\" && i + 1 < text.length) {
        i += 1;
        continue;
      }
      if (c === inQuote) inQuote = null;
      continue;
    }
    if (c === "'" || c === '"' || c === "`") {
      inQuote = c;
      continue;
    }
    if (c === openChar) depth += 1;
    else if (c === closeChar) {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function decodeJsStringEscapes(raw) {
  let out = "";
  for (let i = 0; i < raw.length; i++) {
    const c = raw[i];
    if (c !== "\\") {
      out += c;
      continue;
    }
    if (i + 1 >= raw.length) return null;
    const n = raw[i + 1];
    if (n === "\n") {
      i += 1;
      continue;
    }
    if (n === "\r") {
      i += raw[i + 2] === "\n" ? 2 : 1;
      continue;
    }
    if (n === "x") {
      const hex = raw.slice(i + 2, i + 4);
      if (!/^[0-9a-fA-F]{2}$/.test(hex)) return null;
      out += String.fromCharCode(Number.parseInt(hex, 16));
      i += 3;
      continue;
    }
    if (n === "u") {
      if (raw[i + 2] === "{") {
        const close = raw.indexOf("}", i + 3);
        if (close < 0) return null;
        const hex = raw.slice(i + 3, close);
        if (!/^[0-9a-fA-F]+$/.test(hex)) return null;
        const cp = Number.parseInt(hex, 16);
        if (cp > 0x10ffff) return null;
        out += String.fromCodePoint(cp);
        i = close;
        continue;
      }
      const hex = raw.slice(i + 2, i + 6);
      if (!/^[0-9a-fA-F]{4}$/.test(hex)) return null;
      out += String.fromCharCode(Number.parseInt(hex, 16));
      i += 5;
      continue;
    }
    if (n === "0") {
      if (raw[i + 2] >= "0" && raw[i + 2] <= "9") return null;
      out += "\0";
      i += 1;
      continue;
    }
    switch (n) {
      case "n":
        out += "\n";
        break;
      case "r":
        out += "\r";
        break;
      case "t":
        out += "\t";
        break;
      case "b":
        out += "\b";
        break;
      case "f":
        out += "\f";
        break;
      case "v":
        out += "\v";
        break;
      case "\\":
      case "'":
      case '"':
      case "`":
        out += n;
        break;
      default:
        out += n;
        break;
    }
    i += 1;
  }
  return out;
}

function unwrapOuterParens(expr) {
  let s = expr.trim();
  while (s.startsWith("(") && readBalanced(s, 0, "(", ")") === s.length - 1) {
    s = s.slice(1, -1).trim();
  }
  return s;
}

function splitTopLevelChar(expr, sepChar) {
  const parts = [];
  let start = 0;
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inQuote = null;
  for (let i = 0; i < expr.length; i++) {
    const c = expr[i];
    if (inQuote) {
      if (c === "\\" && i + 1 < expr.length) {
        i += 1;
        continue;
      }
      if (c === inQuote) inQuote = null;
      continue;
    }
    if (c === "'" || c === '"' || c === "`") {
      inQuote = c;
      continue;
    }
    if (c === "(") depthParen += 1;
    else if (c === ")") depthParen -= 1;
    else if (c === "[") depthBracket += 1;
    else if (c === "]") depthBracket -= 1;
    else if (c === "{") depthBrace += 1;
    else if (c === "}") depthBrace -= 1;
    else if (c === sepChar && depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
      parts.push(expr.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(expr.slice(start));
  return parts;
}

function evalStringConcat(expr, depth = 0) {
  if (depth > 16) return null;
  const trimmed = unwrapOuterParens(expr);
  if (!trimmed) return null;
  const parts = splitTopLevelChar(trimmed, "+");
  if (parts.length > 1) {
    let acc = "";
    for (const part of parts) {
      const val = evalStringConcat(part, depth + 1);
      if (val === null) return null;
      acc += val;
    }
    return acc;
  }
  const quote = trimmed[0];
  if ((quote !== "'" && quote !== '"' && quote !== "`") || trimmed.length < 2 || trimmed[trimmed.length - 1] !== quote) {
    return null;
  }
  let inner = "";
  for (let i = 1; i < trimmed.length - 1; i++) {
    const c = trimmed[i];
    if (c === "\\" && i + 1 < trimmed.length - 1) {
      inner += c + trimmed[i + 1];
      i += 1;
      continue;
    }
    if (c === quote) return null;
    if (quote === "`" && c === "$" && trimmed[i + 1] === "{") return null;
    inner += c;
  }
  return decodeJsStringEscapes(inner);
}

function evalConstNumber(expr, depth = 0) {
  if (typeof expr !== "string" || depth > 24 || expr.length > 128) return null;
  const src = expr.trim();
  if (!src) return null;
  let pos = 0;

  function skipWs() {
    while (pos < src.length && /\s/.test(src[pos])) pos += 1;
  }

  function parsePrimary(d) {
    if (d > 24) return null;
    skipWs();
    if (src[pos] === "(") {
      pos += 1;
      const v = parseAdd(d + 1);
      skipWs();
      if (v === null || src[pos] !== ")") return null;
      pos += 1;
      return v;
    }
    const rest = src.slice(pos);
    const hexMatch = /^0[xX][0-9a-fA-F_]+n?(?!\w)/.exec(rest);
    if (hexMatch) {
      pos += hexMatch[0].length;
      const digits = hexMatch[0].slice(2).replaceAll("_", "").replace(/n$/, "");
      const v = Number.parseInt(digits, 16);
      return Number.isFinite(v) ? v : null;
    }
    const binMatch = /^0[bB][01_]+n?(?!\w)/.exec(rest);
    if (binMatch) {
      pos += binMatch[0].length;
      const digits = binMatch[0].slice(2).replaceAll("_", "").replace(/n$/, "");
      const v = Number.parseInt(digits, 2);
      return Number.isFinite(v) ? v : null;
    }
    const octMatch = /^0[oO][0-7_]+n?(?!\w)/.exec(rest);
    if (octMatch) {
      pos += octMatch[0].length;
      const digits = octMatch[0].slice(2).replaceAll("_", "").replace(/n$/, "");
      const v = Number.parseInt(digits, 8);
      return Number.isFinite(v) ? v : null;
    }
    const bigIntDecMatch = /^\d[\d_]*n(?!\w)/.exec(rest);
    if (bigIntDecMatch) {
      pos += bigIntDecMatch[0].length;
      const v = Number(bigIntDecMatch[0].slice(0, -1).replaceAll("_", ""));
      return Number.isFinite(v) ? v : null;
    }
    const numMatch = /^(?:\d[\d_]*(?:\.[\d_]*)?|\.[\d_]+)(?:[eE][+-]?\d[\d_]*)?/.exec(rest);
    if (numMatch) {
      pos += numMatch[0].length;
      const v = Number(numMatch[0].replaceAll("_", ""));
      return Number.isFinite(v) ? v : null;
    }
    return null;
  }

  function parseUnary(d) {
    if (d > 24) return null;
    skipWs();
    if (src[pos] === "+") {
      pos += 1;
      return parseUnary(d + 1);
    }
    if (src[pos] === "-") {
      pos += 1;
      const v = parseUnary(d + 1);
      return v === null ? null : -v;
    }
    return parsePrimary(d + 1);
  }

  function parseMul(d) {
    if (d > 24) return null;
    let left = parseUnary(d + 1);
    if (left === null) return null;
    while (true) {
      skipWs();
      const op = src[pos];
      if (op !== "*" && op !== "/") break;
      pos += 1;
      const right = parseUnary(d + 1);
      if (right === null) return null;
      left = op === "*" ? left * right : right === 0 ? Number.NaN : left / right;
      if (!Number.isFinite(left)) return null;
    }
    return left;
  }

  function parseAdd(d) {
    if (d > 24) return null;
    let left = parseMul(d + 1);
    if (left === null) return null;
    while (true) {
      skipWs();
      const op = src[pos];
      if (op !== "+" && op !== "-") break;
      pos += 1;
      const right = parseMul(d + 1);
      if (right === null) return null;
      left = op === "+" ? left + right : left - right;
      if (!Number.isFinite(left)) return null;
    }
    return left;
  }

  const val = parseAdd(depth);
  skipWs();
  if (val === null || pos !== src.length || !Number.isFinite(val)) return null;
  return val;
}

function collectSkipOptionViolations(code, codeNoStrings, filePath, violations) {
  const keyRe = /(?:^|[\s,{])(?:(["'])((?:\\.|(?!\1)[^\\\r\n])+)\1|(skip|todo|only))\s*:\s*/g;
  for (const m of code.matchAll(keyRe)) {
    const matchStart = m.index ?? 0;
    const keyName = m[1] ? decodeJsStringEscapes(m[2]) : m[3];
    if (keyName !== "skip" && keyName !== "todo" && keyName !== "only") continue;
    const keyOffset = m[1] ? m[0].indexOf(m[1]) : m[0].search(/[sto]/);
    const keyIdx = matchStart + (keyOffset >= 0 ? keyOffset : 0);
    if (!isOutsideString(code, codeNoStrings, keyIdx)) continue;
    // Ignore ternary expressions like `cond ? skip : other`
    let prev = keyIdx - 1;
    while (prev >= 0 && /\s/.test(code[prev])) prev -= 1;
    if (prev >= 0 && code[prev] === "?") continue;

    const start = matchStart + m[0].length;
    let i = start;
    let depthParen = 0;
    let depthBrace = 0;
    let depthBracket = 0;
    let inQuote = null;
    while (i < code.length) {
      const c = code[i];
      if (inQuote) {
        if (c === "\\" && i + 1 < code.length) {
          i += 2;
          continue;
        }
        if (c === inQuote) inQuote = null;
        i += 1;
        continue;
      }
      if (c === "'" || c === '"' || c === "`") {
        inQuote = c;
        i += 1;
        continue;
      }
      if (c === "(") depthParen += 1;
      else if (c === ")") {
        if (depthParen === 0) break;
        depthParen -= 1;
      } else if (c === "{") depthBrace += 1;
      else if (c === "}") {
        if (depthBrace === 0) break;
        depthBrace -= 1;
      } else if (c === "[") depthBracket += 1;
      else if (c === "]") {
        if (depthBracket === 0) break;
        depthBracket -= 1;
      } else if ((c === "," || c === "\n") && depthParen === 0 && depthBrace === 0 && depthBracket === 0) {
        break;
      }
      i += 1;
    }
    const val = code.slice(start, i).trim();
    if (!FALSY_OPTION_VALUES.has(val)) {
      violations.push({
        file: filePath,
        line: lineAt(code, matchStart),
        rule: "test skip/todo/only",
        snippet: code.slice(matchStart, i).trim(),
      });
    }
  }

  // Catch bracket string/concat/escaped/paren keys like test["skip"], test[("sk")+("ip")], test["\x73kip"], { ["skip"]: true }
  for (let i = 0; i < code.length; i++) {
    if (code[i] !== "[" || !isOutsideString(code, codeNoStrings, i)) continue;
    const closeIdx = readBalanced(code, i, "[", "]");
    if (closeIdx < 0) continue;
    const inner = code.slice(i + 1, closeIdx);
    if (inner.includes("\n")) continue;
    const lit = evalStringConcat(inner);
    if (lit === "skip" || lit === "todo" || lit === "only") {
      violations.push({
        file: filePath,
        line: lineAt(code, i),
        rule: "test skip/todo/only",
        snippet: code.slice(i, closeIdx + 1),
      });
    }
  }
}

function collectDynamicImportViolations(code, codeNoStrings, filePath, violations) {
  const impRe = /\bimport\s*\(/g;
  for (const m of code.matchAll(impRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    let prev = idx - 1;
    while (prev >= 0 && /\s/.test(code[prev])) prev -= 1;
    if (prev >= 0 && code[prev] === ".") continue;
    const openIdx = code.indexOf("(", idx);
    const closeIdx = readBalanced(code, openIdx, "(", ")");
    if (closeIdx < 0) continue;
    const arg = code.slice(openIdx + 1, closeIdx).trim();
    const snippet = code.slice(idx, closeIdx + 1);
    const spec = evalStringConcat(arg);
    if (spec !== null) {
      if (spec === "node:test") {
        violations.push({ file: filePath, line: lineAt(code, idx), rule: "raw node:test import", snippet });
      } else if (FORBIDDEN_MOD_RE.test(spec)) {
        violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet });
      }
      continue;
    }
    violations.push({ file: filePath, line: lineAt(code, idx), rule: "forbidden dynamic import", snippet });
  }
}

function collectStaticImportAndRequireViolations(code, codeNoStrings, filePath, violations) {
  // Static from "..." and side-effect import "..." (allowing `}` before import)
  const fromRe = /\bfrom\s*(?=["'`])/g;
  for (const m of code.matchAll(fromRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    const qIdx = idx + m[0].length;
    const q = code[qIdx];
    let end = qIdx + 1;
    while (end < code.length) {
      if (code[end] === "\\" && end + 1 < code.length) {
        end += 2;
        continue;
      }
      if (code[end] === q) break;
      end += 1;
    }
    const spec = evalStringConcat(code.slice(qIdx, end + 1));
    if (spec === "node:test") {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "raw node:test import", snippet: code.slice(idx, end + 1) });
    } else if (spec !== null && FORBIDDEN_MOD_RE.test(spec)) {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet: code.slice(idx, end + 1) });
    }
  }

  const sideImpRe = /(?:^|[;\n}])\s*import\s*(?=["'`])/g;
  for (const m of code.matchAll(sideImpRe)) {
    const impOffset = m[0].indexOf("import");
    const idx = (m.index ?? 0) + impOffset;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    const qIdx = (m.index ?? 0) + m[0].length;
    const q = code[qIdx];
    let end = qIdx + 1;
    while (end < code.length) {
      if (code[end] === "\\" && end + 1 < code.length) {
        end += 2;
        continue;
      }
      if (code[end] === q) break;
      end += 1;
    }
    const spec = evalStringConcat(code.slice(qIdx, end + 1));
    if (spec === "node:test") {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "raw node:test import", snippet: code.slice(idx, end + 1) });
    } else if (spec !== null && FORBIDDEN_MOD_RE.test(spec)) {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet: code.slice(idx, end + 1) });
    }
  }

  const reqRe = /\brequire\s*\(/g;
  for (const m of code.matchAll(reqRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    const openIdx = code.indexOf("(", idx);
    const closeIdx = readBalanced(code, openIdx, "(", ")");
    if (closeIdx < 0) continue;
    const arg = code.slice(openIdx + 1, closeIdx).trim();
    const snippet = code.slice(idx, closeIdx + 1);
    const spec = evalStringConcat(arg);
    if (spec === "node:test") {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "raw node:test import", snippet });
    } else if (spec !== null && FORBIDDEN_MOD_RE.test(spec)) {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet });
    } else if (spec === null) {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet });
    }
  }
}

function readMemberPropAfter(code, startIdx) {
  let i = startIdx;
  while (i < code.length && /\s/.test(code[i])) i += 1;
  let isOptional = false;
  if (code[i] === "?" && code[i + 1] === ".") {
    isOptional = true;
    i += 2;
  } else if (code[i] === ".") {
    i += 1;
  } else if (code[i] === "[") {
    const closeIdx = readBalanced(code, i, "[", "]");
    if (closeIdx < 0) return null;
    const prop = evalStringConcat(code.slice(i + 1, closeIdx));
    return prop === null ? null : { prop, endIdx: closeIdx + 1 };
  } else {
    return null;
  }
  while (i < code.length && /\s/.test(code[i])) i += 1;
  if (isOptional && code[i] === "[") {
    const closeIdx = readBalanced(code, i, "[", "]");
    if (closeIdx < 0) return null;
    const prop = evalStringConcat(code.slice(i + 1, closeIdx));
    return prop === null ? null : { prop, endIdx: closeIdx + 1 };
  }
  const idMatch = /^[A-Za-z_$][\w$]*/.exec(code.slice(i));
  if (!idMatch) return null;
  return { prop: idMatch[0], endIdx: i + idMatch[0].length };
}

function collectVarDeclarators(code, codeNoStrings) {
  const declarators = [];
  const declKwRe = /(?<![\w$.])(?:const|let|var)\b/g;
  for (const m of codeNoStrings.matchAll(declKwRe)) {
    const kwStart = m.index ?? 0;
    const kwEnd = kwStart + m[0].length;
    if (!isOutsideString(code, codeNoStrings, kwStart)) continue;
    let i = kwEnd;
    if (i >= codeNoStrings.length || !/[\s{[]/.test(codeNoStrings[i])) continue;
    while (i < codeNoStrings.length) {
      while (i < codeNoStrings.length && /\s/.test(codeNoStrings[i])) i += 1;
      if (i >= codeNoStrings.length || codeNoStrings[i] === ";") break;

      const lhsStart = i;
      let lhsEnd = i;
      if (codeNoStrings[i] === "{" || codeNoStrings[i] === "[") {
        const closeChar = codeNoStrings[i] === "{" ? "}" : "]";
        const closeIdx = readBalanced(codeNoStrings, i, codeNoStrings[i], closeChar);
        if (closeIdx < 0) break;
        lhsEnd = closeIdx + 1;
        i = lhsEnd;
      } else {
        const idMatch = /^[A-Za-z_$][\w$]*/.exec(codeNoStrings.slice(i));
        if (!idMatch) break;
        lhsEnd = i + idMatch[0].length;
        i = lhsEnd;
      }

      while (i < codeNoStrings.length && /\s/.test(codeNoStrings[i])) i += 1;
      const lhsCode = code.slice(lhsStart, lhsEnd).trim();
      const lhsNoStrings = codeNoStrings.slice(lhsStart, lhsEnd).trim();

      if (codeNoStrings[i] === "=" && codeNoStrings[i + 1] !== "=") {
        i += 1;
        while (i < codeNoStrings.length && /\s/.test(codeNoStrings[i])) i += 1;
        const rhsStart = i;
        let depthParen = 0;
        let depthBracket = 0;
        let depthBrace = 0;
        while (i < codeNoStrings.length) {
          const c = codeNoStrings[i];
          if (c === "(") depthParen += 1;
          else if (c === ")") {
            if (depthParen === 0) break;
            depthParen -= 1;
          } else if (c === "[") depthBracket += 1;
          else if (c === "]") {
            if (depthBracket === 0) break;
            depthBracket -= 1;
          } else if (c === "{") depthBrace += 1;
          else if (c === "}") {
            if (depthBrace === 0) break;
            depthBrace -= 1;
          } else if (depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
            if (c === ";" || c === ",") break;
            if (c === "\n") {
              let prev = i - 1;
              while (prev >= rhsStart && /\s/.test(codeNoStrings[prev])) prev -= 1;
              let next = i + 1;
              while (next < codeNoStrings.length && /\s/.test(codeNoStrings[next])) next += 1;
              const prevCh = prev >= rhsStart ? codeNoStrings[prev] : "";
              const prevPrevCh = prev > rhsStart ? codeNoStrings[prev - 1] : "";
              const nextCh = next < codeNoStrings.length ? codeNoStrings[next] : "";
              const nextNextCh = next + 1 < codeNoStrings.length ? codeNoStrings[next + 1] : "";
              const prevWordSlice = prev >= rhsStart ? codeNoStrings.slice(rhsStart, prev + 1) : "";
              const prevKwContinues =
                /(?<![\w$.])(?:in|instanceof|typeof|void|await|yield|delete|new)$/.test(prevWordSlice);
              const prevContinues =
                "=,.:?*/%&|^~<>!".includes(prevCh) ||
                (prevCh === "+" && prevPrevCh !== "+") ||
                (prevCh === "-" && prevPrevCh !== "-") ||
                prevKwContinues;
              const nextContinues =
                ",.?:*/%&|^<>[`(".includes(nextCh) ||
                (nextCh === "+" && nextNextCh !== "+") ||
                (nextCh === "-" && nextNextCh !== "-") ||
                (nextCh === "=" && nextNextCh === "=") ||
                (nextCh === "!" && nextNextCh === "=") ||
                /^(?:in|instanceof)(?![\w$])/.test(codeNoStrings.slice(next, next + 12));
              if (!prevContinues && !nextContinues) {
                break;
              }
            }
          }
          i += 1;
        }
        declarators.push({
          idx: lhsStart,
          endIdx: i,
          lhs: lhsCode,
          lhsNoStrings,
          rhs: code.slice(rhsStart, i).trim(),
          rhsNoStrings: codeNoStrings.slice(rhsStart, i).trim(),
        });
      }

      while (
        i < codeNoStrings.length &&
        (codeNoStrings[i] === " " || codeNoStrings[i] === "\t" || codeNoStrings[i] === "\r")
      ) {
        i += 1;
      }
      if (codeNoStrings[i] === ",") {
        i += 1;
        continue;
      }
      if (codeNoStrings[i] === "\n") {
        let next = i + 1;
        while (next < codeNoStrings.length && /\s/.test(codeNoStrings[next])) next += 1;
        if (codeNoStrings[next] === ",") {
          i = next + 1;
          continue;
        }
      }
      break;
    }
  }
  return declarators;
}

function parseDestructureEntries(patternBody) {
  const entries = [];
  for (const rawEntry of splitTopLevelChar(patternBody, ",")) {
    const trimmed = rawEntry.trim();
    if (!trimmed || trimmed.startsWith("...")) continue;
    const eqParts = splitTopLevelChar(trimmed, "=");
    const noDefault = eqParts[0].trim();
    const colonParts = splitTopLevelChar(noDefault, ":");
    const keyRaw = colonParts[0].trim();
    const bindingRaw = colonParts.length >= 2 ? colonParts.slice(1).join(":").trim() : keyRaw;
    let keyName = null;
    if (/^[A-Za-z_$][\w$]*$/.test(keyRaw)) {
      keyName = keyRaw;
    } else if (keyRaw.startsWith("[") && readBalanced(keyRaw, 0, "[", "]") === keyRaw.length - 1) {
      keyName = evalStringConcat(keyRaw.slice(1, -1));
    } else {
      keyName = evalStringConcat(keyRaw);
    }
    if (keyName !== null) {
      entries.push({ keyName, bindingRaw });
    }
  }
  return entries;
}

function collectIndirectBypassViolations(code, codeNoStrings, filePath, violations) {
  const STD_GLOBAL_PROPS = new Set(["globalThis", "window", "self", "global"]);
  const globalAliases = new Set(["globalThis", "window", "self", "global"]);
  const processAliases = new Set(["process"]);
  const reflectAliases = new Set(["Reflect"]);
  const objectAliases = new Set(["Object"]);
  const reflectGetAliases = new Set();
  const reflectSetAliases = new Set();
  const reflectDeletePropertyAliases = new Set();
  const reflectApplyAliases = new Set();
  const definePropertyAliases = new Set();
  const objectDefinePropertiesAliases = new Set();
  const objectAssignAliases = new Set();
  const setPrototypeOfAliases = new Set();
  // Tracks detached/bound method aliases: name -> { kind, mode: "direct"|"call"|"apply"|"bind", partialArgs: string[] }
  const fnAliases = new Map();
  const KIND_TO_SET = {
    reflectGet: reflectGetAliases,
    reflectSet: reflectSetAliases,
    reflectDeleteProperty: reflectDeletePropertyAliases,
    reflectApply: reflectApplyAliases,
    defineProperty: definePropertyAliases,
    defineProperties: objectDefinePropertiesAliases,
    assign: objectAssignAliases,
    setPrototypeOf: setPrototypeOfAliases,
  };

  function readCallOpenAfter(text, startIdx) {
    let i = startIdx;
    while (i < text.length && /\s/.test(text[i])) i += 1;
    if (text[i] === "?" && text[i + 1] === ".") {
      i += 2;
      while (i < text.length && /\s/.test(text[i])) i += 1;
    }
    return text[i] === "(" ? i : -1;
  }

  function skipEnclosingCloseParens(text, startIdx, endIdx) {
    let left = startIdx;
    let right = endIdx;
    for (let depth = 0; depth < 8; depth++) {
      let l = left - 1;
      while (l >= 0 && /\s/.test(text[l])) l -= 1;
      let r = right;
      while (r < text.length && /\s/.test(text[r])) r += 1;
      if (l >= 0 && text[l] === "(" && r < text.length && text[r] === ")") {
        let beforeOpen = l - 1;
        while (beforeOpen >= 0 && /\s/.test(text[beforeOpen])) beforeOpen -= 1;
        if (beforeOpen >= 0 && /[\w$)\]]/.test(text[beforeOpen])) {
          let bk = beforeOpen;
          while (bk >= 0 && /[\w$]/.test(text[bk])) bk -= 1;
          const prevWord = text.slice(bk + 1, beforeOpen + 1);
          const isKeyword =
            prevWord === "return" ||
            prevWord === "throw" ||
            prevWord === "await" ||
            prevWord === "yield" ||
            prevWord === "void" ||
            prevWord === "typeof" ||
            prevWord === "delete" ||
            prevWord === "case" ||
            prevWord === "in" ||
            prevWord === "of" ||
            prevWord === "instanceof" ||
            prevWord === "new";
          if (!isKeyword) break;
        }
        left = l;
        right = r + 1;
        continue;
      }
      break;
    }
    return { startIdx: left, endIdx: right };
  }

  function parseMemberProps(expr) {
    const s = unwrapOuterParens(expr);
    if (!s) return null;
    let i = 0;
    let root;
    let props;
    if (s[0] === "(") {
      const closeIdx = readBalanced(s, 0, "(", ")");
      if (closeIdx < 0) return null;
      const inner = parseMemberProps(s.slice(1, closeIdx));
      if (!inner) return null;
      root = inner.root;
      props = inner.props;
      i = closeIdx + 1;
    } else {
      const idMatch = /^([A-Za-z_$][\w$]*)/.exec(s);
      if (!idMatch) return null;
      root = idMatch[1];
      props = [];
      i = idMatch[0].length;
    }
    while (i < s.length) {
      while (i < s.length && /\s/.test(s[i])) i += 1;
      if (i >= s.length) break;
      const prop = readMemberPropAfter(s, i);
      if (!prop) return null;
      props.push(prop.prop);
      i = prop.endIdx;
    }
    return { root, props };
  }

  function peelGlobalPrefix(parsed) {
    if (!parsed || !globalAliases.has(parsed.root)) return null;
    let idx = 0;
    while (idx < parsed.props.length && STD_GLOBAL_PROPS.has(parsed.props[idx])) idx += 1;
    return parsed.props.slice(idx);
  }

  function isMemberChainOf(expr, baseSet, expectedProp) {
    const p = parseMemberProps(expr);
    if (!p) return false;
    if (baseSet === globalAliases) {
      const rest = peelGlobalPrefix(p);
      return Boolean(rest && rest.length === 1 && rest[0] === expectedProp);
    }
    return baseSet.has(p.root) && p.props.length === 1 && p.props[0] === expectedProp;
  }

  function isTwoStepMemberOf(expr, baseSet, midProp, leafProp) {
    const p = parseMemberProps(expr);
    if (!p) return false;
    if (baseSet === globalAliases) {
      const rest = peelGlobalPrefix(p);
      return Boolean(rest && rest.length === 2 && rest[0] === midProp && rest[1] === leafProp);
    }
    return baseSet.has(p.root) && p.props.length === 2 && p.props[0] === midProp && p.props[1] === leafProp;
  }

  function findMatchingOpenParenForLast(s) {
    if (!s.endsWith(")")) return -1;
    const stack = [];
    let inQuote = null;
    for (let i = 0; i < s.length; i++) {
      const c = s[i];
      if (inQuote) {
        if (c === "\\" && i + 1 < s.length) {
          i += 1;
          continue;
        }
        if (c === inQuote) inQuote = null;
        continue;
      }
      if (c === "'" || c === '"' || c === "`") {
        inQuote = c;
        continue;
      }
      if (c === "(") stack.push(i);
      else if (c === ")") {
        const open = stack.pop() ?? -1;
        if (i === s.length - 1) return open;
      }
    }
    return -1;
  }

  function readCallArgsAfter(text, propEndIdx, allowBindPartial = false) {
    const maybeCall = readMemberPropAfter(text, propEndIdx);
    if (maybeCall && (maybeCall.prop === "call" || maybeCall.prop === "apply" || maybeCall.prop === "bind")) {
      const callIdx = readCallOpenAfter(text, maybeCall.endIdx);
      if (callIdx >= 0) {
        const closeIdx = readBalanced(text, callIdx, "(", ")");
        if (closeIdx >= 0) {
          const rawArgs = splitTopLevelChar(text.slice(callIdx + 1, closeIdx), ",").map((a) => a.trim());
          if (maybeCall.prop === "call") {
            return { args: rawArgs.slice(1), closeIdx };
          }
          if (maybeCall.prop === "apply") {
            if (rawArgs.length >= 2) {
              const arrStr = unwrapOuterParens(rawArgs[1]);
              if (arrStr.startsWith("[") && readBalanced(arrStr, 0, "[", "]") === arrStr.length - 1) {
                return { args: splitTopLevelChar(arrStr.slice(1, -1), ",").map((a) => a.trim()), closeIdx };
              }
            }
            return null;
          }
          const partialArgs = rawArgs.slice(1).filter(Boolean);
          const afterBind = skipEnclosingCloseParens(text, propEndIdx, closeIdx + 1);
          const chained = readCallArgsAfter(text, afterBind.endIdx, true);
          if (chained) {
            return { args: [...partialArgs, ...chained.args], closeIdx: chained.closeIdx };
          }
          return allowBindPartial ? { args: partialArgs, closeIdx, isBindOnly: true } : null;
        }
      }
    }
    const callIdx = readCallOpenAfter(text, propEndIdx);
    if (callIdx < 0) return null;
    const closeIdx = readBalanced(text, callIdx, "(", ")");
    if (closeIdx < 0) return null;
    const rawInside = text.slice(callIdx + 1, closeIdx).trim();
    return {
      args: rawInside === "" ? [] : splitTopLevelChar(rawInside, ",").map((a) => a.trim()),
      closeIdx,
    };
  }

  function findFirstTopLevelOpenParen(str) {
    let depthBracket = 0;
    let depthBrace = 0;
    let inQuote = null;
    for (let i = 0; i < str.length; i++) {
      const c = str[i];
      if (inQuote) {
        if (c === "\\" && i + 1 < str.length) {
          i += 1;
          continue;
        }
        if (c === inQuote) inQuote = null;
        continue;
      }
      if (c === "'" || c === '"' || c === "`") {
        inQuote = c;
        continue;
      }
      if (c === "[") depthBracket += 1;
      else if (c === "]") depthBracket = Math.max(0, depthBracket - 1);
      else if (c === "{") depthBrace += 1;
      else if (c === "}") depthBrace = Math.max(0, depthBrace - 1);
      else if (c === "(" && depthBracket === 0 && depthBrace === 0) return i;
    }
    return -1;
  }

  function objectLiteralHasKey(expr, targetKey, depth = 0) {
    if (depth > 8) return false;
    const s = unwrapOuterParens(expr);
    if (!s.startsWith("{") || readBalanced(s, 0, "{", "}") !== s.length - 1) return false;
    for (const rawEntry of splitTopLevelChar(s.slice(1, -1), ",")) {
      const trimmed = rawEntry.trim();
      if (!trimmed) continue;
      if (trimmed.startsWith("...")) {
        if (objectLiteralHasKey(trimmed.slice(3).trim(), targetKey, depth + 1)) return true;
        continue;
      }
      const colonParts = splitTopLevelChar(trimmed, ":");
      let keyRaw;
      if (colonParts.length >= 2) {
        keyRaw = colonParts[0].trim();
      } else {
        const parenIdx = findFirstTopLevelOpenParen(trimmed);
        if (parenIdx >= 0) {
          let header = trimmed.slice(0, parenIdx).trim();
          header = header.replace(/^async(?=\s|\*)/, "").trim();
          header = header.replace(/^\*/, "").trim();
          if (/^(?:get|set)(?=\s|[\["'`])/.test(header)) {
            header = header.slice(3).trim();
          }
          keyRaw = header;
        } else {
          keyRaw = trimmed;
        }
      }
      let keyName = null;
      if (/^[A-Za-z_$][\w$]*$/.test(keyRaw)) {
        keyName = keyRaw;
      } else if (keyRaw.startsWith("[") && readBalanced(keyRaw, 0, "[", "]") === keyRaw.length - 1) {
        keyName = evalStringConcat(keyRaw.slice(1, -1));
      } else {
        keyName = evalStringConcat(keyRaw);
      }
      if (keyName === targetKey) return true;
    }
    return false;
  }

  function isGlobalExpr(expr, depth = 0) {
    if (depth > 8) return false;
    const p = parseMemberProps(expr);
    const rest = peelGlobalPrefix(p);
    if (rest && rest.length === 0) return true;
    const rg = parseReflectGetCall(expr, depth + 1);
    return Boolean(rg && STD_GLOBAL_PROPS.has(rg.keyVal) && isGlobalExpr(rg.targetExpr, depth + 1));
  }

  function kindForMember(isReflect, isObject, propName) {
    if (isReflect) {
      if (propName === "get") return "reflectGet";
      if (propName === "set") return "reflectSet";
      if (propName === "deleteProperty") return "reflectDeleteProperty";
      if (propName === "defineProperty") return "defineProperty";
      if (propName === "apply") return "reflectApply";
      if (propName === "setPrototypeOf") return "setPrototypeOf";
    }
    if (isObject) {
      if (propName === "defineProperty") return "defineProperty";
      if (propName === "defineProperties") return "defineProperties";
      if (propName === "assign") return "assign";
      if (propName === "setPrototypeOf") return "setPrototypeOf";
    }
    return null;
  }

  function classifyBaseFn(root, props, depth = 0) {
    if (depth > 8) return null;
    if (props.length === 0) {
      for (const [kind, set] of Object.entries(KIND_TO_SET)) {
        if (set.has(root)) return { kind, mode: "direct", partialArgs: [] };
      }
      if (fnAliases.has(root)) return fnAliases.get(root);
      return null;
    }
    if (props.length === 1) {
      const k = kindForMember(reflectAliases.has(root), objectAliases.has(root), props[0]);
      if (k) return { kind: k, mode: "direct", partialArgs: [] };
    }
    if (globalAliases.has(root)) {
      const rest = peelGlobalPrefix({ root, props });
      if (rest && rest.length === 2) {
        const k = kindForMember(rest[0] === "Reflect", rest[0] === "Object", rest[1]);
        if (k) return { kind: k, mode: "direct", partialArgs: [] };
      }
    }
    return null;
  }

  function parseReflectGetCall(expr, depth = 0) {
    if (depth > 8) return null;
    const s = unwrapOuterParens(expr);
    const callIdx = findMatchingOpenParenForLast(s);
    if (callIdx <= 0) return null;
    let calleeEnd = callIdx;
    let p = calleeEnd - 1;
    while (p >= 0 && /\s/.test(s[p])) p -= 1;
    if (p >= 1 && s[p] === "." && s[p - 1] === "?") calleeEnd = p - 1;
    const calleeInfo = classifyFnExpr(s.slice(0, calleeEnd), depth + 1);
    if (!calleeInfo || calleeInfo.kind !== "reflectGet") return null;
    const rawInside = s.slice(callIdx + 1, -1).trim();
    const rawArgs = rawInside === "" ? [] : splitTopLevelChar(rawInside, ",").map((a) => a.trim());
    let args = rawArgs;
    if (calleeInfo.mode === "call") {
      args = [...calleeInfo.partialArgs, ...rawArgs.slice(1)];
    } else if (calleeInfo.mode === "apply") {
      if (rawArgs.length < 2) return null;
      const arrStr = unwrapOuterParens(rawArgs[1]);
      if (!arrStr.startsWith("[") || readBalanced(arrStr, 0, "[", "]") !== arrStr.length - 1) return null;
      args = [...calleeInfo.partialArgs, ...splitTopLevelChar(arrStr.slice(1, -1), ",").map((a) => a.trim())];
    } else if (calleeInfo.mode === "bind") {
      return null;
    } else {
      args = [...calleeInfo.partialArgs, ...rawArgs];
    }
    if (args.length < 2) return null;
    const keyVal = evalStringConcat(args[1]);
    if (keyVal === null) return null;
    return { targetExpr: unwrapOuterParens(args[0]), keyVal };
  }

  function classifyFnExpr(expr, depth = 0) {
    if (depth > 8) return null;
    const s = unwrapOuterParens(expr);
    if (!s) return null;
    const callIdx = findMatchingOpenParenForLast(s);
    if (callIdx > 0) {
      let calleeEnd = callIdx;
      let p = calleeEnd - 1;
      while (p >= 0 && /\s/.test(s[p])) p -= 1;
      if (p >= 1 && s[p] === "." && s[p - 1] === "?") calleeEnd = p - 1;
      const calleeStr = s.slice(0, calleeEnd);
      const calleeInfo = classifyFnExpr(calleeStr, depth + 1);
      if (calleeInfo && calleeInfo.mode === "bind") {
        const rawInside = s.slice(callIdx + 1, -1).trim();
        const rawArgs = rawInside === "" ? [] : splitTopLevelChar(rawInside, ",").map((a) => a.trim());
        return {
          kind: calleeInfo.kind,
          mode: "direct",
          partialArgs: [...calleeInfo.partialArgs, ...rawArgs.slice(1).filter(Boolean)],
        };
      }
      const rg = parseReflectGetCall(s, depth + 1);
      if (rg) {
        if (isReflectExpr(rg.targetExpr, depth + 1)) {
          const k = kindForMember(true, false, rg.keyVal);
          if (k) return { kind: k, mode: "direct", partialArgs: [] };
        }
        if (isObjectExpr(rg.targetExpr, depth + 1)) {
          const k = kindForMember(false, true, rg.keyVal);
          if (k) return { kind: k, mode: "direct", partialArgs: [] };
        }
      }
      return null;
    }
    const parsed = parseMemberProps(s);
    if (!parsed) return null;
    const direct = classifyBaseFn(parsed.root, parsed.props, depth + 1);
    if (direct) return direct;
    if (parsed.props.length >= 1) {
      const last = parsed.props[parsed.props.length - 1];
      if (last === "call" || last === "apply" || last === "bind") {
        const base = classifyBaseFn(parsed.root, parsed.props.slice(0, -1), depth + 1);
        if (base && base.mode === "direct") {
          return { kind: base.kind, mode: last, partialArgs: base.partialArgs };
        }
      }
    }
    return null;
  }

  function isReflectGetKeyExpr(expr, expectedKey, depth = 0) {
    if (depth > 8) return false;
    const rg = parseReflectGetCall(expr, depth + 1);
    return Boolean(rg && isGlobalExpr(rg.targetExpr, depth + 1) && rg.keyVal === expectedKey);
  }

  function isReflectExpr(expr, depth = 0) {
    if (depth > 8) return false;
    const s = unwrapOuterParens(expr);
    return (
      reflectAliases.has(s) ||
      isMemberChainOf(s, globalAliases, "Reflect") ||
      isReflectGetKeyExpr(s, "Reflect", depth + 1)
    );
  }

  function isObjectExpr(expr, depth = 0) {
    if (depth > 8) return false;
    const s = unwrapOuterParens(expr);
    return (
      objectAliases.has(s) ||
      isMemberChainOf(s, globalAliases, "Object") ||
      isReflectGetKeyExpr(s, "Object", depth + 1)
    );
  }

  function isProcessExpr(expr, depth = 0) {
    if (depth > 8) return false;
    const s = unwrapOuterParens(expr);
    return (
      processAliases.has(s) ||
      isMemberChainOf(s, globalAliases, "process") ||
      isReflectGetKeyExpr(s, "process", depth + 1)
    );
  }

  const allDecls = collectVarDeclarators(code, codeNoStrings);
  const simpleDecls = allDecls.filter((d) => /^[A-Za-z_$][\w$]*$/.test(d.lhs));
  const destrMatches = allDecls
    .filter((d) => d.lhs.startsWith("{") && d.lhs.endsWith("}"))
    .map((d) => ({
      idx: d.idx,
      patternBody: d.lhs.slice(1, -1),
      rhsExpr: d.rhs,
      endIdx: d.endIdx,
    }));

  function recordGlobalDestrAliases(patternBody, depth = 0) {
    if (depth > 8) return false;
    let changed = false;
    for (const entry of parseDestructureEntries(patternBody)) {
      if (/^[A-Za-z_$][\w$]*$/.test(entry.bindingRaw)) {
        const targetSet = STD_GLOBAL_PROPS.has(entry.keyName)
          ? globalAliases
          : entry.keyName === "process"
            ? processAliases
            : entry.keyName === "Reflect"
              ? reflectAliases
              : entry.keyName === "Object"
                ? objectAliases
                : null;
        if (targetSet && !targetSet.has(entry.bindingRaw)) {
          targetSet.add(entry.bindingRaw);
          changed = true;
        }
      } else if (
        STD_GLOBAL_PROPS.has(entry.keyName) &&
        entry.bindingRaw.startsWith("{") &&
        readBalanced(entry.bindingRaw, 0, "{", "}") === entry.bindingRaw.length - 1
      ) {
        if (recordGlobalDestrAliases(entry.bindingRaw.slice(1, -1), depth + 1)) {
          changed = true;
        }
      } else if (
        entry.keyName === "Reflect" &&
        entry.bindingRaw.startsWith("{") &&
        readBalanced(entry.bindingRaw, 0, "{", "}") === entry.bindingRaw.length - 1
      ) {
        for (const sub of parseDestructureEntries(entry.bindingRaw.slice(1, -1))) {
          if (!/^[A-Za-z_$][\w$]*$/.test(sub.bindingRaw)) continue;
          const k = kindForMember(true, false, sub.keyName);
          const targetSet = k ? KIND_TO_SET[k] : null;
          if (targetSet && !targetSet.has(sub.bindingRaw)) {
            targetSet.add(sub.bindingRaw);
            changed = true;
          }
        }
      } else if (
        entry.keyName === "Object" &&
        entry.bindingRaw.startsWith("{") &&
        readBalanced(entry.bindingRaw, 0, "{", "}") === entry.bindingRaw.length - 1
      ) {
        for (const sub of parseDestructureEntries(entry.bindingRaw.slice(1, -1))) {
          if (!/^[A-Za-z_$][\w$]*$/.test(sub.bindingRaw)) continue;
          const k = kindForMember(false, true, sub.keyName);
          const targetSet = k ? KIND_TO_SET[k] : null;
          if (targetSet && !targetSet.has(sub.bindingRaw)) {
            targetSet.add(sub.bindingRaw);
            changed = true;
          }
        }
      }
    }
    return changed;
  }

  // Fixed-point alias collection (handles multi-declarator, chained aliases, destructuring, and .call/.apply/.bind)
  for (let pass = 0; pass < 12; pass++) {
    let changed = false;
    for (const d of simpleDecls) {
      const rhs = unwrapOuterParens(d.rhs);
      if (isGlobalExpr(rhs) && !globalAliases.has(d.lhs)) {
        globalAliases.add(d.lhs);
        changed = true;
      }
      if (processAliases.has(rhs) && !processAliases.has(d.lhs)) {
        processAliases.add(d.lhs);
        changed = true;
      }
      if (reflectAliases.has(rhs) && !reflectAliases.has(d.lhs)) {
        reflectAliases.add(d.lhs);
        changed = true;
      }
      if (objectAliases.has(rhs) && !objectAliases.has(d.lhs)) {
        objectAliases.add(d.lhs);
        changed = true;
      }
      if (
        (isMemberChainOf(rhs, globalAliases, "process") || isReflectGetKeyExpr(rhs, "process")) &&
        !processAliases.has(d.lhs)
      ) {
        processAliases.add(d.lhs);
        changed = true;
      }
      if (
        (isMemberChainOf(rhs, globalAliases, "Reflect") || isReflectGetKeyExpr(rhs, "Reflect")) &&
        !reflectAliases.has(d.lhs)
      ) {
        reflectAliases.add(d.lhs);
        changed = true;
      }
      if (
        (isMemberChainOf(rhs, globalAliases, "Object") || isReflectGetKeyExpr(rhs, "Object")) &&
        !objectAliases.has(d.lhs)
      ) {
        objectAliases.add(d.lhs);
        changed = true;
      }
      const fnInfo = classifyFnExpr(rhs);
      if (fnInfo) {
        if (fnInfo.mode === "direct" && fnInfo.partialArgs.length === 0) {
          const targetSet = KIND_TO_SET[fnInfo.kind];
          if (targetSet && !targetSet.has(d.lhs)) {
            targetSet.add(d.lhs);
            changed = true;
          }
        } else {
          const prev = fnAliases.get(d.lhs);
          const same =
            prev &&
            prev.kind === fnInfo.kind &&
            prev.mode === fnInfo.mode &&
            prev.partialArgs.length === fnInfo.partialArgs.length &&
            prev.partialArgs.every((a, idx) => a === fnInfo.partialArgs[idx]);
          if (!same) {
            fnAliases.set(d.lhs, fnInfo);
            changed = true;
          }
        }
      }
    }

    for (const d of destrMatches) {
      if (isGlobalExpr(d.rhsExpr)) {
        if (recordGlobalDestrAliases(d.patternBody)) changed = true;
      } else if (isReflectExpr(d.rhsExpr)) {
        for (const entry of parseDestructureEntries(d.patternBody)) {
          if (!/^[A-Za-z_$][\w$]*$/.test(entry.bindingRaw)) continue;
          const k = kindForMember(true, false, entry.keyName);
          const targetSet = k ? KIND_TO_SET[k] : null;
          if (targetSet && !targetSet.has(entry.bindingRaw)) {
            targetSet.add(entry.bindingRaw);
            changed = true;
          }
        }
      } else if (isObjectExpr(d.rhsExpr)) {
        for (const entry of parseDestructureEntries(d.patternBody)) {
          if (!/^[A-Za-z_$][\w$]*$/.test(entry.bindingRaw)) continue;
          const k = kindForMember(false, true, entry.keyName);
          const targetSet = k ? KIND_TO_SET[k] : null;
          if (targetSet && !targetSet.has(entry.bindingRaw)) {
            targetSet.add(entry.bindingRaw);
            changed = true;
          }
        }
      }
    }

    if (!changed) break;
  }

  function checkGlobalMemberAccess(originIdx, objStartIdx, objEndIdx) {
    let span = skipEnclosingCloseParens(code, objStartIdx, objEndIdx);
    let prop1 = readMemberPropAfter(code, span.endIdx);
    for (let steps = 0; steps < 16 && prop1 && STD_GLOBAL_PROPS.has(prop1.prop); steps++) {
      span = skipEnclosingCloseParens(code, span.startIdx, prop1.endIdx);
      prop1 = readMemberPropAfter(code, span.endIdx);
    }
    if (!prop1) return;
    if (prop1.prop === "process") {
      const prop1Span = skipEnclosingCloseParens(code, span.startIdx, prop1.endIdx);
      const prop2 = readMemberPropAfter(code, prop1Span.endIdx);
      if (prop2 && prop2.prop === "getBuiltinModule") {
        violations.push({
          file: filePath,
          line: lineAt(code, originIdx),
          rule: "in-process http mock server",
          snippet: code.slice(span.startIdx, prop2.endIdx),
        });
      }
    } else if (prop1.prop === "fetch") {
      const prop1Span = skipEnclosingCloseParens(code, span.startIdx, prop1.endIdx);
      const before = code.slice(0, prop1Span.startIdx);
      const after = code.slice(prop1Span.endIdx);
      if (/(?<![\w$.])delete\s*$/.test(before)) {
        violations.push({
          file: filePath,
          line: lineAt(code, originIdx),
          rule: "test mocking",
          snippet: "delete " + code.slice(prop1Span.startIdx, prop1Span.endIdx),
        });
      } else if (/^\s*(?:&&|\|\||\?\?)?=(?!=)/.test(after)) {
        violations.push({
          file: filePath,
          line: lineAt(code, originIdx),
          rule: "test mocking",
          snippet: code.slice(prop1Span.startIdx, prop1Span.endIdx) + " =",
        });
      }
    } else if (prop1.prop === "Reflect" || prop1.prop === "Object") {
      const prop1Span = skipEnclosingCloseParens(code, span.startIdx, prop1.endIdx);
      const prop2 = readMemberPropAfter(code, prop1Span.endIdx);
      if (prop2) {
        const k = kindForMember(prop1.prop === "Reflect", prop1.prop === "Object", prop2.prop);
        if (k) checkKindCallAfterProp(span.startIdx, k, prop2.endIdx);
      }
    }
  }

  function checkKindCall(idx, kind, args, closeIdx, depth = 0) {
    if (depth > 8 || !kind) return;
    const snippet = code.slice(idx, closeIdx + 1);
    if (kind === "reflectApply") {
      if (args.length < 3) return;
      const fnInfo = classifyFnExpr(args[0], depth + 1);
      if (!fnInfo) return;
      const arrStr = unwrapOuterParens(args[2]);
      if (!arrStr.startsWith("[") || readBalanced(arrStr, 0, "[", "]") !== arrStr.length - 1) return;
      const rawInside = arrStr.slice(1, -1).trim();
      const unpacked = rawInside === "" ? [] : splitTopLevelChar(rawInside, ",").map((a) => a.trim());
      if (fnInfo.mode === "call") {
        checkKindCall(idx, fnInfo.kind, [...fnInfo.partialArgs, ...unpacked.slice(1)], closeIdx, depth + 1);
      } else if (fnInfo.mode === "apply") {
        if (unpacked.length < 2) return;
        const innerArrStr = unwrapOuterParens(unpacked[1]);
        if (!innerArrStr.startsWith("[") || readBalanced(innerArrStr, 0, "[", "]") !== innerArrStr.length - 1) return;
        const innerRaw = innerArrStr.slice(1, -1).trim();
        const innerArgs = innerRaw === "" ? [] : splitTopLevelChar(innerRaw, ",").map((a) => a.trim());
        checkKindCall(idx, fnInfo.kind, [...fnInfo.partialArgs, ...innerArgs], closeIdx, depth + 1);
      } else if (fnInfo.mode === "bind") {
        const bound = [...fnInfo.partialArgs, ...unpacked.slice(1).filter(Boolean)];
        const afterBind = skipEnclosingCloseParens(code, idx, closeIdx + 1);
        const chained = readCallArgsAfter(code, afterBind.endIdx, true);
        if (chained) {
          checkKindCall(idx, fnInfo.kind, [...bound, ...chained.args], chained.closeIdx, depth + 1);
        } else if (bound.length >= 2) {
          checkKindCall(idx, fnInfo.kind, bound, closeIdx, depth + 1);
        }
      } else {
        checkKindCall(idx, fnInfo.kind, [...fnInfo.partialArgs, ...unpacked], closeIdx, depth + 1);
      }
      return;
    }
    if (args.length < 2) return;
    const targetExpr = unwrapOuterParens(args[0]);
    if (kind === "defineProperties" || kind === "assign") {
      if (isGlobalExpr(targetExpr, depth + 1)) {
        const sourceArgs = kind === "defineProperties" ? [args[1]] : args.slice(1);
        if (sourceArgs.some((a) => objectLiteralHasKey(a, "fetch"))) {
          violations.push({ file: filePath, line: lineAt(code, idx), rule: "test mocking", snippet });
        }
      }
      return;
    }
    if (kind === "setPrototypeOf") {
      if (isGlobalExpr(targetExpr, depth + 1) && objectLiteralHasKey(args[1], "fetch")) {
        violations.push({ file: filePath, line: lineAt(code, idx), rule: "test mocking", snippet });
      }
      return;
    }
    const keyVal = evalStringConcat(args[1]);
    if (kind === "reflectGet") {
      if (keyVal === "skip" || keyVal === "todo" || keyVal === "only") {
        violations.push({ file: filePath, line: lineAt(code, idx), rule: "test skip/todo/only", snippet });
      } else if (keyVal === "getBuiltinModule") {
        violations.push({ file: filePath, line: lineAt(code, idx), rule: "in-process http mock server", snippet });
      } else if (isGlobalExpr(targetExpr, depth + 1)) {
        if (keyVal === "process") {
          const afterCall = skipEnclosingCloseParens(code, idx, closeIdx + 1);
          const chained = readMemberPropAfter(code, afterCall.endIdx);
          if (chained && chained.prop === "getBuiltinModule") {
            violations.push({
              file: filePath,
              line: lineAt(code, idx),
              rule: "in-process http mock server",
              snippet: code.slice(idx, chained.endIdx),
            });
          }
        } else if (keyVal === "Reflect" || keyVal === "Object") {
          const afterCall = skipEnclosingCloseParens(code, idx, closeIdx + 1);
          const chained = readMemberPropAfter(code, afterCall.endIdx);
          if (chained) {
            const k = kindForMember(keyVal === "Reflect", keyVal === "Object", chained.prop);
            if (k) checkKindCallAfterProp(idx, k, chained.endIdx, depth + 1);
          }
        } else if (STD_GLOBAL_PROPS.has(keyVal)) {
          checkGlobalMemberAccess(idx, idx, closeIdx + 1);
        }
      } else if (isReflectExpr(targetExpr, depth + 1)) {
        const targetKind = kindForMember(true, false, keyVal);
        if (targetKind) checkKindCallAfterProp(idx, targetKind, closeIdx + 1, depth + 1);
      } else if (isObjectExpr(targetExpr, depth + 1)) {
        const targetKind = kindForMember(false, true, keyVal);
        if (targetKind) checkKindCallAfterProp(idx, targetKind, closeIdx + 1, depth + 1);
      }
    } else if (
      (kind === "reflectSet" || kind === "reflectDeleteProperty" || kind === "defineProperty") &&
      keyVal === "fetch" &&
      isGlobalExpr(targetExpr, depth + 1)
    ) {
      violations.push({ file: filePath, line: lineAt(code, idx), rule: "test mocking", snippet });
    }
  }

  function checkKindCallAfterProp(idx, kind, propEndIdx, depth = 0) {
    if (depth > 8 || !kind) return;
    const afterProp = skipEnclosingCloseParens(code, idx, propEndIdx);
    const call = readCallArgsAfter(code, afterProp.endIdx, true);
    if (!call) return;
    if (call.isBindOnly && call.args.length < 2) return;
    checkKindCall(idx, kind, call.args, call.closeIdx, depth);
  }

  // Emit destructuring violations once aliases converge
  function inspectProcessDestructure(patternBody, idx, endIdx) {
    for (const entry of parseDestructureEntries(patternBody)) {
      if (entry.keyName === "getBuiltinModule") {
        violations.push({
          file: filePath,
          line: lineAt(code, idx),
          rule: "in-process http mock server",
          snippet: code.slice(idx, endIdx).trim(),
        });
      }
    }
  }
  function inspectGlobalDestructureForProcess(patternBody, idx, endIdx, depth = 0) {
    if (depth > 8) return;
    for (const entry of parseDestructureEntries(patternBody)) {
      if (
        entry.keyName === "process" &&
        entry.bindingRaw.startsWith("{") &&
        readBalanced(entry.bindingRaw, 0, "{", "}") === entry.bindingRaw.length - 1
      ) {
        inspectProcessDestructure(entry.bindingRaw.slice(1, -1), idx, endIdx);
      } else if (
        STD_GLOBAL_PROPS.has(entry.keyName) &&
        entry.bindingRaw.startsWith("{") &&
        readBalanced(entry.bindingRaw, 0, "{", "}") === entry.bindingRaw.length - 1
      ) {
        inspectGlobalDestructureForProcess(entry.bindingRaw.slice(1, -1), idx, endIdx, depth + 1);
      }
    }
  }
  for (const d of destrMatches) {
    if (isProcessExpr(d.rhsExpr)) {
      inspectProcessDestructure(d.patternBody, d.idx, d.endIdx);
    } else if (isGlobalExpr(d.rhsExpr)) {
      inspectGlobalDestructureForProcess(d.patternBody, d.idx, d.endIdx);
    }
  }

  // Catch process / alias accessing getBuiltinModule
  const procNames = Array.from(processAliases).map(escapeRegExp).join("|");
  const procRe = new RegExp(`(?<![\\w$.])(?:${procNames})\\b`, "g");
  for (const m of code.matchAll(procRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    const span = skipEnclosingCloseParens(code, idx, idx + m[0].length);
    const prop = readMemberPropAfter(code, span.endIdx);
    if (prop && prop.prop === "getBuiltinModule") {
      violations.push({
        file: filePath,
        line: lineAt(code, idx),
        rule: "in-process http mock server",
        snippet: code.slice(span.startIdx, prop.endIdx),
      });
    }
  }

  // Catch globalThis/window/self/global (and aliases, incl. parenthesized & chained self-props)
  // ["process"]["getBuiltinModule"], ["fe"+"tch"] =/&&=/??=/delete, and Reflect/Object calls
  const globalNames = Array.from(globalAliases).map(escapeRegExp).join("|");
  const globalRe = new RegExp(`(?<![\\w$.])(?:${globalNames})\\b`, "g");
  for (const m of code.matchAll(globalRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    checkGlobalMemberAccess(idx, idx, idx + m[0].length);
  }

  // Catch Reflect.* / Object.* (and aliases, incl. parenthesized & .call/.apply/.bind)
  const roNames = Array.from(new Set([...reflectAliases, ...objectAliases])).map(escapeRegExp).join("|");
  const reflectOrObjRe = new RegExp(`(?<![\\w$.])(${roNames})\\b`, "g");
  for (const m of code.matchAll(reflectOrObjRe)) {
    const idx = m.index ?? 0;
    if (!isOutsideString(code, codeNoStrings, idx)) continue;
    const base = m[1];
    const span = skipEnclosingCloseParens(code, idx, idx + m[0].length);
    const prop = readMemberPropAfter(code, span.endIdx);
    if (!prop) continue;
    const k = kindForMember(reflectAliases.has(base), objectAliases.has(base), prop.prop);
    if (k) checkKindCallAfterProp(span.startIdx, k, prop.endIdx);
  }

  // Catch destructured/aliased direct Reflect/Object functions
  const directFnNames = new Set();
  for (const set of Object.values(KIND_TO_SET)) {
    for (const name of set) directFnNames.add(name);
  }
  if (directFnNames.size > 0) {
    const namesPat = Array.from(directFnNames).map(escapeRegExp).join("|");
    const fnRe = new RegExp(`(?<![\\w$.])(${namesPat})\\b`, "g");
    for (const m of code.matchAll(fnRe)) {
      const idx = m.index ?? 0;
      if (!isOutsideString(code, codeNoStrings, idx)) continue;
      const name = m[1];
      const span = skipEnclosingCloseParens(code, idx, idx + m[0].length);
      const call = readCallArgsAfter(code, span.endIdx, true);
      if (!call) continue;
      if (call.isBindOnly && call.args.length < 2) continue;
      for (const [kind, set] of Object.entries(KIND_TO_SET)) {
        if (set.has(name)) checkKindCall(span.startIdx, kind, call.args, call.closeIdx);
      }
    }
  }

  // Catch detached .call/.apply/.bind and partial .bind() aliases of Reflect/Object methods
  if (fnAliases.size > 0) {
    const aliasPat = Array.from(fnAliases.keys()).map(escapeRegExp).join("|");
    const aliasRe = new RegExp(`(?<![\\w$.])(${aliasPat})\\b`, "g");
    for (const m of code.matchAll(aliasRe)) {
      const idx = m.index ?? 0;
      if (!isOutsideString(code, codeNoStrings, idx)) continue;
      const info = fnAliases.get(m[1]);
      if (!info) continue;
      const span = skipEnclosingCloseParens(code, idx, idx + m[0].length);
      const call = readCallArgsAfter(code, span.endIdx, info.mode === "bind");
      if (!call) continue;
      let effectiveArgs = call.args;
      if (info.mode === "call") {
        effectiveArgs = [...info.partialArgs, ...call.args.slice(1)];
      } else if (info.mode === "apply") {
        if (call.args.length < 2) continue;
        const arrStr = unwrapOuterParens(call.args[1]);
        if (!arrStr.startsWith("[") || readBalanced(arrStr, 0, "[", "]") !== arrStr.length - 1) continue;
        const rawInside = arrStr.slice(1, -1).trim();
        const unpacked = rawInside === "" ? [] : splitTopLevelChar(rawInside, ",").map((a) => a.trim());
        effectiveArgs = [...info.partialArgs, ...unpacked];
      } else if (info.mode === "bind") {
        const bound = [...info.partialArgs, ...call.args.slice(1).filter(Boolean)];
        const afterBind = skipEnclosingCloseParens(code, span.startIdx, call.closeIdx + 1);
        const chained = readCallArgsAfter(code, afterBind.endIdx, true);
        if (chained) {
          checkKindCall(span.startIdx, info.kind, [...bound, ...chained.args], chained.closeIdx);
        } else if (bound.length >= 2) {
          checkKindCall(span.startIdx, info.kind, bound, call.closeIdx);
        }
        continue;
      } else {
        effectiveArgs = [...info.partialArgs, ...call.args];
      }
      if (call.isBindOnly && effectiveArgs.length < 2) continue;
      checkKindCall(span.startIdx, info.kind, effectiveArgs, call.closeIdx);
    }
  }
}

function collectEmptyCatchViolations(codeNoStrings, filePath, violations) {
  const catchRe = /\bcatch\s*(?:\(\s*([^)]*?)\s*\))?\s*\{/g;
  const isBlankedStrLit = (s) => /^(["'`])\s*\1$/.test(s);
  const isEmptyStrLit = (s) => s === '""' || s === "''" || s === "``";
  for (const m of codeNoStrings.matchAll(catchRe)) {
    const idx = m.index ?? 0;
    const paramRaw = (m[1] || "").trim();
    const paramName = /^[A-Za-z_$][\w$]*$/.test(paramRaw) ? paramRaw : null;
    const openIdx = codeNoStrings.indexOf("{", idx);
    const closeIdx = readBalanced(codeNoStrings, openIdx, "{", "}");
    if (closeIdx < 0) continue;
    const body = codeNoStrings.slice(openIdx + 1, closeIdx).replace(/;+/g, " ").trim();
    let isNoop = false;
    if (body === "") {
      isNoop = true;
    } else if (/^return(?:\s+|\s*(?=\()|$)/.test(body)) {
      const retRaw = body.slice("return".length).trim();
      const retExpr = retRaw === "" ? "" : unwrapOuterParens(retRaw);
      if (
        retExpr === "" ||
        /^(?:undefined|null|0)$/.test(retExpr) ||
        isEmptyStrLit(retExpr)
      ) {
        isNoop = true;
      } else if (/^void(?:\s+|\s*(?=\())/.test(retExpr)) {
        const operand = unwrapOuterParens(retExpr.replace(/^void\s*/, ""));
        if (
          /^(?:0|undefined|null|true|false)$/.test(operand) ||
          isBlankedStrLit(operand) ||
          (paramName !== null && operand === paramName)
        ) {
          isNoop = true;
        }
      }
    } else {
      const unwrapped = unwrapOuterParens(body);
      if (/^void(?:\s+|\s*(?=\())/.test(unwrapped)) {
        const operand = unwrapOuterParens(unwrapped.replace(/^void\s*/, ""));
        if (
          /^(?:0|undefined|null|true|false)$/.test(operand) ||
          isBlankedStrLit(operand) ||
          (paramName !== null && operand === paramName)
        ) {
          isNoop = true;
        }
      } else if (
        /^(?:undefined|null|0|false|true|\{\s*\}|\[\s*\])$/.test(unwrapped) ||
        isBlankedStrLit(unwrapped) ||
        (paramName !== null && unwrapped === paramName)
      ) {
        isNoop = true;
      }
    }
    if (isNoop) {
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, idx),
        rule: "empty catch block",
        snippet: codeNoStrings.slice(idx, closeIdx + 1),
      });
    }
  }
}

function collectVacuousStatusViolations(codeNoStrings, filePath, violations, code = codeNoStrings) {
  const statusVars = new Set();
  const coercionFnAliases = new Set();
  const COERCION_WRAPPERS = new Set(["Number", "BigInt", "parseInt", "parseFloat", "Object"]);
  const GLOBAL_ROOTS = new Set(["globalThis", "window", "self", "global"]);
  const PAREN_PREFIX_KEYWORDS = new Set([
    "return",
    "throw",
    "case",
    "await",
    "yield",
    "void",
    "typeof",
    "delete",
    "in",
    "of",
    "instanceof",
    "new",
  ]);

  function trimSlice(noStr, raw) {
    let l = 0;
    let r = noStr.length;
    while (l < r && /\s/.test(noStr[l])) l += 1;
    while (r > l && /\s/.test(noStr[r - 1])) r -= 1;
    return [noStr.slice(l, r), raw.slice(l, r)];
  }

  function findMatchingOpenChar(text, closeIdx, openCh, closeCh) {
    let depth = 0;
    for (let i = closeIdx; i >= 0; i--) {
      const c = text[i];
      if (c === closeCh) depth += 1;
      else if (c === openCh) {
        depth -= 1;
        if (depth === 0) return i;
      }
    }
    return -1;
  }

  function findMatchingOpenParen(text, closeIdx) {
    return findMatchingOpenChar(text, closeIdx, "(", ")");
  }

  function findMatchingOpenBracket(text, closeIdx) {
    return findMatchingOpenChar(text, closeIdx, "[", "]");
  }

  function parseCoercionMemberChain(noStr, raw) {
    const [ns, rs] = trimSlice(noStr, raw);
    let i = 0;
    let root;
    let props;
    if (ns[0] === "(") {
      const close = readBalanced(rs, 0, "(", ")");
      if (close < 0) return null;
      const inner = parseCoercionMemberChain(ns.slice(1, close), rs.slice(1, close));
      if (!inner) return null;
      root = inner.root;
      props = inner.props;
      i = close + 1;
    } else {
      const idMatch = /^([A-Za-z_$][\w$]*)/.exec(ns);
      if (!idMatch) return null;
      root = idMatch[1];
      props = [];
      i = idMatch[0].length;
    }
    while (i < ns.length) {
      while (i < ns.length && /\s/.test(ns[i])) i += 1;
      if (i >= ns.length) break;
      if (ns[i] === "?" && ns[i + 1] === ".") {
        i += 2;
        while (i < ns.length && /\s/.test(ns[i])) i += 1;
        if (ns[i] === "[") {
          const close = readBalanced(rs, i, "[", "]");
          if (close < 0) return null;
          const key = evalStringConcat(rs.slice(i + 1, close));
          if (key === null) return null;
          props.push(key);
          i = close + 1;
          continue;
        }
        const m = /^([A-Za-z_$][\w$]*)/.exec(ns.slice(i));
        if (!m) return null;
        props.push(m[1]);
        i += m[0].length;
      } else if (ns[i] === ".") {
        i += 1;
        while (i < ns.length && /\s/.test(ns[i])) i += 1;
        const m = /^([A-Za-z_$][\w$]*)/.exec(ns.slice(i));
        if (!m) return null;
        props.push(m[1]);
        i += m[0].length;
      } else if (ns[i] === "[") {
        const close = readBalanced(rs, i, "[", "]");
        if (close < 0) return null;
        const key = evalStringConcat(rs.slice(i + 1, close));
        if (key === null) return null;
        props.push(key);
        i = close + 1;
      } else {
        return null;
      }
    }
    return { root, props };
  }

  function isBaseStatusExpr(noStr, raw = noStr) {
    const [ns, rs] = trimSlice(noStr, raw);
    if (!ns) return false;
    const chain = parseCoercionMemberChain(ns, rs);
    if (!chain) return false;
    if (chain.props.length === 0) return statusVars.has(chain.root);
    const last = chain.props[chain.props.length - 1];
    return last === "status" || last === "statusCode";
  }

  function isCoercionCallee(noStr, raw, depth = 0) {
    if (depth > 8) return null;
    const [ns, rs] = trimSlice(noStr, raw);
    if (!ns) return null;
    if (ns.startsWith("(") && readBalanced(rs, 0, "(", ")") === rs.length - 1) {
      const innerNs = ns.slice(1, -1);
      const innerRs = rs.slice(1, -1);
      const seqNs = splitTopLevelChar(innerNs, ",");
      if (seqNs.length > 1) {
        const seqRs = splitTopLevelChar(innerRs, ",");
        return isCoercionCallee(seqNs[seqNs.length - 1], seqRs[seqRs.length - 1], depth + 1);
      }
      return isCoercionCallee(innerNs, innerRs, depth + 1);
    }
    const chain = parseCoercionMemberChain(ns, rs);
    if (!chain) return null;
    let { root, props } = chain;
    if (GLOBAL_ROOTS.has(root)) {
      let idx = 0;
      while (idx < props.length && GLOBAL_ROOTS.has(props[idx])) idx += 1;
      if (idx >= props.length) return null;
      root = props[idx];
      props = props.slice(idx + 1);
    }
    let callMode = "direct";
    if (props.length >= 1 && (props[props.length - 1] === "call" || props[props.length - 1] === "apply")) {
      callMode = props[props.length - 1];
      props = props.slice(0, -1);
    }
    if (props.length === 0 && (COERCION_WRAPPERS.has(root) || coercionFnAliases.has(root))) {
      return callMode;
    }
    if (props.length === 1 && root === "Number" && (props[0] === "parseInt" || props[0] === "parseFloat")) {
      return callMode;
    }
    if (props.length === 1 && root === "Math" && (props[0] === "floor" || props[0] === "trunc")) {
      return callMode;
    }
    return null;
  }

  function splitTopLevelBitwiseZero(ns, rs) {
    let depthParen = 0;
    let depthBracket = 0;
    let depthBrace = 0;
    for (let i = ns.length - 1; i >= 0; i--) {
      const c = ns[i];
      if (c === ")") depthParen += 1;
      else if (c === "(") depthParen -= 1;
      else if (c === "]") depthBracket += 1;
      else if (c === "[") depthBracket -= 1;
      else if (c === "}") depthBrace += 1;
      else if (c === "{") depthBrace -= 1;
      else if (depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
        if (c === "|" && ns[i - 1] !== "|" && ns[i + 1] !== "|") {
          const rhsNs = ns.slice(i + 1);
          if (evalConstNumber(rhsNs) === 0) return [ns.slice(0, i), rs.slice(0, i)];
        } else if (c === ">" && ns[i - 1] === ">" && ns[i - 2] === ">" && ns[i - 3] !== ">" && ns[i + 1] !== ">") {
          const rhsNs = ns.slice(i + 1);
          if (evalConstNumber(rhsNs) === 0) return [ns.slice(0, i - 2), rs.slice(0, i - 2)];
        }
      }
    }
    return null;
  }

  function isValueOfMember(ns, rs) {
    const [tns, trs] = trimSlice(ns, rs);
    const chain = parseCoercionMemberChain(tns, trs);
    if (chain && chain.props.length >= 1 && chain.props[chain.props.length - 1] === "valueOf") {
      return true;
    }
    return /^(?:\?\.|\.)\s*valueOf$/.test(tns);
  }

  function isWrappedStatusExpr(exprNoStrings, exprCode = exprNoStrings) {
    let [ns, rs] = trimSlice(exprNoStrings, exprCode);
    for (let depth = 0; depth < 8; depth++) {
      if (isBaseStatusExpr(ns, rs)) return true;
      if (ns.startsWith("(") && readBalanced(rs, 0, "(", ")") === rs.length - 1) {
        const innerNs = ns.slice(1, -1);
        const innerRs = rs.slice(1, -1);
        const seqNs = splitTopLevelChar(innerNs, ",");
        const seqRs = splitTopLevelChar(innerRs, ",");
        [ns, rs] = trimSlice(seqNs[seqNs.length - 1], seqRs[seqRs.length - 1]);
        continue;
      }
      if (ns.startsWith("+") && !ns.startsWith("++")) {
        [ns, rs] = trimSlice(ns.slice(1), rs.slice(1));
        continue;
      }
      const bw = splitTopLevelBitwiseZero(ns, rs);
      if (bw) {
        [ns, rs] = trimSlice(bw[0], bw[1]);
        continue;
      }
      if (ns.endsWith(")")) {
        const openIdx = findMatchingOpenParen(ns, ns.length - 1);
        if (openIdx > 0) {
          let calleeEnd = openIdx;
          let p = calleeEnd - 1;
          while (p >= 0 && /\s/.test(ns[p])) p -= 1;
          if (p >= 1 && ns[p] === "." && ns[p - 1] === "?") calleeEnd = p - 1;
          const calleeNs = ns.slice(0, calleeEnd);
          const calleeRs = rs.slice(0, calleeEnd);
          const innerArgNs = ns.slice(openIdx + 1, -1).trim();
          if (innerArgNs === "") {
            const valM = /(?:\?\.|\.)\s*valueOf\s*$/.exec(calleeNs);
            const brkM = /(?:\?\.)?\s*\[\s*["'`]valueOf["'`]\s*\]\s*$/.exec(calleeRs);
            const cutLen = valM ? valM[0].length : brkM ? brkM[0].length : 0;
            if (cutLen > 0) {
              const recvEnd = calleeRs.length - cutLen;
              [ns, rs] = trimSlice(calleeNs.slice(0, recvEnd), calleeRs.slice(0, recvEnd));
              continue;
            }
          }
          const callMode = isCoercionCallee(calleeNs, calleeRs);
          if (callMode) {
            const argsNs = splitTopLevelChar(ns.slice(openIdx + 1, -1), ",");
            const argsRs = splitTopLevelChar(rs.slice(openIdx + 1, -1), ",");
            if (callMode === "direct" && argsNs.length >= 1) {
              [ns, rs] = trimSlice(argsNs[0], argsRs[0]);
              continue;
            }
            if (callMode === "call" && argsNs.length >= 2) {
              [ns, rs] = trimSlice(argsNs[1], argsRs[1]);
              continue;
            }
            if (callMode === "apply" && argsNs.length >= 2) {
              const [arrNs, arrRs] = trimSlice(argsNs[1], argsRs[1]);
              if (arrNs.startsWith("[") && readBalanced(arrRs, 0, "[", "]") === arrRs.length - 1) {
                const itemsNs = splitTopLevelChar(arrNs.slice(1, -1), ",");
                const itemsRs = splitTopLevelChar(arrRs.slice(1, -1), ",");
                if (itemsNs.length >= 1) {
                  [ns, rs] = trimSlice(itemsNs[0], itemsRs[0]);
                  continue;
                }
              }
            }
          }
        }
      }
      break;
    }
    return false;
  }

  // Collect coercion function aliases, coerced status vars, and destructured status aliases (fixed-point)
  const declarators = collectVarDeclarators(code, codeNoStrings);
  for (let pass = 0; pass < 6; pass++) {
    let changed = false;
    for (const d of declarators) {
      if (/^[A-Za-z_$][\w$]*$/.test(d.lhs)) {
        if (isCoercionCallee(d.rhsNoStrings, d.rhs) === "direct" && !coercionFnAliases.has(d.lhs)) {
          coercionFnAliases.add(d.lhs);
          changed = true;
        }
        if (isWrappedStatusExpr(d.rhsNoStrings, d.rhs) && !statusVars.has(d.lhs)) {
          statusVars.add(d.lhs);
          changed = true;
        }
      } else if (d.lhs.startsWith("{") && d.lhs.endsWith("}")) {
        const rhsChain = parseCoercionMemberChain(d.rhsNoStrings, d.rhs);
        let rhsRoot = rhsChain ? rhsChain.root : null;
        let rhsProps = rhsChain ? rhsChain.props : [];
        if (rhsRoot && GLOBAL_ROOTS.has(rhsRoot)) {
          let gIdx = 0;
          while (gIdx < rhsProps.length && GLOBAL_ROOTS.has(rhsProps[gIdx])) gIdx += 1;
          rhsRoot = gIdx < rhsProps.length ? rhsProps[gIdx] : null;
          rhsProps = gIdx < rhsProps.length ? rhsProps.slice(gIdx + 1) : [];
        }
        for (const entry of parseDestructureEntries(d.lhs.slice(1, -1))) {
          if (!/^[A-Za-z_$][\w$]*$/.test(entry.bindingRaw)) continue;
          if (
            (entry.keyName === "status" || entry.keyName === "statusCode") &&
            !statusVars.has(entry.bindingRaw)
          ) {
            statusVars.add(entry.bindingRaw);
            changed = true;
          } else if (
            rhsProps.length === 0 &&
            ((rhsRoot === "Number" && (entry.keyName === "parseInt" || entry.keyName === "parseFloat")) ||
              (rhsRoot === "Math" && (entry.keyName === "floor" || entry.keyName === "trunc")) ||
              (rhsChain && GLOBAL_ROOTS.has(rhsChain.root) && rhsRoot === null && rhsProps.length === 0 && COERCION_WRAPPERS.has(entry.keyName))) &&
            !coercionFnAliases.has(entry.bindingRaw)
          ) {
            coercionFnAliases.add(entry.bindingRaw);
            changed = true;
          }
        }
      }
    }
    if (!changed) break;
  }

  function findMemberChainStart(textNoStrings, endPos) {
    let pos = endPos;
    let segments = 0;
    while (pos > 0) {
      let j = pos - 1;
      while (j >= 0 && /\s/.test(textNoStrings[j])) j -= 1;
      if (j < 0) break;
      const wasBracket = textNoStrings[j] === "]";
      let segStart = -1;
      if (wasBracket) {
        segStart = findMatchingOpenBracket(textNoStrings, j);
        if (segStart < 0) return -2;
      } else if (textNoStrings[j] === ")") {
        segStart = findMatchingOpenParen(textNoStrings, j);
        if (segStart < 0) return -2;
        let p = segStart - 1;
        while (p >= 0 && /\s/.test(textNoStrings[p])) p -= 1;
        if (
          p >= 0 &&
          (textNoStrings[p] === "]" ||
            textNoStrings[p] === ")" ||
            textNoStrings[p] === "}" ||
            textNoStrings[p] === ".")
        ) {
          return -2;
        }
        if (p >= 0 && /[\w$]/.test(textNoStrings[p])) {
          let pk = p;
          while (pk >= 0 && /[\w$]/.test(textNoStrings[pk])) pk -= 1;
          const prevIdent = textNoStrings.slice(pk + 1, p + 1);
          if (prevIdent && !PAREN_PREFIX_KEYWORDS.has(prevIdent)) return -2;
        }
      } else if (/[\w$]/.test(textNoStrings[j])) {
        let k = j;
        while (k >= 0 && /[\w$]/.test(textNoStrings[k])) k -= 1;
        segStart = k + 1;
      } else {
        return segments > 0 ? -2 : -1;
      }
      segments += 1;
      pos = segStart;
      let m = pos - 1;
      while (m >= 0 && /\s/.test(textNoStrings[m])) m -= 1;
      if (m >= 1 && textNoStrings[m] === "." && textNoStrings[m - 1] === "?") {
        pos = m - 1;
        continue;
      }
      if (m >= 0 && textNoStrings[m] === ".") {
        pos = m;
        continue;
      }
      if (wasBracket && m >= 0 && /[\w$)\]]/.test(textNoStrings[m])) {
        pos = m + 1;
        continue;
      }
      break;
    }
    return segments > 0 ? pos : -1;
  }

  function readWrappedTargetBefore(textNoStrings, textRaw, endIdx, depth = 0) {
    if (depth > 6) return { expr: "", rawExpr: "", startIdx: endIdx };
    let i = endIdx - 1;
    while (i >= 0 && /\s/.test(textNoStrings[i])) i -= 1;
    if (i < 0) return { expr: "", rawExpr: "", startIdx: endIdx };
    if (textNoStrings[i] === ")") {
      const openIdx = findMatchingOpenParen(textNoStrings, i);
      if (openIdx < 0) return { expr: "", rawExpr: "", startIdx: endIdx };
      const innerEmpty = textNoStrings.slice(openIdx + 1, i).trim() === "";
      let startIdx = openIdx;
      let j = openIdx - 1;
      while (j >= 0 && /\s/.test(textNoStrings[j])) j -= 1;
      let hasOptCall = false;
      let calleeEnd = j + 1;
      if (j >= 1 && textNoStrings[j] === "." && textNoStrings[j - 1] === "?") {
        hasOptCall = true;
        j -= 2;
        while (j >= 0 && /\s/.test(textNoStrings[j])) j -= 1;
        calleeEnd = j + 1;
      }
      if (innerEmpty) {
        const prefixRs = textRaw.slice(0, calleeEnd);
        const prefixNs = textNoStrings.slice(0, calleeEnd);
        const valM = /(?:\?\.|\.)\s*valueOf\s*$/.exec(prefixNs);
        const brkM = /(?:\?\.)?\s*\[\s*["'`]valueOf["'`]\s*\]\s*$/.exec(prefixRs);
        const cut = valM ? valM[0].length : brkM ? brkM[0].length : 0;
        if (cut > 0) {
          const recv = readWrappedTargetBefore(textNoStrings, textRaw, calleeEnd - cut, depth + 1);
          if (recv.expr) {
            return {
              expr: textNoStrings.slice(recv.startIdx, i + 1),
              rawExpr: textRaw.slice(recv.startIdx, i + 1),
              startIdx: recv.startIdx,
            };
          }
        }
      }
      const calleeStart = findMemberChainStart(textNoStrings, calleeEnd);
      if (calleeStart >= 0) {
        const calleeNs = textNoStrings.slice(calleeStart, calleeEnd);
        const calleeRs = textRaw.slice(calleeStart, calleeEnd);
        if (isCoercionCallee(calleeNs, calleeRs) || isValueOfMember(calleeNs, calleeRs)) {
          startIdx = calleeStart;
        } else if (hasOptCall || !PAREN_PREFIX_KEYWORDS.has(calleeNs.trim())) {
          return { expr: "", rawExpr: "", startIdx: endIdx };
        }
      } else if (
        calleeStart === -2 ||
        hasOptCall ||
        (j >= 0 &&
          (textNoStrings[j] === "]" ||
            textNoStrings[j] === ")" ||
            textNoStrings[j] === "}" ||
            textNoStrings[j] === "."))
      ) {
        return { expr: "", rawExpr: "", startIdx: endIdx };
      }
      return {
        expr: textNoStrings.slice(startIdx, i + 1),
        rawExpr: textRaw.slice(startIdx, i + 1),
        startIdx,
      };
    }
    const chainStart = findMemberChainStart(textNoStrings, i + 1);
    if (chainStart >= 0) {
      const exprNs = textNoStrings.slice(chainStart, i + 1);
      if (evalConstNumber(exprNs) === 0) {
        let k = chainStart - 1;
        while (k >= 0 && /\s/.test(textNoStrings[k])) k -= 1;
        if (
          k >= 2 &&
          textNoStrings[k] === ">" &&
          textNoStrings[k - 1] === ">" &&
          textNoStrings[k - 2] === ">" &&
          textNoStrings[k - 3] !== ">"
        ) {
          const lhsTarget = readWrappedTargetBefore(textNoStrings, textRaw, k - 2, depth + 1);
          if (lhsTarget.expr) {
            return {
              expr: textNoStrings.slice(lhsTarget.startIdx, i + 1),
              rawExpr: textRaw.slice(lhsTarget.startIdx, i + 1),
              startIdx: lhsTarget.startIdx,
            };
          }
        }
      }
      return {
        expr: exprNs,
        rawExpr: textRaw.slice(chainStart, i + 1),
        startIdx: chainStart,
      };
    }
    return { expr: "", rawExpr: "", startIdx: endIdx };
  }

  function readWrappedTargetAfter(textNoStrings, textRaw, startIdx) {
    let i = startIdx;
    while (i < textNoStrings.length && /\s/.test(textNoStrings[i])) i += 1;
    if (i >= textNoStrings.length) return { expr: "", rawExpr: "", endIdx: startIdx };
    if (textNoStrings[i] === "+" && textNoStrings[i + 1] !== "+") {
      const inner = readWrappedTargetAfter(textNoStrings, textRaw, i + 1);
      return {
        expr: inner.expr ? textNoStrings.slice(i, inner.endIdx) : "",
        rawExpr: inner.rawExpr ? textRaw.slice(i, inner.endIdx) : "",
        endIdx: inner.endIdx,
      };
    }
    let p = i;
    if (textNoStrings[p] === "(") {
      const closeIdx = readBalanced(textNoStrings, p, "(", ")");
      if (closeIdx < 0) return { expr: "", rawExpr: "", endIdx: startIdx };
      p = closeIdx + 1;
    } else if (/[\w$]/.test(textNoStrings[p])) {
      while (p < textNoStrings.length && /[\w$]/.test(textNoStrings[p])) p += 1;
    } else {
      return { expr: "", rawExpr: "", endIdx: startIdx };
    }
    while (p < textNoStrings.length) {
      let q = p;
      while (q < textNoStrings.length && /\s/.test(textNoStrings[q])) q += 1;
      if (textNoStrings[q] === "?" && textNoStrings[q + 1] === ".") {
        q += 2;
        while (q < textNoStrings.length && /\s/.test(textNoStrings[q])) q += 1;
        if (textNoStrings[q] === "(") break;
        if (textNoStrings[q] === "[") {
          const closeB = readBalanced(textNoStrings, q, "[", "]");
          if (closeB < 0) break;
          p = closeB + 1;
          continue;
        }
        const m = /^[A-Za-z_$][\w$]*/.exec(textNoStrings.slice(q));
        if (!m) break;
        p = q + m[0].length;
      } else if (textNoStrings[q] === ".") {
        q += 1;
        while (q < textNoStrings.length && /\s/.test(textNoStrings[q])) q += 1;
        const m = /^[A-Za-z_$][\w$]*/.exec(textNoStrings.slice(q));
        if (!m) break;
        p = q + m[0].length;
      } else if (textNoStrings[q] === "[") {
        const closeB = readBalanced(textNoStrings, q, "[", "]");
        if (closeB < 0) break;
        p = closeB + 1;
      } else {
        break;
      }
    }
    let callOpen = p;
    while (callOpen < textNoStrings.length && /\s/.test(textNoStrings[callOpen])) callOpen += 1;
    let isCall = false;
    if (textNoStrings[callOpen] === "?" && textNoStrings[callOpen + 1] === ".") {
      let afterOpt = callOpen + 2;
      while (afterOpt < textNoStrings.length && /\s/.test(textNoStrings[afterOpt])) afterOpt += 1;
      if (textNoStrings[afterOpt] === "(") {
        callOpen = afterOpt;
        isCall = true;
      }
    } else if (textNoStrings[callOpen] === "(") {
      isCall = true;
    }
    let endIdx = p;
    if (isCall) {
      const closeCall = readBalanced(textNoStrings, callOpen, "(", ")");
      if (closeCall >= 0) endIdx = closeCall + 1;
    }
    // Absorb chained .valueOf() / ?.valueOf() / ["valueOf"]() calls
    for (let step = 0; step < 4; step++) {
      const restNs = textNoStrings.slice(endIdx);
      const restRs = textRaw.slice(endIdx);
      const valM = /^\s*(?:\?\.|\.)\s*valueOf\s*(?:\?\.)?\(\s*\)/.exec(restNs);
      const brkM = /^\s*(?:\?\.)?\s*\[\s*["'`]valueOf["'`]\s*\]\s*(?:\?\.)?\(\s*\)/.exec(restRs);
      if (valM) endIdx += valM[0].length;
      else if (brkM) endIdx += brkM[0].length;
      else break;
    }
    // Absorb unparenthesized `>>> 0` since `>>>` binds tighter than `<`, `<=`, `>`, `>=`, `!=`, `!==`
    const shiftM = /^\s*>>>\s*(0(?:[n])?|0x0+|0b0+|0o0+)(?![\w$])/.exec(textNoStrings.slice(endIdx));
    if (shiftM) endIdx += shiftM[0].length;
    return {
      expr: textNoStrings.slice(i, endIdx),
      rawExpr: textRaw.slice(i, endIdx),
      endIdx,
    };
  }

  function readRhsExpr(text, startIdx) {
    let i = startIdx;
    let depthParen = 0;
    while (i < text.length) {
      const c = text[i];
      const next = text[i + 1];
      if (c === "(") depthParen += 1;
      else if (c === ")") {
        if (depthParen === 0) break;
        depthParen -= 1;
      } else if (depthParen === 0) {
        if (",;]}\n?:".includes(c) || c === "=" || c === "!" || c === "<" || c === ">") break;
        if ((c === "&" && next === "&") || (c === "|" && next === "|")) break;
      }
      i += 1;
    }
    return { expr: text.slice(startIdx, i), endIdx: i };
  }

  function readLhsExpr(text, endIdx) {
    let i = endIdx - 1;
    let depthParen = 0;
    while (i >= 0) {
      const c = text[i];
      if (c === ")") depthParen += 1;
      else if (c === "(") {
        if (depthParen === 0) break;
        depthParen -= 1;
      } else if (
        depthParen === 0 &&
        !/[0-9a-fA-FxXbBoO_.+\-*/\s]/.test(c) &&
        !(c === "n" && i > 0 && /[0-9a-fA-F_]/.test(text[i - 1]))
      ) {
        break;
      }
      i -= 1;
    }
    const startIdx = i + 1;
    const raw = text.slice(startIdx, endIdx);
    const trimmed = raw.trimStart();
    if (trimmed.startsWith("(")) {
      const openPos = startIdx + (raw.length - trimmed.length);
      let prev = openPos - 1;
      while (prev >= 0 && /\s/.test(text[prev])) prev -= 1;
      if (prev >= 0 && /[A-Za-z0-9_$]/.test(text[prev])) {
        return { expr: "", startIdx: endIdx };
      }
    }
    return { expr: raw, startIdx };
  }

  function isVacuousComparison(op, num, statusOnLeft) {
    if (statusOnLeft) {
      if (op === "<") return num >= 499;
      if (op === "<=") return num >= 498;
      if (op === "!==" || op === "!=") return num === 500;
    } else {
      if (op === ">") return num >= 499;
      if (op === ">=") return num >= 498;
      if (op === "!==" || op === "!=") return num === 500;
    }
    return false;
  }

  function isSoleNegatedComparison(text, compStart, compEnd) {
    let s = compStart;
    let e = compEnd;
    let totalBangs = 0;
    while (true) {
      let left = s - 1;
      while (left >= 0 && /\s/.test(text[left])) left -= 1;
      if (left < 0 || text[left] !== "(") return totalBangs % 2 === 1;
      const close = readBalanced(text, left, "(", ")");
      if (close < 0) return totalBangs % 2 === 1;
      let right = e;
      while (right < text.length && /\s/.test(text[right])) right += 1;
      if (right !== close) return totalBangs % 2 === 1;
      let bangIdx = left - 1;
      let nextStart = left;
      while (bangIdx >= 0 && (text[bangIdx] === "!" || /\s/.test(text[bangIdx]))) {
        if (text[bangIdx] === "!") {
          totalBangs += 1;
          nextStart = bangIdx;
        }
        bangIdx -= 1;
      }
      s = nextStart;
      e = close + 1;
    }
  }

  // `status < N`, `status <= N`, `status !== N`, `status != N` (including wrapped targets)
  const rightOpRe = /!==|!=|<=|</g;
  for (const m of codeNoStrings.matchAll(rightOpRe)) {
    const op = m[0];
    const opIdx = m.index ?? 0;
    const opEnd = opIdx + op.length;
    if (op === "<" && (codeNoStrings[opIdx - 1] === "<" || codeNoStrings[opEnd] === "<" || codeNoStrings[opEnd] === "=")) {
      continue;
    }
    const lhs = readWrappedTargetBefore(codeNoStrings, code, opIdx);
    if (!lhs.expr || !isWrappedStatusExpr(lhs.expr, lhs.rawExpr)) continue;
    const rhs = readRhsExpr(codeNoStrings, opEnd);
    const val = evalConstNumber(rhs.expr);
    if (val !== null && isVacuousComparison(op, val, true)) {
      if (isSoleNegatedComparison(codeNoStrings, lhs.startIdx, rhs.endIdx)) continue;
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, lhs.startIdx),
        rule: "vacuous status<500",
        snippet: code.slice(lhs.startIdx, rhs.endIdx).trim(),
      });
    }
  }

  // `N > status`, `N >= status`, `N !== status`, `N != status` (including wrapped targets)
  const leftOpRe = /!==|!=|>=|>/g;
  for (const m of codeNoStrings.matchAll(leftOpRe)) {
    const op = m[0];
    const opIdx = m.index ?? 0;
    const opEnd = opIdx + op.length;
    if (
      op === ">" &&
      (codeNoStrings[opIdx - 1] === "=" ||
        codeNoStrings[opIdx - 1] === ">" ||
        codeNoStrings[opEnd] === ">" ||
        codeNoStrings[opEnd] === "=")
    ) {
      continue;
    }
    const rhs = readWrappedTargetAfter(codeNoStrings, code, opEnd);
    if (!rhs.expr || !isWrappedStatusExpr(rhs.expr, rhs.rawExpr)) continue;
    const lhs = readLhsExpr(codeNoStrings, opIdx);
    const val = evalConstNumber(lhs.expr);
    if (val !== null && isVacuousComparison(op, val, false)) {
      if (isSoleNegatedComparison(codeNoStrings, lhs.startIdx, rhs.endIdx)) continue;
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, lhs.startIdx),
        rule: "vacuous status<500",
        snippet: code.slice(lhs.startIdx, rhs.endIdx).trim(),
      });
    }
  }

  // `!(res.status >= 500)`, `!(res.status === 500)`, `!(500 <= res.status)`, `!(res.status > 499)`, etc.
  const negParenSeen = new Set();
  const negParenRe = /!\s*\(/g;
  for (const m of codeNoStrings.matchAll(negParenRe)) {
    const idx = m.index ?? 0;
    const openIdx = codeNoStrings.indexOf("(", idx);
    const closeIdx = readBalanced(codeNoStrings, openIdx, "(", ")");
    if (closeIdx < 0) continue;
    // Walk outward across enclosing sole-operand parens counting total `!` parity (mirrors isSoleNegatedComparison)
    let totalBangs = 0;
    let s = openIdx;
    let e = closeIdx + 1;
    let outerStart = idx;
    let outerEnd = closeIdx + 1;
    let outerBangIdx = idx;
    while (outerBangIdx >= 0 && (codeNoStrings[outerBangIdx] === "!" || /\s/.test(codeNoStrings[outerBangIdx]))) {
      if (codeNoStrings[outerBangIdx] === "!") {
        totalBangs += 1;
        s = outerBangIdx;
        outerStart = outerBangIdx;
      }
      outerBangIdx -= 1;
    }
    while (true) {
      let left = s - 1;
      while (left >= 0 && /\s/.test(codeNoStrings[left])) left -= 1;
      if (left < 0 || codeNoStrings[left] !== "(") break;
      const encClose = readBalanced(codeNoStrings, left, "(", ")");
      if (encClose < 0) break;
      let right = e;
      while (right < codeNoStrings.length && /\s/.test(codeNoStrings[right])) right += 1;
      if (right !== encClose) break;
      let bangIdx = left - 1;
      let nextStart = left;
      while (bangIdx >= 0 && (codeNoStrings[bangIdx] === "!" || /\s/.test(codeNoStrings[bangIdx]))) {
        if (codeNoStrings[bangIdx] === "!") {
          totalBangs += 1;
          nextStart = bangIdx;
        }
        bangIdx -= 1;
      }
      s = nextStart;
      e = encClose + 1;
      outerStart = nextStart;
      outerEnd = encClose + 1;
    }
    // Unwrap redundant inner sole-operand parens and leading `!` wrapping a sole-operand paren group
    let innerStart = openIdx + 1;
    let innerEnd = closeIdx;
    let innerBangs = 0;
    while (innerStart < innerEnd) {
      while (innerStart < innerEnd && /\s/.test(codeNoStrings[innerStart])) innerStart += 1;
      while (innerEnd > innerStart && /\s/.test(codeNoStrings[innerEnd - 1])) innerEnd -= 1;
      if (codeNoStrings[innerStart] === "!") {
        let p = innerStart;
        let runBangs = 0;
        while (p < innerEnd && (codeNoStrings[p] === "!" || /\s/.test(codeNoStrings[p]))) {
          if (codeNoStrings[p] === "!") runBangs += 1;
          p += 1;
        }
        if (p < innerEnd && codeNoStrings[p] === "(" && readBalanced(codeNoStrings, p, "(", ")") === innerEnd - 1) {
          innerBangs += runBangs;
          innerStart = p + 1;
          innerEnd -= 1;
          continue;
        }
        break;
      }
      if (
        codeNoStrings[innerStart] === "(" &&
        readBalanced(codeNoStrings, innerStart, "(", ")") === innerEnd - 1
      ) {
        innerStart += 1;
        innerEnd -= 1;
        continue;
      }
      break;
    }
    if ((totalBangs + innerBangs) % 2 === 0) continue;
    const spanKey = `${innerStart}:${innerEnd}`;
    if (negParenSeen.has(spanKey)) continue;
    const [innerNs, innerRs] = trimSlice(codeNoStrings.slice(innerStart, innerEnd), code.slice(innerStart, innerEnd));
    if (!innerNs) continue;
    let depthP = 0;
    let depthB = 0;
    let depthC = 0;
    let hasLogical = false;
    let found = null;
    for (let i = 0; i < innerNs.length; i++) {
      const c = innerNs[i];
      if (c === "(") depthP += 1;
      else if (c === ")") depthP -= 1;
      else if (c === "[") depthB += 1;
      else if (c === "]") depthB -= 1;
      else if (c === "{") depthC += 1;
      else if (c === "}") depthC -= 1;
      else if (depthP === 0 && depthB === 0 && depthC === 0) {
        if (
          (c === "&" && innerNs[i + 1] === "&") ||
          (c === "|" && innerNs[i + 1] === "|") ||
          (c === "?" && innerNs[i + 1] !== ".") ||
          c === ","
        ) {
          hasLogical = true;
          break;
        }
        if (innerNs.startsWith("===", i)) {
          found = { op: "===", start: i, end: i + 3 };
          break;
        }
        if (innerNs.startsWith("==", i) && innerNs[i - 1] !== "=") {
          found = { op: "==", start: i, end: i + 2 };
          break;
        }
        if (innerNs.startsWith(">=", i)) {
          found = { op: ">=", start: i, end: i + 2 };
          break;
        }
        if (innerNs.startsWith("<=", i)) {
          found = { op: "<=", start: i, end: i + 2 };
          break;
        }
        if (c === ">" && innerNs[i - 1] !== ">" && innerNs[i + 1] !== ">" && innerNs[i - 1] !== "=") {
          found = { op: ">", start: i, end: i + 1 };
          break;
        }
        if (c === "<" && innerNs[i - 1] !== "<" && innerNs[i + 1] !== "<") {
          found = { op: "<", start: i, end: i + 1 };
          break;
        }
      }
    }
    if (hasLogical || !found) continue;
    negParenSeen.add(spanKey);
    const [aNs, aRs] = trimSlice(innerNs.slice(0, found.start), innerRs.slice(0, found.start));
    const [bNs, bRs] = trimSlice(innerNs.slice(found.end), innerRs.slice(found.end));
    const aIsStatus = isWrappedStatusExpr(aNs, aRs);
    const bIsStatus = isWrappedStatusExpr(bNs, bRs);
    const negOpMap = { "===": "!==", "==": "!=", ">=": "<", ">": "<=", "<=": ">", "<": ">=" };
    const negOp = negOpMap[found.op];
    if (aIsStatus) {
      const val = evalConstNumber(bNs);
      if (val !== null && isVacuousComparison(negOp, val, true)) {
        violations.push({
          file: filePath,
          line: lineAt(codeNoStrings, outerStart),
          rule: "vacuous status<500",
          snippet: code.slice(outerStart, outerEnd).trim(),
        });
      }
    } else if (bIsStatus) {
      const val = evalConstNumber(aNs);
      if (val !== null && isVacuousComparison(negOp, val, false)) {
        violations.push({
          file: filePath,
          line: lineAt(codeNoStrings, outerStart),
          rule: "vacuous status<500",
          snippet: code.slice(outerStart, outerEnd).trim(),
        });
      }
    }
  }

  // `notEqual` / `notStrictEqual` / `notDeepEqual` (with strict 500 check, never matching 5000!)
  const notEqRe = /\bnot(?:Strict|Deep)?Equal\s*\(/g;
  for (const m of codeNoStrings.matchAll(notEqRe)) {
    const idx = m.index ?? 0;
    const openIdx = codeNoStrings.indexOf("(", idx);
    const closeIdx = readBalanced(codeNoStrings, openIdx, "(", ")");
    if (closeIdx < 0) continue;
    const argsNs = splitTopLevelChar(codeNoStrings.slice(openIdx + 1, closeIdx), ",");
    const argsRs = splitTopLevelChar(code.slice(openIdx + 1, closeIdx), ",");
    if (argsNs.length < 2) continue;
    const a = argsNs[0].trim();
    const b = argsNs[1].trim();
    const aRaw = argsRs[0].trim();
    const bRaw = argsRs[1].trim();
    const aIsStatus = isWrappedStatusExpr(a, aRaw);
    const bIsStatus = isWrappedStatusExpr(b, bRaw);
    const aVal = aIsStatus ? null : evalConstNumber(a);
    const bVal = bIsStatus ? null : evalConstNumber(b);
    if ((aIsStatus && bVal === 500) || (bIsStatus && aVal === 500)) {
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, idx),
        rule: "vacuous status<500",
        snippet: code.slice(idx, closeIdx + 1),
      });
    }
  }

  // `Math.floor(status / 100) !== 5` (or Math.trunc, !=, reversed, aliases, wrapped targets)
  const mathFloorRe = /\bMath\.(?:floor|trunc)\s*\(/g;
  for (const m of codeNoStrings.matchAll(mathFloorRe)) {
    const idx = m.index ?? 0;
    const openIdx = codeNoStrings.indexOf("(", idx);
    const closeIdx = readBalanced(codeNoStrings, openIdx, "(", ")");
    if (closeIdx < 0) continue;
    const innerNs = codeNoStrings.slice(openIdx + 1, closeIdx);
    const innerRs = code.slice(openIdx + 1, closeIdx);
    const slashIdx = innerNs.lastIndexOf("/");
    if (slashIdx < 0) continue;
    const denom = innerNs.slice(slashIdx + 1).trim();
    if (evalConstNumber(denom) !== 100) continue;
    if (!isWrappedStatusExpr(innerNs.slice(0, slashIdx), innerRs.slice(0, slashIdx))) continue;
    const after = codeNoStrings.slice(closeIdx + 1);
    const before = codeNoStrings.slice(0, idx);
    if (/^\s*!==?\s*5\b/.test(after) || /\b5\s*!==?\s*$/.test(before)) {
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, idx),
        rule: "vacuous status<500",
        snippet: code.slice(idx, closeIdx + 1),
      });
    }
  }

  // `![500, 502].includes(res.status)` and `![500, 502]?.includes?.(res?.["status"])`
  const inclRe = /!\s*\[/g;
  for (const m of codeNoStrings.matchAll(inclRe)) {
    const idx = m.index ?? 0;
    const arrOpen = codeNoStrings.indexOf("[", idx);
    const arrClose = readBalanced(codeNoStrings, arrOpen, "[", "]");
    if (arrClose < 0) continue;
    const prop = readMemberPropAfter(code, arrClose + 1);
    if (!prop || prop.prop !== "includes") continue;
    let callOpen = prop.endIdx;
    while (callOpen < codeNoStrings.length && /\s/.test(codeNoStrings[callOpen])) callOpen += 1;
    if (codeNoStrings[callOpen] === "?" && codeNoStrings[callOpen + 1] === ".") {
      callOpen += 2;
      while (callOpen < codeNoStrings.length && /\s/.test(codeNoStrings[callOpen])) callOpen += 1;
    }
    if (codeNoStrings[callOpen] !== "(") continue;
    const callClose = readBalanced(codeNoStrings, callOpen, "(", ")");
    if (callClose < 0) continue;
    const argNs = codeNoStrings.slice(callOpen + 1, callClose);
    const argRs = code.slice(callOpen + 1, callClose);
    if (!isWrappedStatusExpr(argNs, argRs)) continue;
    const items = splitTopLevelChar(codeNoStrings.slice(arrOpen + 1, arrClose), ",");
    const has5xx = items.some((it) => {
      const n = evalConstNumber(it);
      return n !== null && n >= 500 && n <= 599;
    });
    if (has5xx) {
      violations.push({
        file: filePath,
        line: lineAt(codeNoStrings, idx),
        rule: "vacuous status<500",
        snippet: code.slice(idx, callClose + 1).trim(),
      });
    }
  }
}

const BANNED_SOURCE_PATTERNS = [
  {
    name: "test skip/todo/only",
    re: /(?:^|[^\w$.])(?:test|it|describe|nodeTest|ctx\.t|context\.t|t)\s*(?:\?\.|\.)\s*(?:skip|todo|only)\b|(?:^|[^\w$.])(?:test|it|describe|nodeTest|ctx\.t|context\.t|t)\s*\[\s*[A-Za-z_$][\w$]*\s*\]|\b(?:const|let|var)\s*\{[^}]*\b(?:skip|todo|only)\b[^}]*\}\s*=\s*(?:test|it|describe|nodeTest|ctx\.t|context\.t|t)\b|\{[^{}]*(?:^|[{,\s])(?:skip|todo|only)\s*[,}]/g,
    mode: "codeNoStrings",
  },
  {
    name: "test mocking",
    re: /\b(?:mock\.(?:module|fn|method|timers|getter|setter)|t\.mock|vi\.(?:mock|spyOn|fn|doMock)|jest\.(?:mock|spyOn|fn|doMock)|sinon)\b|\b(?:mock\s*\[\s*["'`](?:module|fn|method|timers|getter|setter)["'`]\s*\]|t\s*\[\s*["'`]mock["'`]\s*\]|vi\s*\[\s*["'`](?:mock|spyOn|fn|doMock)["'`]\s*\]|jest\s*\[\s*["'`](?:mock|spyOn|fn|doMock)["'`]\s*\])/g,
    mode: "code",
  },
  {
    name: "in-process http mock server",
    re: /\bcreateServer\s*\(|\bcreateRequire\s*\(/g,
    mode: "code",
    exemptCanonicalSelftest: true,
  },
  {
    name: "unfinished marker",
    re: /\b(?:TODO|FIXME)\b/g,
    mode: "raw",
  },
];

export function auditTestSourceForBans(sourceText, filePath = "") {
  const violations = [];
  const isCanonicalSelftest = filePath !== "" && resolve(filePath) === CANONICAL_SELFTEST_PATH;
  const { code, codeNoStrings } = stripJsCommentsAndRegex(sourceText);

  for (const rule of BANNED_SOURCE_PATTERNS) {
    if (isCanonicalSelftest && rule.exemptCanonicalSelftest) continue;
    const text = rule.mode === "raw" ? sourceText : rule.mode === "codeNoStrings" ? codeNoStrings : code;
    for (const match of text.matchAll(rule.re)) {
      const idx = match.index ?? 0;
      if (rule.mode === "code") {
        const kwOffset = match[0].search(/[A-Za-z_$]/);
        if (!isOutsideString(code, codeNoStrings, idx + (kwOffset >= 0 ? kwOffset : 0))) continue;
      }
      violations.push({
        file: filePath,
        line: lineAt(text, idx),
        rule: rule.name,
        snippet: match[0],
      });
    }
  }
  collectSkipOptionViolations(code, codeNoStrings, filePath, violations);
  if (!isCanonicalSelftest) {
    collectStaticImportAndRequireViolations(code, codeNoStrings, filePath, violations);
    collectDynamicImportViolations(code, codeNoStrings, filePath, violations);
  }
  collectIndirectBypassViolations(code, codeNoStrings, filePath, violations);
  collectEmptyCatchViolations(codeNoStrings, filePath, violations);
  collectVacuousStatusViolations(codeNoStrings, filePath, violations, code);
  return violations;
}
