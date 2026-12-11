// The feed door (#18229; a slice of the #14866 Cloudflare-first
// programme, following the tenancy-plane pattern of the queue door
// #17074, the secrets door #17180 and the decisions door #18224).
//
// A door of this Worker whose whole job is the fleet feed's
// laptop-independent READ path. The feed — the PM aggregator's
// published output document — is produced by the fleet-feed
// collector (pm-stack/aggregator/scripts/collect-fleet-feed.ts,
// ~5-minute cadence) and has historically existed only as a file
// on the laptop (~/.local/state/pm-aggregator/fleet-feed.json)
// plus the aggregator's laptop-local /api/health view. Every
// off-laptop consumer therefore failed whenever the laptop leg
// was down: the dropped-thread catcher's Steps 2B/2C could not
// read Drew's `answers` / `decisionResolutions` to apply them,
// and the stewardship cycle's fleet-feed check (code#1116 item 4)
// recorded the health view unreachable cycle after cycle.
//
// This door is the hosted home for the feed's consumer
// projection — the sections off-laptop consumers actually read:
//
//   POST /v1/feed/publish   the collector's write side: one
//                           projection {generatedAt, answers,
//                           decisionResolutions, sections}
//   GET  /v1/feed           the stored projection with its
//                           freshness envelope (publishedAt,
//                           generatedAt, ageSeconds, stale)
//   GET  /v1/feed/health    the health equivalent: state
//                           ok | stale | absent + the same
//                           freshness fields + section statuses
//
// The console-page bulk of the feed document (registry, AA,
// quota detail) stays laptop-side by design: it has no
// off-laptop consumer, and parking it here would buy nothing
// but a larger store. The publish discipline mirrors the DNS
// snapshot publisher (#14968 slice 2): the projection is
// published exactly as the collector built it — never edited,
// never invented — and freshness is always labelled from the
// feed's own generatedAt, never silently presented as current:
// past FEED_STALE_MS (the aggregator's own 5-minute threshold)
// the read answers stale, and no stored copy answers
// found:false / state "absent", never a fabricated document.
//
// Posture, inherited from every door of this Worker:
//   - Its own door id (`feed`): a service token is scoped to
//     this door only by the tenancy plane (src/tenancy.ts
//     records, the additive TENANCY_EXTRA_4_JSON source of
//     #18229 above all), and the router refuses a token scoped
//     anywhere else before this module runs (authorizeRoute,
//     src/auth.ts) — a queue-scoped token is refused here, and
//     a feed-scoped token is refused at the queue door, by the
//     same check.
//   - Fail closed: no store wired -> 503, a malformed publish
//     body -> 400 before anything is written.
//
// STORAGE: the store below is an interface plus a fixture
// in-memory implementation — the SessionRegistry idiom of
// src/sessions.ts. The Cloudflare-side implementation is
// KvFeedStore over the FEED_KV namespace binding, which the
// Worker resolves whenever the binding is present
// (src/worker.ts); no caller changes.

import type { AuthDeps, CallerContext } from "./auth.ts";
import { readJsonBody } from "./body.ts";
import { FailClosed } from "./errors.ts";

/** This door's id in service-token route scopes (src/tenancy.ts). */
export const FEED_DOOR_ID = "feed";

/** The route name read answers carry, so a consumer chain can
 * report which route served it (the secrets door's
 * SECRETS_ROUTE_NAME idiom). */
export const FEED_ROUTE_NAME = "cloudflare-feed-door";

/** The aggregator's own feed-staleness threshold
 * (FEED_STALE_MS in the stewardship fleet-feed check, code#1116
 * item 4): a feed whose generatedAt is older than this is
 * stale — one missed collector interval. */
export const FEED_STALE_MS = 300_000;

/** A publish body's size cap: the consumer projection is the
 * answers/resolutions arrays plus section statuses — small by
 * construction. The cap keeps a publisher mistake (posting the
 * whole multi-MB feed document) from parking a blob in the
 * store; it fails closed with a clear error instead. */
