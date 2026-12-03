// Publisher for the fleet feed's hosted read path (#18229).
//
// The fleet-feed collector (scripts/collect-fleet-feed.ts) has
// always written the feed to a laptop-local file — the only
// home the feed's off-laptop consumers could not reach when
// the laptop leg was down (the dropped-thread catcher's
// answers/resolutions application, the stewardship fleet-feed
// check). This module publishes the feed's consumer projection
// — {generatedAt, answers, decisionResolutions, sections},
// the sections those consumers read — to the feed door on the
// fleet-hosted Worker, beside the local write, on the same
// ~5-minute cadence. The console-page bulk of the feed
// document stays laptop-side by design: it has no off-laptop
// consumer.
//
// The discipline mirrors the DNS snapshot publisher
// (src/dns-publisher.ts, #14968 slice 2): the projection is
// published exactly as the collector built it — never edited,
// never invented — carrying the feed's own generatedAt; the
// door stamps its receipt time (publishedAt) beside it, and
// readers label staleness from generatedAt (FEED_STALE_MS,
// 5 minutes) instead of ever serving a stale copy as current.
//
// The door token is resolved by name only
// (FEED_DOOR_TOKEN_NAME) through the vault route the DNS
// publisher uses, and is never logged: every error this
// module raises names only an HTTP status or a
// malformed-result shape.
import { resolveBwsSecret } from "./secrets.ts";

/** The feed door's service token, by vault name. */
export const FEED_DOOR_TOKEN_NAME = "fleet.hosted-feed-token";
/** The door's production base URL; FLEET_FEED_DOOR_URL
 * overrides it (tests, a future door move). */
export const FEED_DOOR_DEFAULT_URL = "https://fleet-hosted.developing-today.workers.dev";
export const FEED_PUBLISH_PATH = "/v1/feed/publish";

/** The structural slice of the feed this publisher needs —
 * the full FleetFeed (src/feed.ts) satisfies it. */
export interface FeedPublishSource {
  generatedAt: string;
  answers?: unknown[];
  decisionResolutions?: unknown[];
  meta?: { sections?: Record<string, unknown> };
}

/** The consumer projection, exactly as the door stores it. */
export interface FeedPublishPayload {
  generatedAt: string;
  answers: unknown[];
  decisionResolutions: unknown[];
  sections: Record<string, unknown>;
}

/** Build the projection from one assembled feed. Refuses a
 * feed whose generatedAt is not a parseable timestamp: the
 * door's readers compute freshness from it, so a feed without
 * a trustworthy clock is a collector bug to fix, not data to
 * publish (the dns-publisher refusal idiom). */
export function buildFeedPublishPayload(feed: FeedPublishSource): FeedPublishPayload {
  if (!Number.isFinite(Date.parse(feed.generatedAt))) {
    throw new Error("refusing to publish a feed projection without a valid generatedAt");
  }
  return {
    generatedAt: feed.generatedAt,
    answers: feed.answers ?? [],
    decisionResolutions: feed.decisionResolutions ?? [],
    sections: feed.meta?.sections ?? {},
  };
}

export interface FeedPublishAnswer {
  /** The door names its route ("cloudflare-feed-door"). */
  route?: string;
  publishedAt: string;
  generatedAt: string;
  answers: number;
  decisionResolutions: number;
}

export interface FeedPublisher {
  publish(feed: FeedPublishSource): Promise<FeedPublishAnswer>;
}

type FetchImpl = (url: string, init: RequestInit) => Promise<Response>;

/** A publisher bound to one door base URL + token. The token
 * crosses the wire only as the Authorization header. */
export function createFeedPublisher(deps: { baseUrl: string; token: string; fetchImpl?: FetchImpl }): FeedPublisher {
  const fetchImpl = deps.fetchImpl ?? fetch;
  const baseUrl = deps.baseUrl.replace(/\/+$/, "");
  return {
    async publish(feed: FeedPublishSource): Promise<FeedPublishAnswer> {
      const payload = buildFeedPublishPayload(feed);
      const response = await fetchImpl(`${baseUrl}${FEED_PUBLISH_PATH}`, {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${deps.token}` },
        body: JSON.stringify(payload),
        signal: AbortSignal.timeout(30_000),
      });
      if (!response.ok) throw new Error(`feed-door publish failed (HTTP ${response.status})`);
      let body: unknown;
      try {
        body = await response.json();
      } catch {
        throw new Error("feed-door publish returned malformed JSON");
      }
      if (
        typeof body !== "object" ||
        body === null ||
        typeof (body as FeedPublishAnswer).publishedAt !== "string" ||
        typeof (body as FeedPublishAnswer).answers !== "number" ||
        typeof (body as FeedPublishAnswer).decisionResolutions !== "number"
      ) {
        throw new Error("feed-door publish returned a malformed answer");
      }
      return body as FeedPublishAnswer;
    },
  };
}

/** Resolve the configured publisher, or null when this
 * machine cannot resolve the door token by name — a
 * configuration fact the caller logs; the door's readers
 * label the resulting staleness themselves. Mirrors
 * createDnsPublisherGetter's caching: a null result is
 * retried on the next run, a built publisher is kept. */
export function createFeedPublisherGetter(
  resolveSecret = resolveBwsSecret,
  env: NodeJS.ProcessEnv = process.env,
): () => Promise<FeedPublisher | null> {
  let cached: Promise<FeedPublisher | null> | null = null;
  return () => {
    if (!cached) {
      const pending = (async () => {
        const token = await resolveSecret(FEED_DOOR_TOKEN_NAME);
        if (!token) return null;
        return createFeedPublisher({
          baseUrl: env.FLEET_FEED_DOOR_URL ?? FEED_DOOR_DEFAULT_URL,
          token,
        });
      })();
      cached = pending;
      void pending.then(
        (publisher) => {
          if (!publisher && cached === pending) cached = null;
        },
        () => {
          if (cached === pending) cached = null;
        },
      );
    }
    return cached;
  };
}

export const getFeedPublisher = createFeedPublisherGetter();
