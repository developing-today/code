/**
 * Rate-limit header parsing, conditional ETag caching, and strict CLI
 * argument parsing (#3352) shared by `scripts/backfill.ts` and tests.
 */

export const DEFAULT_MAX_RATE_LIMIT_WAIT_MS = 120_000;
export const DEFAULT_MAX_POINTER_REPAIRS = 400;

export interface RateLimitInfo {
  remaining: number | null;
  limit: number | null;
  resetEpochSec: number | null;
  retryAfterMs: number | null;
  resource: string | null;
}

const DAY_SHORT = "(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)";
const DAY_LONG = "(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday)";
const MONTH = "(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)";
const TIME_OF_DAY = "\\d{2}:\\d{2}:\\d{2}";
const IMF_FIXDATE_RE = new RegExp(`^${DAY_SHORT}, \\d{2} ${MONTH} \\d{4} ${TIME_OF_DAY} GMT$`);
const RFC850_DATE_RE = new RegExp(`^${DAY_LONG}, \\d{2}-${MONTH}-\\d{2} ${TIME_OF_DAY} GMT$`);
const ASCTIME_DATE_RE = new RegExp(`^${DAY_SHORT} ${MONTH} (?:\\d{2}| \\d) ${TIME_OF_DAY} \\d{4}$`);

/**
 * Parse an HTTP `Retry-After` header (delta-seconds or strict RFC 9110 HTTP-date)
 * into a non-negative millisecond wait. Returns null when absent or invalid.
 */
export function parseRetryAfterMs(headerValue: string | null | undefined, nowMs: number = Date.now()): number | null {
  if (typeof headerValue !== "string") return null;
  const trimmed = headerValue.trim();
  if (!trimmed) return null;
  if (/^\d+$/.test(trimmed)) {
    const seconds = Number(trimmed);
    return Number.isFinite(seconds) && seconds >= 0 ? seconds * 1000 : null;
  }
  // Accept only strict RFC 9110 HTTP-dates before calling V8 Date.parse() so
  // quirks like ".5", "1.", "1 2", "-5", "+10", or "1.5" never parse to 2001.
  let dateStr: string | null = null;
  if (IMF_FIXDATE_RE.test(trimmed) || RFC850_DATE_RE.test(trimmed)) {
    dateStr = trimmed;
  } else if (ASCTIME_DATE_RE.test(trimmed)) {
    dateStr = `${trimmed} GMT`;
  }
  if (dateStr === null) return null;
  const dateMs = Date.parse(dateStr);
  if (!Number.isFinite(dateMs)) return null;
  return Math.max(0, dateMs - nowMs);
}

function parseIntHeader(headers: Headers, name: string): number | null {
  const raw = headers.get(name);
  if (raw === null || raw.trim() === "") return null;
  if (!/^-?\d+$/.test(raw.trim())) return null;
  const n = Number.parseInt(raw.trim(), 10);
  return Number.isFinite(n) ? n : null;
}

export function parseRateLimitInfo(headers: Headers, nowMs: number = Date.now()): RateLimitInfo {
  return {
    remaining: parseIntHeader(headers, "x-ratelimit-remaining"),
    limit: parseIntHeader(headers, "x-ratelimit-limit"),
    resetEpochSec: parseIntHeader(headers, "x-ratelimit-reset"),
    retryAfterMs: parseRetryAfterMs(headers.get("retry-after"), nowMs),
    resource: headers.get("x-ratelimit-resource"),
  };
}

/**
 * Determine how long to wait (ms) for GitHub rate limiting based on HTTP
 * status and response headers. Returns null when no rate-limit sleep is needed.
 */
export function computeRateLimitWaitMs(
  status: number,
  headers: Headers,
  nowMs: number = Date.now(),
  maxWaitMs: number = DEFAULT_MAX_RATE_LIMIT_WAIT_MS,
): number | null {
  const info = parseRateLimitInfo(headers, nowMs);
  const clamp = (ms: number): number => Math.min(Math.max(0, Math.floor(ms)), Math.max(0, Math.floor(maxWaitMs)));

  if (status === 429) {
    if (info.retryAfterMs !== null) return clamp(info.retryAfterMs);
    if (info.resetEpochSec !== null) return clamp(info.resetEpochSec * 1000 - nowMs + 1000);
    return clamp(60_000);
  }

  if (status === 403 && (info.retryAfterMs !== null || info.remaining === 0)) {
    if (info.retryAfterMs !== null) return clamp(info.retryAfterMs);
    if (info.resetEpochSec !== null) return clamp(info.resetEpochSec * 1000 - nowMs + 1000);
    return clamp(60_000);
  }

  // Proactive pause when a successful response reports exhausted budget.
  if ((status >= 200 && status < 300) || status === 304) {
    if (info.remaining === 0 && info.resetEpochSec !== null) {
      const wait = info.resetEpochSec * 1000 - nowMs + 1000;
      return wait > 0 ? clamp(wait) : null;
    }
  }

  return null;
}