export const MAX_FEED_BODY_BYTES = 1_048_576;

/** The one KV key the feed store keeps: the namespace is
 * dedicated to this door, and the feed is a single published
 * document, so the key names the document, not a record set. */
export const FEED_KV_KEY = "fleet-feed:current";

/** The feed's consumer projection: the sections off-laptop
 * consumers read, exactly as the collector built them. The
 * door validates the shape of the fields it depends on
 * (generatedAt, the two answer arrays, the section statuses)
 * and stores the object verbatim — a future consumer section
 * the collector adds rides along without a door change. */
export interface FeedProjection {
  generatedAt: string;
  answers?: unknown[];
  decisionResolutions?: unknown[];
  sections?: Record<string, unknown>;
  [key: string]: unknown;
}

/** One stored publication: the projection plus the server's
 * receipt time. Both timestamps are first-class — generatedAt
 * is the feed's own clock, publishedAt is this door's — so a
 * reader can tell a fresh publish of an old feed from a fresh
 * feed. */
export interface StoredFeed {
  publishedAt: string;
  feed: FeedProjection;
}

/** The door's storage contract: one published document. */
export interface FeedStore {
  get(): Promise<StoredFeed | null>;
  put(record: StoredFeed): Promise<void>;
}

/** Fixture-backed store (see the seam note above). Records are
 * copied in and out (structuredClone), so a caller mutating a
 * returned record never rewrites the stored one. */
export class FixtureFeedStore implements FeedStore {
  private record: StoredFeed | null = null;

  async get(): Promise<StoredFeed | null> {
    return this.record ? structuredClone(this.record) : null;
  }

  async put(record: StoredFeed): Promise<void> {
    this.record = structuredClone(record);
  }
}

/** The KV namespace surface the store needs (the Workers KV
 * binding's shape, narrowed like KvNamespaceLike in
 * src/secrets-door.ts, so tests inject a plain object). */
export interface FeedKvNamespaceLike {
  get(key: string): Promise<string | null>;
  put(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}

/** The Cloudflare-side store: the one publication as a single
 * JSON value in the FEED_KV namespace. A stored value that does
 * not parse or lacks the envelope's fields reads as absent —
 * the door never serves a document it cannot vouch for. */
export class KvFeedStore implements FeedStore {
  constructor(private readonly kv: FeedKvNamespaceLike) {}

  async get(): Promise<StoredFeed | null> {
    const raw = await this.kv.get(FEED_KV_KEY);
    if (raw === null) return null;
    try {
      const parsed: unknown = JSON.parse(raw);
      if (!isRecord(parsed) || typeof parsed.publishedAt !== "string" || !isRecord(parsed.feed)) {
        return null;
      }
      if (typeof parsed.feed.generatedAt !== "string") return null;
      return { publishedAt: parsed.publishedAt, feed: parsed.feed as FeedProjection };
    } catch {
      return null;
    }
  }

