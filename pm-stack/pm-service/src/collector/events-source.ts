/**
 * Capture one authoritative aggregator events page into the CF-5d tenant
 * projection (#14970). The page is copied verbatim: events, health,
 * pagination and activity coverage/gaps stay the source's evidence, never a
 * re-derived or fabricated history. Source time becomes projection freshness
 * and receipt time breaks ties between captures of the same source snapshot.
 *
 * This adapter is explicit, not scheduled: it performs one append-only insert
 * per invocation through the events snapshot writer, adds no runtime caller and
 * makes no writes to existing collector/read paths (#14865). Live wiring and
 * deployment still depend on #14969.
 */
import type { AsyncAtomicSqlDb } from "../tenant-store/atomic.ts";
import { landEventsSnapshotAsync } from "./events-snapshot.ts";
import type { CollectorFetch } from "./fetch.ts";

export interface AuthoritativeEventsSource {
  /** The aggregator's authoritative JSON page, e.g. /api/events.json. */
  url: string;
  /** Stable provenance name stored with the snapshot. */
  name: string;
  /** Optional bearer token for the source endpoint. Used only in the request
   * header; never stored in the snapshot, returned, or logged. */
  token?: string;
}

export interface AuthoritativeEventsEnvironment {
  PM_AGGREGATOR_EVENTS_URL?: string;
  PM_AGGREGATOR_EVENTS_TOKEN?: string;
}

/** Resolve the deployed caller's source from environment bindings. A missing
 * URL means capture is not configured (undefined, so the caller skips it);
 * a configured but unusable URL fails before any fetch or write. The token
 * stays a secret binding — this seam never persists or returns it. */
export function authoritativeEventsSourceFromEnvironment(
  env: AuthoritativeEventsEnvironment,
): AuthoritativeEventsSource | undefined {
  const raw = env.PM_AGGREGATOR_EVENTS_URL?.trim();
  if (!raw) return undefined;
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error("PM_AGGREGATOR_EVENTS_URL must be an absolute HTTP(S) URL");
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error("PM_AGGREGATOR_EVENTS_URL must be an absolute HTTP(S) URL");
  }
  const token = env.PM_AGGREGATOR_EVENTS_TOKEN?.trim();
  return { url: parsed.toString(), name: "aggregator-events", ...(token ? { token } : {}) };
}

export interface CaptureAuthoritativeEventsInput {
  db: AsyncAtomicSqlDb;
  fetchFn: CollectorFetch;
  source: AuthoritativeEventsSource;
  now?: () => string;
}

export interface CapturedEventsSnapshot {
  snapshotId: string;
  source: string;
  generatedAt: string;
  recordedAt: string;
}

function normalizedUtcTimestamp(value: unknown, field: string): string {
  if (typeof value !== "string" || !/(?:Z|[+-]\d{2}:\d{2})$/i.test(value)) {
    throw new Error(`${field} must be an ISO-8601 timestamp with an explicit UTC offset`);
  }
  const milliseconds = Date.parse(value);
  if (!Number.isFinite(milliseconds)) throw new Error(`${field} is not a valid timestamp`);
  return new Date(milliseconds).toISOString();
}

/** Fetch and land one authoritative page; a failed or malformed capture
 * writes nothing. The source's opaque cursor stays provenance, not a hosted
 * continuation token. */
export async function captureAuthoritativeEventsPage(
  input: CaptureAuthoritativeEventsInput,
): Promise<CapturedEventsSnapshot> {
  if (!input.source.url.trim()) throw new Error("authoritative events source URL must not be empty");
  if (!input.source.name.trim()) throw new Error("authoritative events source name must not be empty");
  const response = await input.fetchFn(input.source.url, {
    method: "GET",
    headers: {
      Accept: "application/json",
      ...(input.source.token ? { Authorization: `Bearer ${input.source.token}` } : {}),
    },
    signal: AbortSignal.timeout(20_000),
  });
  if (!response.ok) throw new Error(`authoritative events page HTTP ${response.status}`);
  const page: unknown = await response.json();
  if (
    typeof page !== "object" ||
    page === null ||
    Array.isArray(page) ||
    !Array.isArray((page as Record<string, unknown>).events)
  ) {
    throw new Error("authoritative events page must be a JSON object with an events array");
  }
  const pagination = (page as Record<string, unknown>).pagination;
  if (typeof pagination !== "object" || pagination === null || Array.isArray(pagination)) {
    throw new Error("authoritative events page must carry pagination with a source snapshot time");
  }
  const generatedAt = normalizedUtcTimestamp(
    (pagination as Record<string, unknown>).snapshotAt,
    "authoritative events page pagination.snapshotAt",
  );
  // Receipt follows successful body reading/validation, not request start.
  const recordedAt = normalizedUtcTimestamp((input.now ?? (() => new Date().toISOString()))(), "now");
  // Distinct captures can share a millisecond; time alone is not an identity.
  const snapshotId = `events-${recordedAt}-${crypto.randomUUID()}`;
  await landEventsSnapshotAsync(input.db, {
    snapshotId,
    generatedAt,
    source: input.source.name,
    page,
    recordedAt,
  });
  return { snapshotId, source: input.source.name, generatedAt, recordedAt };
}

export interface CaptureConfiguredAuthoritativeEventsInput extends Omit<CaptureAuthoritativeEventsInput, "source"> {
  env: AuthoritativeEventsEnvironment;
}

/** Explicit optional caller for an events capture. Unconfigured source URLs
 * are a clean no-op; configured URLs run the same fetch-and-land adapter. */
export async function captureConfiguredAuthoritativeEventsPage(
  input: CaptureConfiguredAuthoritativeEventsInput,
): Promise<CapturedEventsSnapshot | undefined> {
  const source = authoritativeEventsSourceFromEnvironment(input.env);
  if (!source) return undefined;
  return captureAuthoritativeEventsPage({ ...input, source });
}
