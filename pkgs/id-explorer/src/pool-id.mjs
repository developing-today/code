// Canonical backroom Pool exclusion shared across league, store, queues, and runs.
// Pool is an unranked ambient fixture ("pool_has_no_score") and must never appear
// on leaderboards, snapshots, or scored run projections under any alias or obfuscation.
export const POOL_EXCLUDED_IDS = Object.freeze([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);

export const POOL_SQL_EXCLUDED_LIST = POOL_EXCLUDED_IDS.map((id) => `'${id}'`).join(", ");

const POOL_IDS = new Set(POOL_EXCLUDED_IDS);
const POOL_IDS_FLAT = new Set(POOL_EXCLUDED_IDS.map((id) => id.replace(/-/g, "")));
const POOL_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;
const MAX_PERCENT_DECODE_ROUNDS = 16;

function stripInvisible(text) {
  return text.replace(POOL_FAST_STRIP_RE, "").replace(POOL_STRIP_RE, "");
}

function normalizeInternal(value) {
  if (typeof value !== "string") return { norm: "", residualPercent: false };
  let text = stripInvisible(value);
  for (let i = 0; i < MAX_PERCENT_DECODE_ROUNDS && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripInvisible(decoded);
    } catch {
      break;
    }
  }
  const residualPercent = text.includes("%");
  text = text.replace(POOL_SEP_RE, "-").replace(/^-+|-+$/g, "");
  const norm = stripInvisible(stripInvisible(text.normalize("NFD")).normalize("NFKC"))
    .trim()
    .toLowerCase()
    .replace(POOL_SEP_RE, "-")
    .replace(/^-+|-+$/g, "");
  return { norm, residualPercent };
}

export function normalizePoolToken(value) {
  return normalizeInternal(value).norm;
}

export function isPoolExcluded(value, opts = { failClosedPercent: true }) {
  if (typeof value !== "string") return false;
  const failClosedPercent = opts?.failClosedPercent !== false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  const { norm, residualPercent } = normalizeInternal(value);
  // Fail closed when percent signs survive repeated decoding (e.g. >8x or malformed encoding)
  // in strict ID/token mode. Human display names pass { failClosedPercent: false }.
  if (failClosedPercent && residualPercent) return true;
  return POOL_IDS.has(norm) || POOL_IDS_FLAT.has(norm.replace(/-/g, ""));
}