  async put(record: StoredFeed): Promise<void> {
    await this.kv.put(FEED_KV_KEY, JSON.stringify(record));
  }
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function requireStore(deps: AuthDeps): FeedStore {
  if (!deps.feedStore) {
    throw new FailClosed(503, "feed_store_not_configured", "this deployment has no feed store wired; failing closed");
  }
  return deps.feedStore;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Parse one publish body: the consumer projection. Everything
 * is validated before anything is written — a malformed body
 * refuses the whole request, so the store never carries a
 * half-checked document. generatedAt must be a parseable
 * timestamp: freshness is computed from it on every read, and
 * a feed without a trustworthy clock is not publishable. */
export function parseFeedPublish(body: unknown): FeedProjection {
  if (!isRecord(body)) {
    throw new FailClosed(400, "feed_publish_malformed", "publish body must be a JSON object");
  }
  if (typeof body.generatedAt !== "string" || !Number.isFinite(Date.parse(body.generatedAt))) {
    throw new FailClosed(400, "feed_publish_malformed", "generatedAt must be a parseable timestamp string");
  }
  if (body.answers !== undefined && !Array.isArray(body.answers)) {
    throw new FailClosed(400, "feed_publish_malformed", "answers must be an array when present");
  }
  if (body.decisionResolutions !== undefined && !Array.isArray(body.decisionResolutions)) {
    throw new FailClosed(400, "feed_publish_malformed", "decisionResolutions must be an array when present");
  }
  if (body.sections !== undefined && !isRecord(body.sections)) {
    throw new FailClosed(400, "feed_publish_malformed", "sections must be an object when present");
  }
  if (new TextEncoder().encode(JSON.stringify(body)).byteLength > MAX_FEED_BODY_BYTES) {
    throw new FailClosed(400, "feed_publish_malformed", `publish body exceeds the ${MAX_FEED_BODY_BYTES}-byte cap`);
  }
  return body as FeedProjection;
}

/** Freshness for one stored feed at one instant, from the
 * feed's own generatedAt: age in whole seconds (never negative
 * — a future-dated feed is age 0 here; the watchdog treats
 * future-dating as its own breach, this door only labels age)
 * and the stale flag at the aggregator's threshold. */
export function feedFreshness(generatedAt: string, now: Date): { ageSeconds: number; stale: boolean } {
  const ageMs = now.getTime() - Date.parse(generatedAt);
  return {
    ageSeconds: Math.max(0, Math.floor(ageMs / 1000)),
    stale: ageMs > FEED_STALE_MS,
  };
}

/** POST /v1/feed/publish — the collector's write side: one
 * projection per collector run, replacing the previous
 * publication whole (the feed is a snapshot document, not a
 * log). The answer names what landed — counts only. */
export async function handleFeedPublish(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const feed = parseFeedPublish(await readJsonBody(req, MAX_FEED_BODY_BYTES));
  const publishedAt = new Date().toISOString();
  await store.put({ publishedAt, feed });
  return json({
    route: FEED_ROUTE_NAME,
    publishedAt,
    generatedAt: feed.generatedAt,
    answers: feed.answers?.length ?? 0,
    decisionResolutions: feed.decisionResolutions?.length ?? 0,
  });
}

/** GET /v1/feed — the consumer read: the stored projection
 * with its freshness envelope. No stored copy answers
 * found:false, never an error and never an invented document,
 * so a chain caller falls through to its next route (the
 * laptop file) on the same signal the other doors give. */
export async function handleFeedGet(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const record = await store.get();
  if (record === null) {
    return json({ route: FEED_ROUTE_NAME, found: false });
  }
  const { ageSeconds, stale } = feedFreshness(record.feed.generatedAt, new Date());
  return json({
    route: FEED_ROUTE_NAME,
    found: true,
    publishedAt: record.publishedAt,
    generatedAt: record.feed.generatedAt,
    ageSeconds,
    stale,
    feed: record.feed,
  });
}

/** GET /v1/feed/health — the health equivalent the
 * stewardship fleet-feed check maps onto (it previously read
 * the aggregator's laptop-local /api/health for exactly this:
 * is there a feed, and how old is it): state ok | stale |
 * absent, the freshness fields, and the feed's own section
 * statuses. Absent is a state, not an error. */
export async function handleFeedHealth(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const record = await store.get();
  if (record === null) {
    return json({
      route: FEED_ROUTE_NAME,
      state: "absent",
      generatedAt: null,
      publishedAt: null,
      ageSeconds: null,
      sections: null,
    });
  }
  const { ageSeconds, stale } = feedFreshness(record.feed.generatedAt, new Date());
  return json({
    route: FEED_ROUTE_NAME,
    state: stale ? "stale" : "ok",
    generatedAt: record.feed.generatedAt,
    publishedAt: record.publishedAt,
    ageSeconds,
    sections: record.feed.sections ?? null,
  });
}