export interface EtagCacheEntry<T = unknown> {
  etag: string;
  value: T;
  linkNext?: string | null;
}

/**
 * Conditional HTTP ETag cache for GET requests (`If-None-Match` -> `304`).
 */
export class EtagCache {
  private entries = new Map<string, EtagCacheEntry>();

  get size(): number {
    return this.entries.size;
  }

  getEntry<T = unknown>(url: string): EtagCacheEntry<T> | undefined {
    return this.entries.get(url) as EtagCacheEntry<T> | undefined;
  }

  conditionalHeaders(url: string): Record<string, string> {
    const entry = this.entries.get(url);
    return entry ? { "If-None-Match": entry.etag } : {};
  }

  record<T>(url: string, etag: string | null | undefined, value: T, linkNext?: string | null): void {
    if (typeof etag !== "string" || !etag.trim()) return;
    this.entries.set(url, { etag: etag.trim(), value, linkNext });
  }

  resolveNotModified<T>(url: string): EtagCacheEntry<T> | null {
    return (this.entries.get(url) as EtagCacheEntry<T> | undefined) ?? null;
  }

  toJSON(): Record<string, EtagCacheEntry> {
    const out: Record<string, EtagCacheEntry> = {};
    for (const [k, v] of this.entries.entries()) out[k] = v;
    return out;
  }

  loadJSON(raw: unknown): void {
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return;
    for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
      if (typeof v === "object" && v !== null && !Array.isArray(v)) {
        const obj = v as Record<string, unknown>;
        if (typeof obj.etag === "string" && obj.etag.trim() && "value" in obj) {
          this.entries.set(k, {
            etag: obj.etag.trim(),
            value: obj.value,
            linkNext: typeof obj.linkNext === "string" ? obj.linkNext : obj.linkNext === null ? null : undefined,
          });
        }
      }
    }
  }
}

export interface BackfillCliOptions {
  help: boolean;
  maxPointerRepairs: number;
  maxRateLimitWaitMs: number;
  etagCachePath: string | null;
  repos: string[];
}

export type ParseBackfillArgsResult =
  | { ok: true; options: BackfillCliOptions }
  | { ok: false; error: string };

const REPO_SLUG_RE = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;

function isValidRepoSlug(slug: string): boolean {
  if (!REPO_SLUG_RE.test(slug)) return false;
  const [owner, repo] = slug.split("/");
  return (
    owner !== "." &&
    owner !== ".." &&
    repo !== "." &&
    repo !== ".." &&
    !owner.includes("..") &&
    !repo.includes("..")
  );
}

/**
 * Strict CLI parser for `scripts/backfill.ts` (#3352 contract).
 * Rejects unknown flags, invalid numbers, empty values, and malformed repo slugs
 * before any subprocess, network, or file write step runs.
 */
export function parseBackfillArgs(argv: string[]): ParseBackfillArgsResult {
  let help = false;
  let maxPointerRepairs = DEFAULT_MAX_POINTER_REPAIRS;
  let maxRateLimitWaitMs = DEFAULT_MAX_RATE_LIMIT_WAIT_MS;
  let etagCachePath: string | null = null;
  const repos: string[] = [];

  for (const arg of argv) {
    if (arg === "--help" || arg === "-h") {
      help = true;
      continue;
    }
    if (arg.startsWith("--max-pointer-repairs=")) {
      const raw = arg.slice("--max-pointer-repairs=".length);
      if (!/^\d+$/.test(raw)) {
        return { ok: false, error: `invalid --max-pointer-repairs value: ${raw}` };
      }
      maxPointerRepairs = Number.parseInt(raw, 10);
      continue;
    }
    if (arg.startsWith("--max-rate-limit-wait-ms=")) {
      const raw = arg.slice("--max-rate-limit-wait-ms=".length);
      if (!/^\d+$/.test(raw)) {
        return { ok: false, error: `invalid --max-rate-limit-wait-ms value: ${raw}` };
      }
      maxRateLimitWaitMs = Number.parseInt(raw, 10);
      continue;
    }
    if (arg.startsWith("--etag-cache=")) {
      const raw = arg.slice("--etag-cache=".length).trim();
      if (!raw) {
        return { ok: false, error: "--etag-cache requires a non-empty file path" };
      }
      etagCachePath = raw;
      continue;
    }
    if (arg.startsWith("-")) {
      return { ok: false, error: `unknown flag: ${arg}` };
    }
    if (!isValidRepoSlug(arg)) {
      return { ok: false, error: `invalid repository slug (expected owner/repo): ${arg}` };
    }
    repos.push(arg);
  }

  return {
    ok: true,
    options: { help, maxPointerRepairs, maxRateLimitWaitMs, etagCachePath, repos },
  };
}
