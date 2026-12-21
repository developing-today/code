// The hosted feed builder (#20764; the producer half of the
// #14866 Cloudflare-first cutover, on the feed door #18229).
//
// Until this module, the fleet feed's consumer projection
// ({generatedAt, answers, decisionResolutions, sections}) was
// produced only by the laptop PM aggregator: its in-process
// collector (pm-stack/aggregator, #8570) assembles the feed
// document from laptop-local sources and publishes the
// projection to the feed door beside its local write. When the
// laptop leg is down the door therefore goes stale or — as
// verified 2026-12-07, when the deployed aggregator's publish
// path had silently never landed a single publication — stays
// absent, and every off-laptop consumer falls back to the
// laptop file it cannot reach.
//
// This builder is the Cloudflare-side producer for the
// projection's hosted-owned sections. On the Worker's cron
// trigger (wrangler.toml, every 5 minutes — the collector's own
// cadence) it regenerates the projection from hosted state:
//
//   - decisionResolutions: built fresh from the decisions
//     door's D1 store (src/decisions-door.ts resolutionRecords
//     over every stored set). The door is the store of record
//     for door-raised sets, so its records WIN on a
//     setId:qid collision with a carried record.
//   - answers / decisionDrafts / the remaining sections: the
//     builder owns no hosted source for these (the PM console's
//     push answers and the aggregator's section builders are
//     laptop-side by design, #18229), so it CARRIES the stored
//     projection's values verbatim — never edited, never
//     invented — while the sections it does own (decisions,
//     feed-hosted) are restamped fresh each run. Carried
//     resolutions (sets raised on the laptop before the store
//     flip) ride along the same way until their sets retire.
//   - generatedAt: the build instant. The projection IS
//     regenerated at that instant from live hosted state —
//     the same claim the laptop collector's generatedAt makes
//     for its document — and per-section `at` stamps keep each
//     carried section's own freshness visible.
//
// Fail-closed posture, inherited from every door of this
// Worker: no decisions store or no feed store wired -> the
// build refuses (the scheduled handler logs and skips); the
// built projection is validated through the feed door's own
// parseFeedPublish before anything is written, so the builder
// can never park a document the door itself would refuse.

import type { AuthDeps } from "./auth.ts";
import { resolutionRecords, type DecisionResolutionRecord } from "./decisions-door.ts";
import { parseFeedPublish, type FeedProjection, type StoredFeed } from "./feed-door.ts";
import { FailClosed } from "./errors.ts";

/** The route name the builder's section stamp carries, so a
 * reader can tell which producer generated the projection. */
export const FEED_BUILDER_SOURCE = "fleet-hosted scheduled builder (#20764)";

export interface HostedFeedBuild {
  publishedAt: string;
  generatedAt: string;
  answers: number;
  decisionResolutions: number;
  doorSets: number;
  doorResolutions: number;
  carriedResolutions: number;
}

/** The dedupe key the ledger pipeline itself uses
 * (setId + ":" + qid — the dropped-thread catcher's
 * appliedDecisionResolutions key). */
function resolutionKey(record: unknown): string | null {
  if (typeof record !== "object" || record === null || Array.isArray(record)) return null;
  const r = record as Record<string, unknown>;
  if (typeof r.setId !== "string" || typeof r.qid !== "string") return null;
  return `${r.setId}:${r.qid}`;
}

/** Assemble one consumer projection from hosted state plus the
 * stored projection's carried layers. Pure over its inputs —
 * the caller supplies the stores' contents and the instant. */
export function assembleHostedFeedProjection(input: {
  now: Date;
  doorSets: number;
  doorRecords: DecisionResolutionRecord[];
  stored: StoredFeed | null;
}): FeedProjection {
  const nowIso = input.now.toISOString();
  const storedFeed = input.stored?.feed;
  const doorKeys = new Set<string>();
  for (const record of input.doorRecords) {
    const key = resolutionKey(record);
    if (key) doorKeys.add(key);
  }
  const carried: unknown[] = [];
  for (const record of storedFeed?.decisionResolutions ?? []) {
    const key = resolutionKey(record);
    // A carried record the door now owns is dropped here; the
    // door's own record below replaces it (store of record
    // wins). A record with no usable key is not carried either:
    // the builder never republishes a resolution it cannot
    // dedupe against the door's.
    if (key && !doorKeys.has(key)) carried.push(record);
  }
  const decisionResolutions: unknown[] = [...carried, ...input.doorRecords];
  const sections: Record<string, unknown> = {
    ...(storedFeed?.sections ?? {}),
    decisions: {
      status: "ok",
      at: nowIso,
      sets: input.doorSets,
      resolutions: input.doorRecords.length,
      source: "hosted (decisions door D1 store)",
    },
    "feed-hosted": {
      status: "ok",
      at: nowIso,
      source: FEED_BUILDER_SOURCE,
      carriedResolutions: carried.length,
    },
  };
  const feed: FeedProjection = {
    generatedAt: nowIso,
    answers: storedFeed?.answers ?? [],
    decisionResolutions,
    ...(Array.isArray(storedFeed?.decisionDrafts) ? { decisionDrafts: storedFeed.decisionDrafts } : {}),
    sections,
  };
  return feed;
}

/** One hosted build: read the decisions store, assemble the
 * projection, validate it through the door's own publish
 * parser, and store it. Returns the build's counts for the
 * caller's log. Throws FailClosed when a store is unwired —
 * the scheduled handler treats that as a logged skip, never a
 * partial write. */
export async function runHostedFeedBuild(deps: AuthDeps, now: Date = new Date()): Promise<HostedFeedBuild> {
  if (!deps.decisionsStore) {
    throw new FailClosed(
      503,
      "decisions_store_not_configured",
      "the hosted feed builder has no decisions store wired; failing closed",
    );
  }
  if (!deps.feedStore) {
    throw new FailClosed(
      503,
      "feed_store_not_configured",
      "the hosted feed builder has no feed store wired; failing closed",
    );
  }
  const sets = await deps.decisionsStore.listSets();
  const doorRecords = resolutionRecords(sets);
  const stored = await deps.feedStore.get();
  const feed = assembleHostedFeedProjection({ now, doorSets: sets.length, doorRecords, stored });
  // The builder writes through the same validation the publish
  // route applies: a projection the door would refuse is a
  // builder bug, and it fails here instead of landing.
  parseFeedPublish(feed);
  const publishedAt = now.toISOString();
  await deps.feedStore.put({ publishedAt, feed });
  const carriedCount = (feed.decisionResolutions?.length ?? 0) - doorRecords.length;
  return {
    publishedAt,
    generatedAt: feed.generatedAt,
    answers: feed.answers?.length ?? 0,
    decisionResolutions: feed.decisionResolutions?.length ?? 0,
    doorSets: sets.length,
    doorResolutions: doorRecords.length,
    carriedResolutions: carriedCount,
  };
}
