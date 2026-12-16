// The live reader: Kaneo's per-repo boards and Grist's roadmap table read
// directly (the projector does not project them yet — J, 2026-10-25), and
// the projector's /items and /comments for live ref state and the comment
// projection. Anything a reader cannot reach falls back to fixtures, and the
// provenance strings say exactly which facet is live vs fixture-backed.
import { mkdir, readFile, rename, stat, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { dirname, join } from "node:path";
import type { Config } from "../config.ts";
import { applyBoardDonePolicy, isRetiredDoneTableTitle } from "../board-policy.ts";
import { AA_PLAN_FACTS, aaApplyPriceOverlay, isAaSection } from "../aa.ts";
import { aaCacheFileName, aaPricesFingerprint, isAaBatchCacheEntry } from "../aa-batches.ts";
import { isBatchUuid } from "../aa-batch-sql.ts";
import { isDnsSection } from "../dns.ts";
import {
  diagnoseOrchestrationSection,
  feedAgeText,
  FEED_STALE_MS,
  normalizeOrchestrationSection,
  orchestrationSectionProblem,
  loadFeed,
  coverageFromFeed,
  poolAvailableFromFeed,
  poolFromFeed,
  projectAuditFromFeed,
  designBoardsFromFeed,
  type FleetFeed,
  type SectionDiagnosis,
} from "../feed.ts";
import type { RepoCensus } from "../coverage.ts";
import { isSessionRecord, mergeRecords, migrateRegistryProvenance, recordFromSessionEntry } from "../registry.ts";
import type { NewStreamEvent } from "../events.ts";
import type { FreshnessInput } from "../freshness.ts";
import {
  kaneoChangeDeliveries,
  maxUndatedSeqByCard,
  type ActivityDelivery,
  type KaneoCardSnapshot,
} from "../activity.ts";
import { isRecord } from "../validate.ts";
import { fetchIssueBodySnapshot, type Phase12Snapshot } from "../phase12.ts";
import { loadPhaseMapping, type PhaseMappingSnapshot } from "../phase-mapping.ts";
import { loadProjectDoc, type ProjectDocSnapshot, type ProjectDocTarget } from "../project-doc.ts";
import { fetchBuildHealthSnapshot, type BuildHealthSnapshot } from "../build-health.ts";
import {
  fetchQueueSnapshot,
  readBrokerToken,
  unavailableQueueSnapshot,
  QUEUE_STALE_MS,
  type QueueSnapshot,
} from "../queue.ts";
import { F12_DESIGN_ISSUE_NUMBER, parseF12Items, parseTimelinePrRefs, type F12PrRef } from "../f12-readiness.ts";
import { buildAttentionFlags, buildQuotaActions, quotaActionFlags } from "../derive.ts";
import { validateRoadmapHorizon } from "../roadmap-horizon.ts";
import { describeRepoRoadmapSection, mergeRoadmapRows, readRepoRoadmaps } from "./repo-roadmap.ts";
import { summarizeDns } from "../dns.ts";
import {
  applyCloudflareExport,
  applyPaygSettlements,
  extractCharges,
  extractPaygLines,
  extractSaasServices,
  extractSubscriptions,
  extractUninstrumentedServices,
} from "../saas-extract.ts";
import { mergeChargeRows } from "../charges-collect.ts";
import type { CloudflareExportDoc } from "../saas-extract.ts";
import { poolItemToGhItem } from "../projects.ts";
import { createNeedsUserSweeper, needsUserSweepTtlMs, type NeedsUserCensus } from "../needs-drew.ts";
import { INITIAL_STANDING_AUTO, sanitizeTierItemExtensions, withUserFallbacks } from "../tier-items.ts";
import { assembleWorkItems } from "../work-items.ts";
import {
  overlayQuotaCurrent,
  overlayTursoUsage,
  readQuotaCurrentFile,
  readQuotaHeartbeatFile,
  latestQuotaHeartbeat,
  overlayStandaloneQuotaHeartbeat,
} from "../quota-current.ts";
import { SnapshotStore, snapshotKey, type SnapshotsRemote } from "../snapshots.ts";
import {
  acknowledgePendingSnapshotBatch,
  readPendingSnapshotBatches,
  stagePendingSnapshotBatch,
} from "../snapshot-delivery.ts";
import { gristDocUrl, kaneoTaskUrl } from "../service-links.ts";

// Cap `t` at `max` UTF-16 code units, but never leave half of a surrogate
// pair at the cut (#7740, mirroring the #7694-family capUnits guard): an
// astral character straddling the cap is dropped whole, so a persisted
// event field can never end in a lone high surrogate.
function capUnits(t: string, max: number): string {
  if (t.length <= max) return t;
  let end = max;
  const before = t.charCodeAt(end - 1);
  const after = t.charCodeAt(end);
  if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) end--;
  return t.slice(0, end);
}

import { mapServerSessions, type MappedSessions } from "./opencode.ts";
import {
  type AaFeedSection,
  type AttentionFlag,
  type BoardItem,
  type ChargeRow,
  type Comment,
  type DnsSection,
  type GhItem,
  type ItemResolution,
  type Link,
  type OrchestrationSection,
  type ProjectPoolItem,
  type Provenance,
  type ProvenanceDetail,
  type ProvenanceFacet,
  type QuotaView,
  type RefKey,
  type RoadmapRow,
  type SaasService,
  type SessionFeedEntry,
  type SessionRecord,
  type SourceCoverage,
  type UsageView,
  isValidRef,
  parseRef,
  refsInText,
  refUrl,
} from "../model.ts";
import type { Source } from "../source.ts";
import { getJson } from "./http.ts";
import {
  LatestCommentsCache,
  createHttpProjectorReader,
  createStoreProjectorReader,
  mergeLinks,
  type ProjectorReader,
} from "./projector.ts";
export {
  LATEST_COMMENTS_TTL_MS,
  LatestCommentsCache,
  createHttpProjectorReader,
  createStoreProjectorReader,
  latestPerRef,
  mapProjectorComment,
  mapProjectorLinks,
  mapProjectorItem,
  mergeLinks,
  parseProjectorLabels,
  projectorComments,
  projectorItems,
  projectorLatestComments,
  projectorLinks,
} from "./projector.ts";
export type {
  ProjectorCommentRow,
  ProjectorItemRow,
  ProjectorLinkRow,
  ProjectorReader,
  ProjectorStoreReaderDeps,
} from "./projector.ts";

// --- Kaneo --------------------------------------------------------------

interface KaneoTask {
  id: string;
  number: number;
  title: string;
  status: string;
  priority?: string;
  createdAt?: string;
  updatedAt?: string;
  externalLinks?: {
    resourceType: string;
    externalId: string;
    url: string;
  }[];
}

interface KaneoColumn {
  id: string;
  name: string;
  tasks: KaneoTask[];
}

/** Kaneo project slug -> GitHub repo, read authoritatively from
 * pm-stack/kaneo-projects.json (#1201). Unknown slugs stay unmapped
 * (repo "") — never guessed — so no invented repo-based refs appear.
 * An unreadable registry degrades to the same empty map. */
async function kaneoProjectRepos(cfg: Config): Promise<Record<string, string>> {
  try {
    const raw = await readFile(cfg.kaneo.projectsFile, "utf8");
    const doc = JSON.parse(raw) as { projects?: { slug?: unknown; repository?: unknown }[] };
    const map: Record<string, string> = {};
    for (const p of doc.projects ?? []) {
      if (typeof p?.slug === "string" && typeof p?.repository === "string" && p.repository.includes("/")) {
        map[p.slug] = p.repository;
      }
    }
    return map;
  } catch {
    return {};
  }
}

async function kaneoProjects(
  cfg: Config,
  cookie: string,
): Promise<{ id: string; slug: string; name: string; repo: string; workspaceId: string }[]> {
  const ws = await getJson(`${cfg.kaneo.baseUrl}/api/workspace`, { Cookie: cookie });
  if (!ws.ok) throw new Error("kaneo workspace read failed");
  const workspaces = ws.json as { id: string }[];
  const workspaceId = workspaces[0]?.id;
  if (!workspaceId) throw new Error("kaneo workspace empty");
  const proj = await getJson(`${cfg.kaneo.baseUrl}/api/project?workspaceId=${workspaceId}`, { Cookie: cookie });
  if (!proj.ok) throw new Error("kaneo project read failed");
  // #1201: the registry is the only source of slug -> repo. Unknown
  // slugs stay unmapped (repo "") instead of guessing a repo name.
  const repos = await kaneoProjectRepos(cfg);
  return (proj.json as { id: string; slug: string; name: string }[]).map((p) => ({
    id: p.id,
    slug: p.slug,
    name: p.name,
    repo: repos[p.slug] ?? "",
    workspaceId,
  }));
}

async function kaneoBoard(cfg: Config, cookie: string): Promise<{ items: BoardItem[]; complete: boolean }> {
  const projects = await kaneoProjects(cfg, cookie);
  const out: BoardItem[] = [];
  // #3321 (Codex P2, PR #5141): a poll is only `complete` when every
  // project page read succeeded. A failed page breaks that project's
  // loop and serves what was read, but the result is partial: cards
  // from the failed reads are missing, so the caller must not treat
  // the result as a full snapshot (activity diffing / baseline
  // replacement) until a complete poll lands.
  let complete = true;
  // A task read that fails on every project is a failed fetch, not a
  // successfully empty board (Codex review, PR #2430): board() must
  // reach its catch path and serve fixtures with that provenance,
  // while a successful read the done policy filters to empty stays
  // live. Partial data (at least one page read) is still served.
  let anyTaskPageRead = false;
  for (const p of projects) {
    const all: KaneoColumn[] = [];
    for (let page = 1; ; page++) {
      const r = await getJson(`${cfg.kaneo.baseUrl}/api/task/tasks/${p.id}?page=${page}`, { Cookie: cookie });
      if (!r.ok) {
        complete = false;
        break;
      }
      anyTaskPageRead = true;
      const body = r.json as { data?: { columns?: KaneoColumn[] }; pagination?: { totalPages: number } };
      const cols = body.data?.columns ?? [];
      all.push(...cols);
      const totalPages = body.pagination?.totalPages ?? 1;
      if (page >= totalPages || totalPages <= 1) break;
    }
    // The curated in-flight set, not every open issue: in-progress,
    // in-review, and done (recent) columns only. To-do is the backlog.
    // "Done (recent)" is enforced, not just commented (#1146): done
    // cards older than 7 days drop off below via applyBoardDonePolicy,
    // and the retired ROADMAP Done-table bookkeeping class is filtered
    // here at the aggregator (the board provenance states the filter).
    const wipStatuses = new Set(["in-progress", "in-review", "done"]);
    for (const col of all) {
      if (!wipStatuses.has(col.id)) continue;
      for (const t of col.tasks) {
        if (isRetiredDoneTableTitle(t.title)) continue;
        const links: Link[] = (t.externalLinks ?? [])
          .filter((l) => l.resourceType === "issue" || l.resourceType === "pull_request")
          .flatMap((l) => {
            // #1201: only a GitHub URL names a repo. A non-GitHub URL —
            // or an unmapped project — yields no repo-based ref at all;
            // refs are never invented from a guessed repo.
            const m = /github\.com\/([\w.-]+\/[\w.-]+)\//.exec(l.url);
            if (!m) return [];
            const ref = `${m[1]}#${l.externalId}` as RefKey;
            // #6243 (ref contract rule 3): a producer mints only valid
            // refs - an externalId parseRef would reject (unsafe integer,
            // non-numeric) must not become a board link renderers throw
            // on; the card survives, the drop is traced.
            if (!isValidRef(ref)) {
              console.error(
                `[board] WARNING: dropping Kaneo link with invalid ref ${JSON.stringify(ref)} for task ${t.id} (#6243)`,
              );
              return [];
            }
            return [{ ref, relation: "tracks" as const }];
          });
        out.push({
          // Registry subject: kaneo:<projectSlug>/<taskId> (Session J).
          id: `kaneo:${p.slug}/${t.id}`,
          title: t.title,
          repo: p.repo,
          source: "kaneo",
          status: col.id,
          priority: t.priority,
          // #1197: never present creation time as update time. When
          // Kaneo omits updatedAt the item stays undated: downstream
          // sorts treat missing as oldest and the done policy keeps
          // undated cards (age unproven), instead of freshness being
          // fabricated from createdAt.
          updatedAt: t.updatedAt,
          kaneoUrl: kaneoTaskUrl(p.workspaceId, p.id, t.id),
          links,
        });
      }
    }
  }
  if (projects.length > 0 && !anyTaskPageRead) throw new Error("kaneo task reads failed for every project");
  return { items: applyBoardDonePolicy(out), complete };
}

// --- Grist --------------------------------------------------------------

export interface GristRecord {
  id: number;
  fields: Record<string, unknown>;
}

/** Map a live Grist row without dropping or rewriting an invalid Horizon value. */
export function mapGristRoadmapRecord(docId: string, rec: GristRecord): RoadmapRow {
  const f = rec.fields;
  const str = (v: unknown) => (typeof v === "string" ? v : "");
  const source = str(f.Source);
  const notes = str(f.Notes);
  const horizon = str(f.Horizon);
  const horizonValidation = validateRoadmapHorizon(horizon);
  const links = refsInText(`${source} ${notes}`).map((ref) => ({ ref, relation: "tracks" as const }));
  return {
    id: rec.id,
    subject: `grist:${docId}/Roadmap/${rec.id}`,
    title: str(f.Title),
    area: str(f.Area),
    status: str(f.Status),
    horizon,
    ...(!horizonValidation.valid ? { horizonError: horizonValidation.error } : {}),
    source,
    notes,
    links,
    gristUrl: gristDocUrl(docId),
  };
}

async function gristRoadmap(cfg: Config): Promise<RoadmapRow[]> {
  if (!cfg.grist.apiKey) throw new Error("GRIST_API_KEY not set");
  const r = await getJson(`${cfg.grist.baseUrl}/api/docs/${cfg.grist.docId}/tables/Roadmap/records`, {
    Authorization: `Bearer ${cfg.grist.apiKey}`,
  });
  if (!r.ok) throw new Error("grist roadmap read failed");
  const records = (r.json as { records?: GristRecord[] }).records ?? [];
  return records.map((rec) => mapGristRoadmapRecord(cfg.grist.docId, rec));
}

/**
 * Enrich board items / roadmap rows with their cross-repo registry links.
 * This is the first-class requirement Kaneo cannot provide: the registry is
 * where a `code` task's link to an `opencode` PR lives.
 *
 * A failed registry read never throws and never blocks the board: the
 * entry keeps its own links and the result reports `linksDegraded` so the
 * caller can say so in its provenance (#8570) instead of claiming links
 * it did not fetch.
 */
async function enrichWithRegistryLinks<T extends { links: Link[] }>(
  reader: Pick<ProjectorReader, "links">,
  entries: T[],
  subjectOf: (entry: T) => string,
): Promise<{ entries: T[]; linksDegraded: boolean }> {
  let linksDegraded = false;
  const enriched = await Promise.all(
    entries.map(async (entry) => {
      const extra = await reader.links(subjectOf(entry));
      if (extra === null) {
        linksDegraded = true;
        return entry;
      }
      return extra.length ? { ...entry, links: mergeLinks(entry.links, extra) } : entry;
    }),
  );
  return { entries: enriched, linksDegraded };
}

// --- Orchestrator in-flight lane -------------------------------------------
// Kaneo's columns are a completion record in practice: the reader above
// keeps only in-progress / in-review / done, to-do is dropped as backlog,
// and in practice the live board holds done and in-review cards only —
// on their own they cannot answer "what is being worked on today". The
// fleet feed's orchestration section (#899) can: its per-goal linedUp
// tasks are the orchestrator's current queue. board() merges the
// in-progress / queued / blocked ones in as synthetic entries with the
// board status "in-flight", so renderBoard groups them into their own
// lane, visibly sourced from the orchestrator. Kaneo is never written
// to — its cards stay the completion record underneath.

/** Repo shorthands the orchestrator uses in linedUp titles. */
const TITLE_REPO_ALIASES: Record<string, string> = {
  code: "developing-today/code",
  opencode: "developing-today-forks/opencode",
  openchamber: "developing-today-forks/openchamber",
  nix: "dezren39/darwin-nix",
};

/**
 * GitHub refs a linedUp title carries, as ref keys: "owner/repo#N" and
 * GitHub URLs first, then shorthand "#N" mentions attributed to the
 * repo alias ("code", "nix", …) nearest the mention in the title
 * (a preceding alias wins, else the following one). A "#N" with no
 * alias anywhere in the title is not a ref we can name — the same text
 * also carries queue/task numbers — so it is left unlinked rather
 * than guessed at.
 */
export function titleRefs(title: string, onInvalid?: (ref: string) => void): RefKey[] {
  const out: RefKey[] = [];
  const add = (ref: RefKey) => {
    // #6243 (ref contract rule 2): a dropped candidate is traced, never
    // silent - callers that own a trace surface pass onInvalid.
    if (!isValidRef(ref)) {
      onInvalid?.(ref);
      return;
    }
    if (!out.includes(ref)) out.push(ref);
  };
  for (const ref of refsInText(title)) add(ref);
  const explicitRefSpans: { start: number; end: number }[] = [];
  for (const m of title.matchAll(/([\w.-]+\/[\w.-]+)#(\d+)/g)) {
    const start = m.index ?? 0;
    explicitRefSpans.push({ start, end: start + m[0].length });
    add(`${m[1]}#${m[2]}`);
  }
  const aliases: { at: number; repo: string }[] = [];
  for (const m of title.matchAll(/\b(code|opencode|openchamber|nix)\b/gi)) {
    const alias = m[1].toLowerCase();
    if (Object.hasOwn(TITLE_REPO_ALIASES, alias)) {
      aliases.push({ at: m.index ?? 0, repo: TITLE_REPO_ALIASES[alias] });
    }
  }
  if (aliases.length) {
    for (const m of title.matchAll(/#(\d+)/g)) {
      const at = m.index ?? 0;
      if (explicitRefSpans.some((span) => span.start <= at && at < span.end)) continue;
      const before = aliases.filter((a) => a.at < at).pop();
      const repo = (before ?? aliases.find((a) => a.at > at))?.repo;
      if (repo) add(`${repo}#${m[1]}`);
    }
  }
  return out;
}

/**
 * Event refs must be whitespace-free (validateStreamEvent in
 * events.ts), but an orchestration action's target is free text the
 * publisher chooses — "fleet queues" is a real published target
 * (#4489 Codex P2). Forwarding it verbatim made emitEvent reject and
 * permanently drop the action's event. Whitespace-free targets pass
 * through unchanged; free-text targets are slugified so the action is
 * preserved in the log instead of dropped.
 */
export const orchestrationActionRef = (target: string): string => {
  const trimmed = target.trim();
  return /\s/.test(trimmed) ? slugify(trimmed) : trimmed;
};

const slugify = (s: string): string =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60) || "task";
const normTitle = (s: string): string =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();

/**
 * The synthetic in-flight entries for one orchestration section,
 * deduped against the board they will be merged into:
 * - a task whose GitHub ref (its own `ref`, or one its title carries)
 *   already appears in a Kaneo card's links loses only that ref — the
 *   Kaneo card is the record for that work. Unmatched refs stay linked
 *   on the in-flight entry.
 * - a ref-less task whose title matches a Kaneo card's title is dropped.
 * - repeats inside the section itself (the same task lined up under
 *   two goals, or twice under one) emit once, keyed by first ref,
 *   else by normalized title.
 * Only parseRef-accepted refs participate; invalid candidates are logged
 * and otherwise behave as absent.
 * Tasks with no ref anywhere still emit (title only, no GitHub link).
 */
export function inFlightBoardItems(section: OrchestrationSection, existing: BoardItem[]): BoardItem[] {
  const existingRefs = new Set(existing.flatMap((b) => b.links.map((l) => l.ref)));
  const existingTitles = new Set(existing.map((b) => normTitle(b.title)));
  const emitted = new Set<string>();
  const out: BoardItem[] = [];
  // #1206: identity, status, goal, and blockers come from the canonical
  // work-item projection; this function only re-shapes them into
  // BoardItems and dedupes against the Kaneo board they merge into.
  for (const item of assembleWorkItems(section)) {
    if (item.goal === undefined || !item.linedUpStatus) continue;
    if (item.linedUpStatus !== "in-progress" && item.linedUpStatus !== "queued" && item.linedUpStatus !== "blocked")
      continue;
    const refs: RefKey[] = [];
    const add = (ref: unknown) => {
      if (!isValidRef(ref)) {
        console.error(`[board] WARNING: dropping invalid in-flight ref ${JSON.stringify(ref)} for task ${item.id}`);
        return;
      }
      if (!refs.includes(ref)) refs.push(ref);
    };
    if (item.ref !== undefined && item.ref !== null && item.ref !== "") add(item.ref);
    for (const ref of titleRefs(item.title, (bad) => add(bad))) add(ref);
    const remainingRefs = refs.filter((ref) => !existingRefs.has(ref));
    if (refs.length > 0 && remainingRefs.length === 0) continue;
    const titleKey = normTitle(item.title);
    if (refs.length === 0 && existingTitles.has(titleKey)) continue;
    const key = remainingRefs[0] ?? titleKey;
    if (emitted.has(key) || emitted.has(titleKey)) continue;
    emitted.add(key);
    emitted.add(titleKey);
    out.push({
      id: item.id,
      title: item.title,
      repo: remainingRefs.length ? parseRef(remainingRefs[0]).repo : "",
      source: "orchestrator",
      status: "in-flight",
      orchStatus: item.linedUpStatus,
      goal: item.goal,
      blockedBy: item.blockers.length ? item.blockers.map((d) => `${d.task} (${d.status})`) : undefined,
      // The lane header dates the lane by the section that produced
      // it; every synthetic entry carries that stamp.
      updatedAt: section.generatedAt,
      links: remainingRefs.map((ref) => ({ ref, relation: "tracks" as const })),
    });
  }
  return out;
}

// --- Composition ----------------------------------------------------------

/**
 * The fleet's own staleness line for the feed itself (#1148's
 * watchdog threshold): a feed-backed facet older than this renders
 * its freshness chip as stale, however live its last read was.
 */

/**
 * The gatherer's Turso entry (#1049) overlaid onto usage() services,
 * fail-soft like quota(): a missing or malformed quota-current file
 * leaves the base services untouched.
 */
async function tursoOverlay(cfg: Config, services: SaasService[]): Promise<SaasService[]> {
  const res = await readQuotaCurrentFile(cfg.quotaCurrentFile);
  if (res.verdict === "ok" && res.file) return overlayTursoUsage(services, res.file);
  if (res.verdict === "transport") {
    console.error(
      `[quota] WARNING: quota-current read transport failure (${res.error ?? "unknown"}) — base services stand (#10816)`,
    );
  } else if (res.verdict === "unparseable") {
    console.error(
      `[quota] WARNING: quota-current file unparseable (${res.error ?? "unknown"}) — base services stand (#10816)`,
    );
  }
  return services;
}

/**
 * One feed attention row safe to key by sessionId (#2427): isFleetFeed
 * only checks that `attention` is an array, never its entries, so a
 * null row throws on `.sessionId` here and rows without a string
 * sessionId all collapse onto the same map key. Malformed rows are
 * dropped at this consumer, before the dedupe insert — the gate stays
 * structural (triage task 3640) and the collector's emitted shape is
 * unchanged. Sibling sections are element-filtered the same way
 * (registry via isSessionRecord, subscriptions via isSubscriptionRow).
 */
/** #14065: the quota view with nothing in it — what live mode serves
 * when no source can say how much headroom there is. */
export function emptyQuotaView(): QuotaView {
  return { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } };
}

export function isFeedAttentionEntry(v: unknown): v is SessionFeedEntry {
  return isRecord(v) && typeof v.sessionId === "string" && v.sessionId.length > 0;
}

/** #14065: the suffix every live-mode "no source" provenance carries. */
const FIXTURES_WITHHELD = "fixtures withheld in live mode";
const COMMENTS_UNCONFIGURED = `unavailable (no projector configured; ${FIXTURES_WITHHELD})`;
const COMMENTS_UNREACHABLE = `unavailable (projector unreachable; ${FIXTURES_WITHHELD})`;

/** #14065: a provenance string that says the facet's source is gone,
 * wholly ("unavailable (...)") or for the refs outside the pool. */
export function isUnavailableProvenance(text: string): boolean {
  return text.startsWith("unavailable") || /\+ unavailable for \d+ ref\(s\) outside the pool/.test(text);
}

/** #14065: wrap a Provenance record so each facet remembers when its
 * string turned unavailable, and forgets when it stops being so. A
 * string that stays unavailable keeps its first time. */
export function trackUnavailable(
  since: Partial<Record<keyof Provenance, number>>,
  initial: Provenance,
  now: () => number = Date.now,
): Provenance {
  for (const key of Object.keys(initial) as (keyof Provenance)[]) {
    if (isUnavailableProvenance(initial[key])) since[key] = now();
  }
  return new Proxy(initial, {
    set(target, prop, value) {
      const key = prop as keyof Provenance;
      if (typeof value === "string" && key in target) {
        if (!isUnavailableProvenance(value)) delete since[key];
        else if (since[key] === undefined) since[key] = now();
      }
      return Reflect.set(target, prop, value);
    },
  });
}

export function liveSource(
  cfg: Config,
  opts?: {
    standingAuto?: () => Promise<boolean>;
    // C3 health hook (#9571): fired when the laptop's OpenCode session
    // map cannot be read on an aggregator tick. Fire-and-forget.
    onLaptopUnreachable?: (detail: string) => void;
    onEvent?: (event: NewStreamEvent) => void;
    hasEvent?: (kind: string, ref: string) => Promise<boolean>;
    // The handler's return is the ingestion acknowledgment (#3321,
    // Codex P2 on PR #5141): `false`, or a result with failed > 0,
    // means the deliveries are NOT durable and the board baseline
    // must be retained so the next poll retries them. A handler
    // returning void is treated as acknowledged (legacy callers).
    onActivity?: (
      deliveries: ActivityDelivery[],
    ) =>
      | Promise<boolean | { failed: number; failedIds?: string[] } | void>
      | boolean
      | { failed: number; failedIds?: string[] }
      | void;
    /** Separate invalidation sink (#3977); complete Kaneo snapshots are
     *  keyed by a stable content fingerprint, never added to #1739/#3321. */
    onFreshness?: (input: FreshnessInput) => Promise<unknown> | unknown;
    // Kaneo polling-gap sink (#3321, Codex P2 on PR #5141): called
    // with (source, gapFrom, failureTime) while polls are failing or
    // partial, and with (source, gapFrom, null) on the first complete
    // poll after a gap, so the server can record the missed interval
    // as an activity gap and resolve it on recovery.
    onSourceGap?: (source: string, from: string, to: string | null) => Promise<void> | void;
    // Persisted ingestion seen-ids reader (#3321, Codex P2 on PR
    // #5141): on the first complete poll the live source seeds its
    // in-memory undated Kaneo sequence counters from the ids the
    // ingestion store has already persisted, so a restart cannot
    // reissue an undated delivery id that dedupe would discard.
    seenActivityIds?: (source: string) => Promise<readonly string[]> | readonly string[];
    /** #6815: usage-snapshot backend. Set only when
     *  PM_AGG_STORE_BACKEND=turso; otherwise the local snapshot
     *  directory is the store (the dev/test and rollback path). */
    snapshotRemote?: SnapshotsRemote;
    /** #8570 Phase 3: projector read seam. When present the live
     *  source reads projections through this reader instead of the
     *  PM_PROJECTOR_URL HTTP client — the seam an in-process
     *  projector module will plug. Absent, the HTTP client built
     *  from cfg.projector.baseUrl is the reader (unchanged). */
    projector?: ProjectorReader;
    /** #14060: optional, payload-free stage timings for the cold registry profile. */
    onRegistryTiming?: (stage: string, elapsedMs: number) => void;
  },
): Source {
  // #14065: when each facet's string last turned unavailable. Recorded
  // where the string is assigned (the proxy below), so the time is the
  // read that failed, not the first page that happened to look.
  const unavailableSince: Partial<Record<keyof Provenance, number>> = {};
  const provenance: Provenance = trackUnavailable(unavailableSince, {
    board: "fixtures",
    roadmap: "fixtures",
    items: "fixtures",
    comments: "fixtures",
    quota: "fixtures",
    usage: "fixtures",
    attention: "fixtures",
    orchestration: "fixtures",
    dns: "fixtures",
    registry: "fixtures",
    aa: "fixtures",
  });

  // #1139/#1140: the last orchestration diagnosis, recomputed on every
  // orchestration() read from the raw feed value — the honesty
  // surfaces (Source.diagnostics) read it from here, never from a
  // null section, so absent/invalid/stale stay distinguishable.
  let lastOrchestrationDiagnosis: SectionDiagnosis = { state: "absent" };
  // #3321: the previous board poll's Kaneo cards, for change diffing.
  // In-memory on purpose: a restart re-baselines silently, and the
  // ingestion store's persisted seen set is the durable dedupe.
  let prevKaneoCards: Map<string, KaneoCardSnapshot> | null = null;
  // #8570 Phase 3: the projector read seam. An injected reader wins
  // (tests, then the in-process projector module); otherwise the HTTP
  // client built from PM_PROJECTOR_URL is the reader — today's path,
  // unchanged. A null resolution means "no projector configured".
  const projectorReader: ProjectorReader | null =
    opts?.projector ?? (cfg.projector.baseUrl ? createHttpProjectorReader(cfg.projector.baseUrl) : null);
  // #9781: the briefs' latest-comments cache for this source instance.
  // The fetch seam keeps projectorLatestComments' fail-soft contract
  // (null = the whole batch failed); the fallback keeps the pre-cache
  // behaviour for never-seen refs whose projector read failed.
  const latestCommentsCache = new LatestCommentsCache(
    async (refs) => {
      if (!projectorReader) return null;
      const live = await projectorReader.latestComments(refs);
      if (live) provenance.comments = "live (projector)";
      return live;
    },
    // #14065 slice 3: a never-seen ref whose projector read failed
    // gets no comment at all in live mode, never a fixture comment.
    async () => {
      provenance.comments = COMMENTS_UNREACHABLE;
      return [];
    },
  );
  async function publishKaneoFreshness(board: readonly BoardItem[]): Promise<void> {
    if (!opts?.onFreshness) return;
    const cards = board
      .filter((item) => item.source === "kaneo")
      .map((item) => ({
        id: item.id,
        repo: item.repo,
        title: item.title,
        status: item.status,
        priority: item.priority ?? null,
        updatedAt: item.updatedAt ?? null,
        kaneoUrl: item.kaneoUrl ?? null,
        links: item.links.map((link) => `${link.relation}:${link.ref}`).sort(),
      }))
      .sort((a, b) => a.id.localeCompare(b.id));
    const snapshot = JSON.stringify(cards);
    const digest = createHash("sha256").update(snapshot).digest("hex");
    const occurredAt = cards
      .map((card) => card.updatedAt)
      .filter((value): value is string => typeof value === "string" && Number.isFinite(Date.parse(value)))
      .sort((a, b) => Date.parse(a) - Date.parse(b))
      .at(-1);
    try {
      // Repeated complete polls use the same stable key. If the journal
      // is unavailable, the next poll retries; no raw card payload is
      // persisted and only canonical data is reread by consumers.
      await opts.onFreshness({
        eventId: `kaneo:${digest}`,
        source: "kaneo",
        scope: ["board"],
        occurredAt: occurredAt ? new Date(occurredAt).toISOString() : null,
        reason: "source-event",
      });
    } catch (err) {
      console.error(
        `[freshness] WARNING: kaneo invalidation publish failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }
  // #3321: per-card ingested-transition counters (the `seq` on
  // KaneoCardSnapshot), kept outside the snapshot map so a card that
  // leaves the board and later reappears resumes its count instead
  // of restarting at a colliding undated delivery id. A card's count
  // only advances when its change delivery is acknowledged.
  const kaneoCardSeq = new Map<string, number>();
  // #3321: when the current Kaneo polling gap opened (first failed
  // or partial poll), or null when polls are healthy.
  let kaneoGapFrom: string | null = null;
  async function noteKaneoGap(at: Date): Promise<void> {
    if (!kaneoGapFrom) kaneoGapFrom = at.toISOString();
    if (!opts?.onSourceGap) return;
    try {
      await opts.onSourceGap("kaneo", kaneoGapFrom, at.toISOString());
    } catch (err) {
      console.error(`[activity] WARNING: kaneo gap record failed: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
  // #3321: whether this process has already sent a gap-recovery
  // reconciliation. A gap recorded just before a restart is open in
  // the persisted store but invisible to this process (kaneoGapFrom
  // starts null), so the FIRST complete poll after startup reports
  // recovery even with no in-memory gap — the server's sink resolves
  // every open gap for the source — and later healthy polls do not
  // repeat it (Codex P2, PR #5141).
  let kaneoGapReconciled = false;
  async function noteKaneoRecovered(): Promise<void> {
    const from = kaneoGapFrom;
    if (!from && kaneoGapReconciled) return;
    kaneoGapReconciled = true;
    kaneoGapFrom = null;
    if (!opts?.onSourceGap) return;
    try {
      // On the startup reconciliation there is no in-memory gap, so
      // `from` is empty; the sink resolves open gaps by source when
      // `to` is null and does not use `from`.
      await opts.onSourceGap("kaneo", from ?? "", null);
    } catch (err) {
      console.error(
        `[activity] WARNING: kaneo gap recovery record failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }
  // #3321: seed the undated sequence counters from the ingestion
  // store's persisted seen ids, once, before the first diff. The
  // counters are in-memory; without this a restarted process starts
  // them at zero and its next undated transition reuses an id the
  // store already saw, so dedupe silently discards a genuine change
  // (Codex P2, PR #5141). Seeding only ever raises a counter.
  let kaneoSeqSeeded = false;
  async function seedKaneoSeqFromPersisted(): Promise<void> {
    if (kaneoSeqSeeded || !opts?.seenActivityIds) return;
    try {
      const ids = await opts.seenActivityIds("kaneo");
      for (const [cardId, seq] of maxUndatedSeqByCard(ids)) {
        if (seq > (kaneoCardSeq.get(cardId) ?? 0)) kaneoCardSeq.set(cardId, seq);
      }
      kaneoSeqSeeded = true;
    } catch (err) {
      console.error(
        `[activity] WARNING: kaneo seq seeding from persisted seen ids failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }
  /** Advance the Kaneo baseline to `cards` (whose `seq` fields carry
   *  the pre-change counters): bump the stored counter for every card
   *  that appeared or changed status vs the old baseline, keep it for
   *  unchanged cards. Only call once the change deliveries for this
   *  transition are acknowledged durable — or when there were none. */
  function advanceKaneoBaseline(cards: readonly KaneoCardSnapshot[], retain?: ReadonlySet<string>): void {
    const next = new Map<string, KaneoCardSnapshot>();
    for (const c of cards) {
      // Partial ingestion failure (Codex P2, PR #5141): a card whose
      // delivery was NOT acknowledged keeps its previous baseline
      // entry (and its seq counter), so the next poll re-diffs exactly
      // that card with the same stable delivery ids; acknowledged
      // cards advance normally, so their later moves are never lost
      // behind another card's retry.
      if (retain?.has(c.id)) {
        const before = prevKaneoCards?.get(c.id);
        if (before) next.set(c.id, before);
        continue;
      }
      const before = prevKaneoCards?.get(c.id);
      const changed = !before || before.status !== c.status;
      const seq = changed ? (c.seq ?? 0) + 1 : (c.seq ?? 0);
      if (changed) kaneoCardSeq.set(c.id, seq);
      next.set(c.id, { ...c, seq: kaneoCardSeq.get(c.id) ?? seq });
    }
    prevKaneoCards = next;
  }
  // #3321: serialize the whole diff -> ingest -> baseline-advance
  // sequence across board() calls (Codex P2, PR #5141). board()
  // callers (boardContext, searchContext, page renders) run
  // concurrently; while one poll awaits its ingestion acknowledgment
  // the shared baseline must not be read by a second poll, or that
  // poll diffs against the pre-change baseline and derives
  // deliveries for a transition that never happened (A->C instead
  // of B->C). A failed step does not wedge the chain.
  let kaneoIngestionChain: Promise<void> = Promise.resolve();
  function enqueueKaneoIngestion(fn: () => Promise<void>): Promise<void> {
    const run = kaneoIngestionChain.then(fn, fn);
    kaneoIngestionChain = run.then(
      () => {},
      () => {},
    );
    return run;
  }
  // #3321: gap transitions take the SAME chain (Codex P2, PR #5141
  // round 4). A failed or partial poll that notes its gap immediately
  // can interleave with a complete poll already queued behind a
  // blocked ingestion: the queued poll's recovery then resolves a
  // gap that opened AFTER its successful observation, marking an
  // ongoing outage backfilled with no successful poll since the
  // failure. Queuing the gap behind the ingestion orders every
  // gap/recovery transition by the poll that produced it.
  function enqueueKaneoGap(at: Date): Promise<void> {
    return enqueueKaneoIngestion(() => noteKaneoGap(at));
  }
  // #1739: the last orchestration run whose publish was recorded in
  // the event log, plus its tier membership — a new runId is a publish
  // step, and the tier diff between successive publishes is the
  // tier-change stream.
  let lastOrchEventRunId: string | null = null;
  let lastOrchTierById = new Map<string, string>();
  // #1138: the merged registry total from the last registry() read —
  // the freshness chip counts THIS (the same number /sessions renders
  // in its header), never the per-read incoming batch.
  let lastRegistryMergedCount: number | null = null;

  async function kaneoCookieHeader(): Promise<string> {
    if (!cfg.kaneo.email || !cfg.kaneo.password) throw new Error("no kaneo credentials");
    const res = await fetch(`${cfg.kaneo.baseUrl}/api/auth/sign-in/email`, {
      method: "POST",
      headers: { "Content-Type": "application/json", Origin: cfg.kaneo.origin },
      body: JSON.stringify({ email: cfg.kaneo.email, password: cfg.kaneo.password }),
      signal: AbortSignal.timeout(8000),
    });
    const setCookie = res.headers.get("set-cookie") ?? "";
    const cookie = setCookie.split(";")[0];
    if (!res.ok || !cookie) throw new Error(`kaneo sign-in failed (${res.status})`);
    return cookie;
  }

  // Kaneo's session cookie is valid for a week; cache it for the process.
  let cookieCache: { value: string; at: number } | null = null;
  async function kaneoCookie(): Promise<string> {
    if (cookieCache && Date.now() - cookieCache.at < 3600_000) return cookieCache.value;
    const value = await kaneoCookieHeader();
    cookieCache = { value, at: Date.now() };
    return value;
  }

  // Slice-2 coverage state: what the last attention read actually saw,
  // so the coverage note describes reality rather than config.
  let lastFeed: FleetFeed | null = null;
  let laptopSeen: boolean | null = null;
  // The collector publishes snapshots by atomic replacement. Compare file
  // identity/metadata before parsing so a stable feed does not sanitize its
  // full 28k-session registry again on every search request.
  let feedCache: { fingerprint: string; value: FleetFeed | null } | null = null;
  let feedInFlight: Promise<FleetFeed | null> | null = null;
  async function getFeed(): Promise<FleetFeed | null> {
    if (feedInFlight) return feedInFlight;
    const pending = (async () => {
      let fingerprint: string | null = null;
      const statStarted = performance.now();
      try {
        const info = await stat(cfg.feedFile, { bigint: true });
        fingerprint = `${info.dev}:${info.ino}:${info.size}:${info.mtimeNs}:${info.ctimeNs}`;
      } catch {
        // Keep the existing fail-soft read path below for missing/unreadable
        // feed files; no cache key means the next call retries the stat.
      } finally {
        opts?.onRegistryTiming?.("feedStatMs", performance.now() - statStarted);
      }
      if (fingerprint !== null && feedCache?.fingerprint === fingerprint) {
        if (feedCache.value) lastFeed = feedCache.value;
        return feedCache.value;
      }
      const feed = await loadFeed(cfg.feedFile, opts?.onRegistryTiming);
      if (fingerprint !== null && feed) feedCache = { fingerprint, value: feed };
      else feedCache = null;
      if (feed) lastFeed = feed;
      return feed;
    })().finally(() => {
      feedInFlight = null;
    });
    feedInFlight = pending;
    return pending;
  }

  // The laptop's OpenChamber-managed OpenCode server: port + password
  // are read from its state file at request time (the port changes
  // across restarts). Mapped sessions are cached for 45 s (#890).
  let laptopCache: { value: MappedSessions; at: number } | null = null;
  // #5082 (2026-11-14): a failed map is remembered briefly, and one
  // in-flight map is shared between concurrent callers.
  // mapServerSessions walks up to ~120 sequential fetches with 10 s
  // aborts, so when a server stalls, one attempt costs 6-10.5 s
  // (measured live) — and with success-only caching, EVERY caller
  // paid that stall again: registry() runs on the request path of
  // /program, /api/program.json and /board (via commentFormOpts),
  // and pool-quota-steward run 381 watched three sequential
  // assemblies each pay ~10.5 s, two of them crossing the dashboard
  // deadline into 503s. The 15 s negative window matches the
  // failure's timescale (a stalled server recovers in seconds to
  // minutes); a null map already reads as "unreachable on the last
  // read" to the coverage facet, so holding it briefly changes no
  // one's story, only how often the stall is re-paid.
  let laptopFailureAt = 0;
  let laptopInFlight: Promise<MappedSessions | null> | null = null;
  const LAPTOP_FAILURE_CACHE_MS = 15_000;
  // #1226: the Needs-Drew label census asks each repository's list of
  // open issues by label (8 requests per sweep; the search API until
  // #14103, which GitHub refuses some tokens in the form it was asked). The
  // sweeper caches for 5 minutes and shares one in-flight sweep between
  // concurrent callers, so the three attention fragments rendering
  // together do not each pay that cost (#3970).
  const needsUserSweep = createNeedsUserSweeper(
    (url) => {
      const token = process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN;
      const headers: Record<string, string> = {
        Accept: "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        ...(token ? { Authorization: "Bearer " + token } : {}),
      };
      return getJson(url, headers);
    },
    {},
    // Half as often with no token: see needsUserSweepTtlMs.
    { ttlMs: needsUserSweepTtlMs(Boolean(process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN)) },
  );
  // #9922: the Path to Phase 12 body feed — one GraphQL read of
  // #1235's body, cached for 5 minutes and shared in-flight (same
  // discipline as the Needs-Drew sweeper above), fail-soft to the
  // last good snapshot or null so a GitHub outage renders the panel
  // unavailable instead of breaking /program/<id>.
  let phase12Cache: { value: Phase12Snapshot; at: number } | null = null;
  let phase12InFlight: Promise<Phase12Snapshot | null> | null = null;
  async function phase12Snapshot(): Promise<Phase12Snapshot | null> {
    if (phase12Cache && Date.now() - phase12Cache.at < 5 * 60_000) return phase12Cache.value;
    if (!phase12InFlight) {
      phase12InFlight = (async () => {
        const token = process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN;
        if (!token) return phase12Cache?.value ?? null;
        try {
          const snap = await fetchIssueBodySnapshot(token);
          phase12Cache = { value: snap, at: Date.now() };
          return snap;
        } catch {
          return phase12Cache?.value ?? null;
        }
      })().finally(() => {
        phase12InFlight = null;
      });
    }
    return phase12InFlight;
  }
  // #9923 step 3: the F-item mapping feed — planning/roadmaps/id.md
  // in the code checkout, parsed and cached for 5 minutes, shared
  // in-flight and fail-soft to the last good snapshot or null (same
  // discipline as the phase12 feed above).
  let phaseMappingCache: { value: PhaseMappingSnapshot; at: number } | null = null;
  let phaseMappingInFlight: Promise<PhaseMappingSnapshot | null> | null = null;
  async function phaseMappingSnapshot(): Promise<PhaseMappingSnapshot | null> {
    if (phaseMappingCache && Date.now() - phaseMappingCache.at < 5 * 60_000) return phaseMappingCache.value;
    if (!phaseMappingInFlight) {
      phaseMappingInFlight = (async () => {
        try {
          const snap = await loadPhaseMapping(cfg.codeCheckout);
          if (snap) phaseMappingCache = { value: snap, at: Date.now() };
          return snap ?? phaseMappingCache?.value ?? null;
        } catch {
          return phaseMappingCache?.value ?? null;
        }
      })().finally(() => {
        phaseMappingInFlight = null;
      });
    }
    return phaseMappingInFlight;
  }
  // #1108 remainder: per-project derived docs (roadmap description
  // + newest doc/ status record) from the code checkout, cached per
  // slug for 5 minutes and shared in-flight, fail-soft to the last
  // good snapshot or null (same discipline as the phaseMapping feed
  // above).
  const projectDocCache = new Map<string, { value: ProjectDocSnapshot; at: number }>();
  const projectDocInFlight = new Map<string, Promise<ProjectDocSnapshot | null>>();
  async function projectDocSnapshot(target: ProjectDocTarget): Promise<ProjectDocSnapshot | null> {
    const cached = projectDocCache.get(target.slug);
    if (cached && Date.now() - cached.at < 5 * 60_000) return cached.value;
    let inFlight = projectDocInFlight.get(target.slug);
    if (!inFlight) {
      inFlight = (async () => {
        try {
          const snap = await loadProjectDoc(cfg.codeCheckout, target);
          if (snap) projectDocCache.set(target.slug, { value: snap, at: Date.now() });
          return snap ?? projectDocCache.get(target.slug)?.value ?? null;
        } catch {
          return projectDocCache.get(target.slug)?.value ?? null;
        }
      })().finally(() => {
        projectDocInFlight.delete(target.slug);
      });
      projectDocInFlight.set(target.slug, inFlight);
    }
    return inFlight;
  }
  // #9924: the Build health snapshot — Actions API reads for the
  // id-gating lanes + the e2e nightly, cached for 5 minutes and
  // shared in-flight (same discipline as the phase12 feed above),
  // fail-soft to the last good snapshot or null.
  let buildHealthCache: { value: BuildHealthSnapshot; at: number } | null = null;
  let buildHealthInFlight: Promise<BuildHealthSnapshot | null> | null = null;
  async function buildHealthSnapshot(): Promise<BuildHealthSnapshot | null> {
    if (buildHealthCache && Date.now() - buildHealthCache.at < 5 * 60_000) return buildHealthCache.value;
    if (!buildHealthInFlight) {
      buildHealthInFlight = (async () => {
        try {
          const token = process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN ?? null;
          const snap = await fetchBuildHealthSnapshot(token);
          buildHealthCache = { value: snap, at: Date.now() };
          return snap;
        } catch {
          return buildHealthCache?.value ?? null;
        }
      })().finally(() => {
        buildHealthInFlight = null;
      });
    }
    return buildHealthInFlight;
  }
  // #9926: the readiness panel's two extra reads — #534's body
  // (design checklist) through the phase12 body feed, and PR
  // cross-references from each F-item issue's timeline. Both cached
  // for 5 minutes and shared in-flight, fail-soft like the feeds
  // above: a failed timeline read drops that issue's PRs, never
  // the panel.
  let phase12DesignCache: { value: Phase12Snapshot; at: number } | null = null;
  let phase12DesignInFlight: Promise<Phase12Snapshot | null> | null = null;
  async function phase12DesignSnapshot(): Promise<Phase12Snapshot | null> {
    if (phase12DesignCache && Date.now() - phase12DesignCache.at < 5 * 60_000) return phase12DesignCache.value;
    if (!phase12DesignInFlight) {
      phase12DesignInFlight = (async () => {
        const token = process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN;
        if (!token) return phase12DesignCache?.value ?? null;
        try {
          const snap = await fetchIssueBodySnapshot(token, fetch, () => new Date(), F12_DESIGN_ISSUE_NUMBER);
          phase12DesignCache = { value: snap, at: Date.now() };
          return snap;
        } catch {
          return phase12DesignCache?.value ?? null;
        }
      })().finally(() => {
        phase12DesignInFlight = null;
      });
    }
    return phase12DesignInFlight;
  }
  let f12PrRefsCache: { value: Map<number, F12PrRef[]>; at: number } | null = null;
  let f12PrRefsInFlight: Promise<Map<number, F12PrRef[]> | null> | null = null;
  async function f12PrRefsSnapshot(): Promise<Map<number, F12PrRef[]> | null> {
    if (f12PrRefsCache && Date.now() - f12PrRefsCache.at < 5 * 60_000) return f12PrRefsCache.value;
    if (!f12PrRefsInFlight) {
      f12PrRefsInFlight = (async () => {
        const snap = await phase12Snapshot();
        if (!snap) return f12PrRefsCache?.value ?? null;
        const token = process.env.PM_AGG_GITHUB_TOKEN ?? process.env.GITHUB_TOKEN;
        const headers: Record<string, string> = {
          Accept: "application/vnd.github+json",
          "X-GitHub-Api-Version": "2022-11-28",
          "User-Agent": "pm-aggregator-f12-readiness",
          ...(token ? { Authorization: `Bearer ${token}` } : {}),
        };
        const out = new Map<number, F12PrRef[]>();
        await Promise.all(
          parseF12Items(snap.body).map(async (item) => {
            try {
              const res = await fetch(
                `https://api.github.com/repos/developing-today/code/issues/${item.issueNumber}/timeline?per_page=100`,
                { headers, signal: AbortSignal.timeout(20_000) },
              );
              if (!res.ok) return;
              out.set(item.issueNumber, parseTimelinePrRefs(await res.json()));
            } catch {
              // One issue's timeline failing drops only its PR column.
            }
          }),
        );
        f12PrRefsCache = { value: out, at: Date.now() };
        return out;
      })().finally(() => {
        f12PrRefsInFlight = null;
      });
    }
    return f12PrRefsInFlight;
  }
  // #1116: a laptop leg's health, tracked per state file so the
  // attention provenance can say which legs are dead instead of the
  // failure staying silent. Before this, the OpenChamber-managed
  // server's state file went stale on 2026-10-29 and the leg died
  // unnoticed for days, leaving attention single-legged.
  const laptopLegs: { standing: boolean | null; openchamber: boolean | null } = {
    standing: null,
    openchamber: null,
  };
  async function laptopMapped(): Promise<MappedSessions | null> {
    if (laptopCache && Date.now() - laptopCache.at < 45_000) return laptopCache.value;
    if (!laptopInFlight) {
      if (Date.now() - laptopFailureAt < LAPTOP_FAILURE_CACHE_MS) return null;
      laptopInFlight = (async () => {
        const started = performance.now();
        const mapped = await mapLaptopServers();
        opts?.onRegistryTiming?.("laptopMapMs", performance.now() - started);
        if (mapped) {
          laptopCache = { value: mapped, at: Date.now() };
        } else {
          laptopFailureAt = Date.now();
          opts?.onLaptopUnreachable?.("laptop OpenCode session map unreachable on aggregator tick");
        }
        return mapped;
      })().finally(() => {
        laptopInFlight = null;
      });
    }
    return laptopInFlight;
  }

  async function mapLaptopServers(): Promise<MappedSessions | null> {
    // Leg 1: the standing OpenCode server (opencode.service) — its own
    // state file carries the current url + password and is rewritten
    // on every restart, so this leg survives the restart churn that
    // emptied the collector feed in the 2026-11-10 fixture incident.
    try {
      const state = JSON.parse(await readFile(cfg.opencodeServerStateFile, "utf8")) as {
        url?: string;
        password?: string;
      };
      if (state.url && state.password) {
        const mapped = await mapServerSessions({ baseUrl: state.url, password: state.password }, Date.now(), {
          source: "opencode-laptop",
        });
        laptopLegs.standing = mapped !== null;
        if (mapped) return mapped;
      } else {
        laptopLegs.standing = false;
      }
    } catch {
      laptopLegs.standing = false;
      /* this leg fails soft; the OpenChamber leg is tried next */
    }
    // Leg 2: the OpenChamber-managed server, when one is running.
    try {
      const state = JSON.parse(await readFile(cfg.openchamberStateFile, "utf8")) as {
        port?: number;
        password?: string;
      };
      if (!state.port || !state.password) {
        laptopLegs.openchamber = false;
        return null;
      }
      const mapped = await mapServerSessions(
        { baseUrl: "http://127.0.0.1:" + state.port, password: state.password },
        Date.now(),
        { source: "opencode-laptop" },
      );
      laptopLegs.openchamber = mapped !== null;
      if (!mapped) return null;
      return mapped;
    } catch {
      laptopLegs.openchamber = false;
      return null;
    }
  }
  function laptopLegsNote(): string {
    const bits: string[] = [];
    if (laptopLegs.standing === false) bits.push("standing-server leg down");
    if (laptopLegs.openchamber === false) bits.push("openchamber leg down");
    return bits.length ? " [laptop legs: " + bits.join(", ") + "]" : "";
  }

  async function laptopSessions(): Promise<SessionFeedEntry[] | null> {
    const mapped = await laptopMapped();
    return mapped ? mapped.entries : null;
  }

  // The durable identity registry (#906 §3): records from the feed and
  // the laptop's live server are merged into a store file on every
  // read, so sessions outlive the feed's attention window. The store
  // is the aggregator's own data (like comments.json); a failed write
  // never breaks the read.
  let registryStore: SessionRecord[] | null = null;
  let registryNeedsPersist = false;
  let registryWriteChain: Promise<void> = Promise.resolve();
  let registryWriteSeq = 0;
  // Registry consumers include search, which builds a query index over
  // this array. Keep the same immutable snapshot while the input feed
  // generation and cached laptop map are unchanged; otherwise repeated
  // reads would redo the merge and invalidate that index on every query.
  let registrySnapshotInitialized = false;
  let registryInFlight: Promise<SessionRecord[]> | null = null;
  let registrySnapshotFeed: FleetFeed | null = null;
  let registrySnapshotLaptop: MappedSessions | null = null;
  function rememberRegistrySnapshot(feed: FleetFeed | null, mapped: MappedSessions | null): void {
    registrySnapshotInitialized = true;
    registrySnapshotFeed = feed;
    registrySnapshotLaptop = mapped;
  }
  async function loadRegistryStore(): Promise<SessionRecord[]> {
    if (registryStore) return registryStore;
    try {
      const parsed: unknown = JSON.parse(await readFile(cfg.registryFile, "utf8"));
      const loaded = Array.isArray(parsed) ? parsed.filter(isSessionRecord) : [];
      const migration = migrateRegistryProvenance(loaded);
      registryStore = migration.records;
      registryNeedsPersist = migration.changed;
    } catch {
      registryStore = [];
    }
    return registryStore;
  }
  async function mergeIntoRegistry(incoming: SessionRecord[]): Promise<SessionRecord[]> {
    const current = await loadRegistryStore();
    const preparedIncoming = migrateRegistryProvenance(incoming).records;
    const merged = mergeRecords(current, preparedIncoming);
    const changed = registryNeedsPersist || merged.length !== current.length || merged.some((r, i) => r !== current[i]);
    // #1739: the session registry merge is one of the event log's
    // writers — a session entering the registry is a session outcome
    // in the cross-stack stream. Fire-and-forget: the callback the
    // server injects never throws into the merge (emitEvent swallows),
    // and the merge itself never waits on the event write.
    if (opts?.onEvent && changed) {
      const known = new Set(current.map((r) => `${r.source}:${r.id}`));
      for (const r of merged.filter((x) => !known.has(`${x.source}:${x.id}`))) {
        try {
          opts.onEvent({
            actor: "aggregator",
            kind: "session-outcome",
            ref: `session:${r.source}:${r.id}`,
            summary: capUnits(`session ${r.label} (${r.agentLabel}) merged into the registry`, 500),
          });
        } catch (err) {
          console.error(
            `[events] WARNING: session event callback failed: ${err instanceof Error ? err.message : String(err)}`,
          );
        }
      }
    }
    registryStore = merged;
    if (changed) {
      // Serialized writes + unique temp path per write (#1509): the
      // pid-only temp path raced concurrent merges the same way the
      // comments/actions stores did, and the catch below hid the loss.
      const write = registryWriteChain.then(async () => {
        await mkdir(dirname(cfg.registryFile), { recursive: true });
        const tmp = `${cfg.registryFile}.tmp-${process.pid}-${++registryWriteSeq}`;
        await writeFile(tmp, JSON.stringify(merged, null, 2));
        await rename(tmp, cfg.registryFile);
      });
      registryWriteChain = write.catch(() => {});
      try {
        await write;
        registryNeedsPersist = false;
      } catch {
        registryNeedsPersist = true;
        /* durability is best-effort; the in-memory merge still serves */
      }
    }
    return merged;
  }

  // The quota view with the gatherer's quota-current overlay applied —
  // the same view quota() serves. Usage-derived quota flags/actions must
  // come from THIS view, not the unoverlaid feed quota (Codex P2,
  // PR #4695): a pool the gatherer now reports healthy must clear its
  // walled/high-usage actions on the usage strip too.
  async function overlayCurrent(base: QuotaView): Promise<QuotaView> {
    const standalone = await readQuotaHeartbeatFile(cfg.quotaHeartbeatFile);
    const res = await readQuotaCurrentFile(cfg.quotaCurrentFile);
    if (res.verdict === "ok" && res.file)
      return overlayQuotaCurrent(base, {
        ...res.file,
        heartbeat: latestQuotaHeartbeat(res.file.heartbeat, standalone)!,
      });
    if (res.verdict === "transport") {
      console.error(
        `[quota] WARNING: quota-current read transport failure (${res.error ?? "unknown"}) — base view stands (#10816)`,
      );
    } else if (res.verdict === "unparseable") {
      console.error(
        `[quota] WARNING: quota-current file unparseable (${res.error ?? "unknown"}) — base view stands (#10816)`,
      );
    }
    return standalone ? overlayStandaloneQuotaHeartbeat(base, standalone) : base;
  }

  // #9920: the read-only fleet-queue collector — POST /health +
  // /list (rich) against the laptop queue-broker with the agent
  // token from its file, cached 60s and shared in-flight. Fail-soft:
  // a failed read re-serves the last good snapshot forced stale
  // (available=false, error named), or the unavailable snapshot
  // when nothing good exists yet — never a throw into a page.
  let queueCache: { value: QueueSnapshot; at: number } | null = null;
  let queueInFlight: Promise<QueueSnapshot> | null = null;
  // Q8: the queue history cursor is process-local and monotonic. A
  // restart safely replays from zero because history rows are immutable.
  let queueHistoryCursor = 0;
  async function queueSnapshot(): Promise<QueueSnapshot> {
    if (queueCache && Date.now() - queueCache.at < 60_000) {
      const v = queueCache.value;
      return { ...v, stale: v.stale || Date.now() - v.fetchedAt > QUEUE_STALE_MS };
    }
    if (!queueInFlight) {
      queueInFlight = (async () => {
        try {
          const token = await readBrokerToken(cfg.queueBrokerTokenFile);
          if (!token) throw new Error(`queue broker token file unreadable: ${cfg.queueBrokerTokenFile}`);
          const snap = await fetchQueueSnapshot(
            cfg.queueBrokerUrl,
            token,
            undefined,
            undefined,
            200,
            queueHistoryCursor,
          );
          if (snap.history?.available) queueHistoryCursor = snap.history.cursor;
          queueCache = { value: snap, at: Date.now() };
          return snap;
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          if (queueCache) {
            return { ...queueCache.value, available: false, stale: true, errors: [msg] };
          }
          return unavailableQueueSnapshot(Date.now(), msg);
        }
      })().finally(() => {
        queueInFlight = null;
      });
    }
    return queueInFlight;
  }
  return {
    async board() {
      try {
        // A failed Kaneo poll (auth or task reads) is an activity
        // gap, not just a fixtures fallback (#3321, Codex P2 on
        // PR #5141): record the missed interval via onSourceGap
        // before rethrowing into the fixtures path below.
        let cookie: string;
        let kaneoResult: { items: BoardItem[]; complete: boolean };
        try {
          cookie = await kaneoCookie();
          kaneoResult = await kaneoBoard(cfg, cookie);
        } catch (err) {
          await enqueueKaneoGap(new Date());
          throw err;
        }
        const board = kaneoResult.items;
        // #3321: Kaneo activity ingestion — diff this poll against the
        // previous one and hand the changes to the server's ingestion
        // hook. The first poll after start is a silent baseline (no
        // deliveries): pre-start changes are not claimed as history,
        // and dedupe lives in the ingestion store, so re-diffs of the
        // same change never re-emit. Fire-and-forget like onEvent.
        if (!kaneoResult.complete) {
          // Partial poll (#3321, Codex P2 on PR #5141): cards from
          // the failed reads are missing, so diffing would invent
          // appearance events for them when the reads recover, and
          // replacing the baseline would lose their last known
          // state. Skip diffing AND baseline replacement, and record
          // the poll as an activity gap; the next complete poll
          // diffs against the preserved baseline.
          console.error(
            "[activity] WARNING: kaneo board poll was partial; activity diff skipped and baseline preserved",
          );
          await enqueueKaneoGap(new Date());
        } else {
          await enqueueKaneoIngestion(async () => {
            await seedKaneoSeqFromPersisted();
            await noteKaneoRecovered();
            await publishKaneoFreshness(board);
            try {
              const cards: KaneoCardSnapshot[] = board
                .filter((b) => b.source === "kaneo")
                .map((b) => ({
                  id: b.id,
                  status: b.status,
                  title: b.title,
                  seq: kaneoCardSeq.get(b.id) ?? prevKaneoCards?.get(b.id)?.seq ?? 0,
                  ...(b.updatedAt ? { updatedAt: b.updatedAt } : {}),
                  ...(b.kaneoUrl ? { kaneoUrl: b.kaneoUrl } : {}),
                }));
              if (!prevKaneoCards) {
                // First poll: silent baseline, no deliveries, and the
                // seq counters do not advance (nothing was ingested).
                prevKaneoCards = new Map(cards.map((c) => [c.id, c]));
              } else if (opts?.onActivity) {
                const deliveries = kaneoChangeDeliveries(prevKaneoCards, cards);
                if (!deliveries.length) {
                  advanceKaneoBaseline(cards);
                } else {
                  // Await the ingestion acknowledgment before
                  // discarding the previous snapshot (Codex P2,
                  // PR #5141): if the append failed, the baseline —
                  // and the seq counters — stay put, so the next poll
                  // re-diffs the same change with the same stable
                  // delivery ids and the ingestion store can retry it
                  // (deliveries it did persist dedupe as duplicates).
                  const ack = await opts.onActivity(deliveries);
                  const failed =
                    ack === false ? deliveries.length : typeof ack === "object" && ack !== null ? (ack.failed ?? 0) : 0;
                  const failedIds =
                    typeof ack === "object" && ack !== null && Array.isArray(ack.failedIds) ? ack.failedIds : null;
                  if (failed === 0) {
                    advanceKaneoBaseline(cards);
                  } else if (failedIds) {
                    // Advance every acknowledged card; retain only the
                    // failed deliveries' cards for retry (Codex P2,
                    // PR #5141).
                    const failedCards = new Set(
                      deliveries.filter((d) => failedIds.includes(d.sourceId)).map((d) => d.ref),
                    );
                    console.error(
                      `[activity] WARNING: ${failed} kaneo deliveries were not ingested; ` +
                        "baseline retained for the failed cards only, so the next poll retries them",
                    );
                    advanceKaneoBaseline(cards, failedCards);
                  } else {
                    console.error(
                      `[activity] WARNING: ${failed} kaneo deliveries were not ingested; ` +
                        "board baseline retained so the next poll retries them",
                    );
                  }
                }
              } else {
                advanceKaneoBaseline(cards);
              }
            } catch (err) {
              console.error(
                `[activity] WARNING: kaneo change diff failed: ${err instanceof Error ? err.message : String(err)}`,
              );
            }
          });
        }
        // A successfully fetched board is live data even when the
        // done policy (#1146) filters it to empty: falling through to
        // fixtures would replace the real (empty) board with
        // illustrative work and hide the orchestrator in-flight lane
        // merged below. Fixtures are only for a failed fetch (catch).
        provenance.board = "live (Kaneo; done aged out after 7 days, retired ROADMAP Done-table cards filtered)";
        let merged = board;
        if (projectorReader) {
          const { entries, linksDegraded } = await enrichWithRegistryLinks(projectorReader, board, (b) => b.id);
          merged = entries;
          // #8570: a dead registry degrades the links visibly — the board
          // stays up on the Kaneo cards, and the chip names the outage
          // instead of claiming "+ projector links" for links not fetched.
          provenance.board = linksDegraded
            ? "live (Kaneo + projector links unavailable (registry unreachable); done aged out after 7 days, retired ROADMAP Done-table cards filtered)"
            : "live (Kaneo + projector links; done aged out after 7 days, retired ROADMAP Done-table cards filtered)";
        }
        // In-flight lane (see inFlightBoardItems above): synthetic
        // entries from the fleet feed's orchestration section — the
        // same feed read this source already uses for quota and
        // orchestration — merged ahead of the Kaneo cards. The lane
        // fails soft: no feed / no section = the Kaneo board alone.
        try {
          const feed = await getFeed();
          const orchSection = feed?.orchestration ? normalizeOrchestrationSection(feed.orchestration) : null;
          if (orchSection) {
            const inFlight = inFlightBoardItems(orchSection, merged);
            if (inFlight.length) {
              provenance.board += ` + orchestrator in-flight (${inFlight.length} lined-up, section ${orchSection.generatedAt})`;
              merged = [...inFlight, ...merged];
            }
          }
        } catch {
          /* the Kaneo board still renders without the lane */
        }
        return merged;
      } catch (err) {
        // #14065: live mode never renders the demo board as if it were
        // real work. A failed Kaneo read is an outage state, not
        // content: serve an empty board with the cause named in
        // provenance (the attention path's #1116 contract).
        const reason = err instanceof Error ? err.message : String(err);
        console.error(`[board] kaneo unreachable (${reason}) — serving empty, NOT fixtures`);
        provenance.board = `unavailable (kaneo unreachable: ${reason}; fixtures withheld in live mode)`;
      }
      return [];
    },
    async roadmap() {
      try {
        const rows = await gristRoadmap(cfg);
        if (rows.length > 0) {
          let merged = rows;
          let label = "live (Grist)";
          if (projectorReader) {
            const { entries, linksDegraded } = await enrichWithRegistryLinks(projectorReader, rows, (r) => r.subject);
            merged = entries;
            // #8570: same degraded-links honesty as the board path above.
            label = linksDegraded
              ? "live (Grist + projector links unavailable (registry unreachable))"
              : "live (Grist + projector links)";
          }
          // #1738: merge the repos' own roadmap files in alongside the
          // Grist rows. The repo-file read never throws (its failures
          // are section states), but guard anyway: a broken repo source
          // must never take the Grist roadmap down with it. Empty
          // sections name their state + reason in the label (#1500).
          try {
            const repo = await readRepoRoadmaps(cfg);
            const out = mergeRoadmapRows(merged, repo.rows);
            merged = out.rows;
            const sections = repo.sections.map(describeRepoRoadmapSection).join("; ");
            label += ` + repo files (${sections}${out.collapsedCount ? `; ${out.collapsedCount} grist duplicate(s) collapsed` : ""})`;
          } catch (err) {
            label += ` + repo files (unreadable: ${err instanceof Error ? err.message : err})`;
          }
          provenance.roadmap = label;
          return merged;
        }
        // #14065: Grist answered with no rows. That is not a reason to
        // show invented roadmap rows: name it and serve nothing.
        provenance.roadmap = "unavailable (grist returned no roadmap rows; fixtures withheld in live mode)";
      } catch (err) {
        // #14065: as on the board path, a failed read is an outage
        // state, never fixture content in live mode.
        const reason = err instanceof Error ? err.message : String(err);
        console.error(`[roadmap] grist unreachable (${reason}) — serving empty, NOT fixtures`);
        provenance.roadmap = `unavailable (grist unreachable: ${reason}; fixtures withheld in live mode)`;
      }
      return [];
    },
    async items(refs) {
      // #910 stage 5: the fleet feed's GitHub Project pool is the
      // resolution source FIRST — the projector (deployed; the NixOS
      // module pins PM_PROJECTOR_URL to it) serves refs outside the
      // pool below, and the Projects-scope token cannot read arbitrary
      // issues, only the Project (whose items carry their linked
      // issue's state).
      const out = new Map<RefKey, GhItem>();
      const feed = await getFeed();
      // #2399: the pool enters through the single feed gate (fail-soft,
      // edge-aware), shared with projects() below.
      const pool = poolFromFeed(feed);
      if (pool.length && refs.length) {
        const byRef = new Map(pool.map((p) => [p.ref, p] as const));
        for (const ref of refs) {
          const p = byRef.get(ref);
          if (p) out.set(ref, { ...poolItemToGhItem(p), resolution: "pool" });
        }
      }
      const remaining = refs.filter((r) => !out.has(r));
      let projectorServed = false;
      if (remaining.length) {
        let rest: Map<RefKey, GhItem> | null = null;
        if (projectorReader) {
          rest = await projectorReader.items(remaining).catch(() => null);
          if (rest && rest.size > 0) projectorServed = true;
        }
        // #1141: every served item carries its resolution source, so
        // fixture state can render as unverified and health can publish
        // the live-vs-fixture coverage ratio from the same pass.
        // #14065 slice 3: live mode never fills the gap with fixture
        // items. A ref neither the pool nor the projector resolves is
        // left out of the map, so pages count it as unresolved and the
        // provenance names why.
        if (rest && rest.size > 0) {
          for (const [k, v] of rest) out.set(k, { ...v, resolution: "projector" as ItemResolution });
        }
      }
      const poolServed = refs.length - remaining.length;
      const unresolved = refs.filter((r) => !out.has(r)).length;
      const projectorCause = projectorReader ? "projector unreachable" : "no projector configured";
      if (poolServed > 0 && feed) {
        provenance.items =
          `live (project pool · fleet feed · ${feedAgeText(feed.generatedAt)})` +
          (remaining.length
            ? projectorServed
              ? ` + projector for ${remaining.length} ref(s) outside the pool`
              : ` + unavailable for ${unresolved} ref(s) outside the pool (${projectorCause}; ${FIXTURES_WITHHELD})`
            : "");
      } else if (projectorServed) {
        provenance.items = "live (projector)";
      } else if (refs.length > 0 && unresolved > 0) {
        provenance.items = `unavailable (${pool.length > 0 ? "refs outside the project pool" : "no project pool in the fleet feed"} and ${projectorCause}; ${FIXTURES_WITHHELD})`;
      } else if (pool.length > 0 && feed) {
        // No refs were resolved this call (e.g. the /api/health
        // provenance prime, #1267): the facet is pool-backed all the
        // same — say so rather than leaving the fixture default
        // standing for a facet nobody happened to exercise yet.
        provenance.items = `live (project pool · fleet feed · ${feedAgeText(feed.generatedAt)})`;
      }
      return out;
    },
    async projects(): Promise<ProjectPoolItem[]> {
      const feed = await getFeed();
      return poolFromFeed(feed);
    },
    async projectsAvailable(): Promise<boolean> {
      const feed = await getFeed();
      return poolAvailableFromFeed(feed);
    },
    async designBoards() {
      return designBoardsFromFeed(await getFeed());
    },
    async projectAudit() {
      const feed = await getFeed();
      return projectAuditFromFeed(feed);
    },
    async needsDrew(): Promise<NeedsUserCensus | null> {
      return needsUserSweep();
    },
    async phase12(): Promise<Phase12Snapshot | null> {
      return phase12Snapshot();
    },
    async phaseMapping(): Promise<PhaseMappingSnapshot | null> {
      return phaseMappingSnapshot();
    },
    async projectDoc(target: ProjectDocTarget): Promise<ProjectDocSnapshot | null> {
      return projectDocSnapshot(target);
    },
    async buildHealth(): Promise<BuildHealthSnapshot | null> {
      return buildHealthSnapshot();
    },
    async phase12Design(): Promise<Phase12Snapshot | null> {
      return phase12DesignSnapshot();
    },
    async f12PrRefs(): Promise<Map<number, F12PrRef[]> | null> {
      return f12PrRefsSnapshot();
    },
    async queue(): Promise<QueueSnapshot | null> {
      return queueSnapshot();
    },
    async coverageCensus(): Promise<RepoCensus[] | null> {
      const feed = await getFeed();
      return coverageFromFeed(feed);
    },
    async comments(refs) {
      if (projectorReader) {
        const live = await projectorReader.comments(refs);
        if (live) {
          provenance.comments = "live (projector)";
          return live;
        }
        provenance.comments = COMMENTS_UNREACHABLE;
        return [];
      }
      // #14065 slice 3: no fixture comments in live mode.
      provenance.comments = COMMENTS_UNCONFIGURED;
      return [];
    },
    async latestComments(refs) {
      if (!projectorReader) {
        provenance.comments = COMMENTS_UNCONFIGURED;
        return [];
      }
      // #9781: ride the per-ref SWR cache (see LatestCommentsCache) —
      // the uncached fan-out made /program and /board pay an ~8.2 s
      // abort cliff on every request whenever the projector was slow.
      return latestCommentsCache.get(refs);
    },
    async quota() {
      // Slice 1 (#890): quota comes from the fleet feed file produced
      // on the sandbox by scripts/collect-fleet-feed.ts. A stale feed
      // keeps rendering, with its age in provenance; fixtures only when
      // no feed exists at all.
      // Stage 2 (#1151): the quota gatherer's quota-current.json —
      // written into this aggregator's own data dir on a 15-minute
      // tick — overlays the dated-read pools: fresh reads win, error /
      // stale reads surface as the pool's state. Fail-soft: a missing
      // or malformed file leaves the base view untouched.
      const feed = await getFeed();
      let view: QuotaView;
      if (feed) {
        provenance.quota = `live (fleet feed · ${feedAgeText(feed.generatedAt)} · collected ${feed.generatedAt})`;
        view = feed.quota;
        const dropped = feed.quotaDropped;
        if (
          dropped &&
          dropped.pools +
            dropped.credentials +
            dropped.windows +
            dropped.activeSessions +
            dropped.burn +
            dropped.poolFreshness +
            dropped.burnTokensPerMin >
            0
        ) {
          provenance.quota +=
            ` · sanitized at load: dropped ${dropped.pools} pool(s), ${dropped.credentials} credential row(s), ` +
            `${dropped.windows} window(s), ${dropped.activeSessions} active session(s), ` +
            `${dropped.burn} burn segment(s), ${dropped.poolFreshness} pool freshness value(s), ` +
            `${dropped.burnTokensPerMin} burn rate(s) (#2429/#3921/#4546)`;
        }
      } else {
        // #14065 slice 2: with no feed there are no quota numbers to
        // show. Fixture pools would read as real headroom, so serve an
        // empty view with the cause named (the board/roadmap contract).
        console.error("[quota] no fleet feed file — serving no pools, NOT fixtures");
        provenance.quota = "unavailable (no fleet feed file yet; fixtures withheld in live mode)";
        view = emptyQuotaView();
      }
      const standalone = await readQuotaHeartbeatFile(cfg.quotaHeartbeatFile);
      try {
        const res = await readQuotaCurrentFile(cfg.quotaCurrentFile);
        if (res.verdict === "ok" && res.file) {
          const file = { ...res.file, heartbeat: latestQuotaHeartbeat(res.file.heartbeat, standalone)! };
          provenance.quota += ` · gatherer ${file.generatedAt}`;
          const sanitized = file.sanitized;
          if (sanitized && sanitized.droppedProviders + sanitized.droppedWindows > 0) {
            provenance.quota += ` · sanitized quota-current: dropped ${sanitized.droppedProviders} provider(s), ${sanitized.droppedWindows} window(s)`;
          }
          return overlayQuotaCurrent(view, file);
        }
        if (res.verdict === "transport") {
          provenance.quota += " · gatherer read transport failure (retry exhausted)";
          console.error(
            `[quota] WARNING: quota-current read transport failure (${res.error ?? "unknown"}) — base view stands (#10816)`,
          );
        } else if (res.verdict === "unparseable") {
          provenance.quota += " · gatherer file unparseable";
          console.error(
            `[quota] WARNING: quota-current file unparseable (${res.error ?? "unknown"}) — base view stands (#10816)`,
          );
        }
      } catch {
        /* no gatherer file (or unreadable): base view stands */
      }
      if (standalone) {
        provenance.quota += ` · gatherer tick ${standalone.tickAt}`;
        return overlayStandaloneQuotaHeartbeat(view, standalone);
      }
      return view;
    },
    async ingestSnapshots(): Promise<number> {
      // Keep this out of usage(): GETs must remain safe with a read-only store.
      // Before the append, spool any latest-feed records not already pending;
      // this also protects feeds published by an older collector during rollout.
      const feed = await getFeed();
      const batches = await readPendingSnapshotBatches(cfg.feedFile);
      const pendingKeys = new Set(batches.flatMap((batch) => batch.records.map(snapshotKey)));
      const unspooled = (feed?.snapshots ?? []).filter((record) => !pendingKeys.has(snapshotKey(record)));
      if (unspooled.length > 0) await stagePendingSnapshotBatch(cfg.feedFile, unspooled);

      const pending = await readPendingSnapshotBatches(cfg.feedFile);
      const records = pending.flatMap((batch) => batch.records);
      if (records.length === 0) return 0;

      let appended: number;
      try {
        appended = await new SnapshotStore(cfg.snapshotsDir, opts?.snapshotRemote).append(records);
      } catch {
        // A failed append leaves every batch in place for the next writer tick.
        return 0;
      }
      for (const batch of pending) await acknowledgePendingSnapshotBatch(batch);
      return appended;
    },
    async usage(): Promise<UsageView> {
      // Usage & billing hub (design §3): feed sections first (the
      // collector extracts Part (b) on the sandbox, where the sources
      // of record live); when an older feed has none, extract directly
      // from the quota view + registry files; fixtures only when
      // neither exists. Snapshot history comes from the local store
      // (§4): the feed carries the writers' records (collector-derived
      // plus the stewardship / check-usage outbox); a background writer
      // tick lands them into the local store. This reader only reads it.
      const feed = await getFeed();
      const uninstrumentedServices =
        feed?.uninstrumentedServices ??
        (await readFile(cfg.freeServicesTrackerFile, "utf8")
          .then(extractUninstrumentedServices)
          .catch(() => []));
      const store = new SnapshotStore(cfg.snapshotsDir, opts?.snapshotRemote);
      const history = await store.byService().catch(() => ({}));
      const domains =
        feed?.dns && isDnsSection(feed.dns)
          ? {
              totalAnnualUsd: feed.dns.totalAnnualListUsd,
              nextRenewal: summarizeDns(feed.dns).nextRenewal?.renewal ?? null,
              domainCount: feed.dns.entries.length,
            }
          : null;
      // Charges evidence + unmatched-charge flags (#3124): computed
      // once, before the branch. The feed's charge data is not a
      // byproduct of the saas section, so every return path below
      // consumes it — previously both lived only inside the saas
      // gate, and a feed with charges but no saas (or a quota-view
      // fallback) silently dropped every auto-matched charge.
      const feedCharges: ChargeRow[] = feed?.charges ?? [];
      // Charges auto-matching (#1057): the feed carries only
      // first-time unmatched SaaS/AI charges (the collector's
      // surfaced-state guarantees exactly-once), so each becomes
      // an attention flag here and never repeats on later feeds.
      // Charges sanitization loss (#2445): rows loadFeed dropped are
      // counted on the feed; surface that count in the usage
      // provenance on every return path below, never swallow it.
      const chargesDroppedNote = feed?.chargesDropped
        ? ` · sanitized at load: dropped ${feed.chargesDropped} malformed charge row(s) (#2445)`
        : "";
      const trackerRowsDroppedNote = feed?.uninstrumentedServicesDropped
        ? ` · sanitized at load: dropped ${feed.uninstrumentedServicesDropped} malformed tracker row(s) (#1172)`
        : "";
      const saasDroppedNote = feed?.saasDropped
        ? ` · sanitized at load: dropped ${feed.saasDropped} malformed SaaS service row(s) (#2451)`
        : "";
      const feedSanitizationNotes = saasDroppedNote + chargesDroppedNote + trackerRowsDroppedNote;
      const feedChargeFlags: AttentionFlag[] = (feed?.chargesAttention ?? []).map((u) => ({
        kind: "unmatched-charge",
        label: `${u.merchant} — unrecognized SaaS/AI charge`,
        detail: `$${u.amountUsd.toFixed(2)} on ${u.at} via ${u.source === "plaid" ? "Plaid" : "Gmail alert"} — no hub service matched; classify it or add the service`,
        href: "/quota",
        severity: u.amountUsd,
      }));
      if (feed?.saas && feed.saas.length) {
        provenance.usage =
          `live (fleet feed · ${feedAgeText(feed.generatedAt)} · collected ${feed.generatedAt})` +
          feedSanitizationNotes;
        // The Cloudflare live export overlays tracker prose on BOTH
        // service sources — a healthy fleet feed must not keep stale
        // prose values when a fresh export exists (Codex, PR #2228).
        const cfExport = await readFile(cfg.cloudflareExportFile, "utf8")
          .then((text) => JSON.parse(text) as CloudflareExportDoc)
          .catch(() => null);
        const partial = {
          services: applyCloudflareExport(feed.saas, cfExport),
          uninstrumentedServices,
          // #1056: feed lines are built by the collector without
          // settlements — reconcile them against local history here,
          // before attention flags are built from them (CodeRabbit,
          // PR #10433: this branch previously returned unreconciled).
          payg: applyPaygSettlements(feed.payg ?? [], Object.values(history).flat()),
          charges: feedCharges,
          subscriptions: feed.subscriptions ?? [],
        };
        partial.services = await tursoOverlay(cfg, partial.services);
        const quotaForFlags = await overlayCurrent(feed.quota);
        return {
          ...partial,
          chargesNote: partial.charges.length
            ? undefined
            : "No charge evidence in the feed's records yet — rows appear as Plaid/Gmail receipt evidence is recorded (§2.4).",
          attention: [
            ...buildAttentionFlags(quotaForFlags, partial),
            ...quotaActionFlags(buildQuotaActions(quotaForFlags, AA_PLAN_FACTS)),
            ...feedChargeFlags,
          ],
          domains,
          history,
        };
      }
      try {
        const [doc, registryText] = await Promise.all([
          readFile(cfg.quotaViewFile, "utf8"),
          readFile(cfg.quotaRegistryFile, "utf8").catch(() => ""),
        ]);
        const cfExport = await readFile(cfg.cloudflareExportFile, "utf8")
          .then((text) => JSON.parse(text) as CloudflareExportDoc)
          .catch(() => null);
        // #3124: the feed's charges win/merge here too — prose
        // extraction is the fallback for when the feed carries none,
        // never a reason to drop the ones it does carry. The merge is
        // charge-level (mergeChargeRows): the same charge recorded in
        // both places differs in label/date/source strings, so
        // full-row equality would display it twice; automatic
        // evidence (the feed rows) takes precedence.
        const partial = {
          services: applyCloudflareExport(extractSaasServices(doc), cfExport),
          uninstrumentedServices,
          payg: extractPaygLines(doc, registryText, { settlements: Object.values(history).flat() }),
          charges: mergeChargeRows(feedCharges, extractCharges(doc, registryText)),
          subscriptions: extractSubscriptions(doc),
        };
        partial.services = await tursoOverlay(cfg, partial.services);
        provenance.usage =
          "live (quota-view.md + provider registry, direct read — feed carries no hub sections yet)" +
          feedSanitizationNotes;
        // #14065 slice 2: flags come from real quota or none at all.
        const quotaForFlags = await overlayCurrent(feed?.quota ?? emptyQuotaView());
        return {
          ...partial,
          chargesNote: partial.charges.length
            ? undefined
            : "No charge evidence in the local records yet — rows appear as Plaid/Gmail receipt evidence is recorded (§2.4).",
          attention: [
            ...buildAttentionFlags(quotaForFlags, partial),
            ...quotaActionFlags(buildQuotaActions(quotaForFlags, AA_PLAN_FACTS)),
            ...feedChargeFlags,
          ],
          domains,
          history,
        };
      } catch (err) {
        // #14065 slice 2: neither the feed's hub sections nor the quota
        // view could be read. Invented services, PAYG lines and
        // subscriptions would read as real spend, so the missing
        // sections stay empty with the cause named. What did arrive is
        // kept (#3124): the feed's charge evidence and its flags, the
        // tracker rows, the domains summary and the local history.
        const reason = err instanceof Error ? err.message : String(err);
        console.error(`[usage] quota view unreadable (${reason}) — serving empty sections, NOT fixtures`);
        provenance.usage =
          "unavailable (no fleet feed hub sections and quota view unreadable; fixtures withheld in live mode)" +
          feedSanitizationNotes;
        return {
          services: [],
          uninstrumentedServices,
          payg: [],
          charges: feedCharges,
          chargesNote: feedCharges.length
            ? undefined
            : "Usage sources are unreadable (no feed hub sections, no quota view), so no charge evidence is shown.",
          attention: feedChargeFlags,
          domains,
          subscriptions: [],
          history,
        };
      }
    },
    async attention() {
      // Slice 1 (#890): laptop sessions live from the OpenChamber-
      // managed OpenCode server (45 s cache); sandbox sessions from
      // the fleet feed (the sandbox server binds its own loopback).
      const parts: string[] = [];
      const byId = new Map<string, SessionFeedEntry>();

      const feed = await getFeed();
      if (feed) {
        for (const e of feed.attention) if (isFeedAttentionEntry(e)) byId.set(e.sessionId, e);
        parts.push(`sandbox via fleet feed (${feedAgeText(feed.generatedAt)})`);
      }

      try {
        const laptop = await laptopSessions();
        if (laptop) {
          laptopSeen = true;
          for (const e of laptop) byId.set(e.sessionId, e);
          parts.push("laptop live");
        } else {
          laptopSeen = false;
        }
      } catch {
        laptopSeen = false;
        /* laptop part fails soft */
      }

      if (byId.size > 0) {
        provenance.attention = "live (" + parts.join(" + ") + ")" + laptopLegsNote();
        return [...byId.values()];
      }
      // #1116 (2026-11-10): production attention must never serve the
      // demo fixtures. Both live legs being empty/down is an outage
      // state, not content: serve an empty list with the cause named
      // in provenance (and logged), so consumers see "no data" rather
      // than a plausible fake fleet whose synthetic session IDs 404
      // against the real server. The incident: OpenCode server
      // restarts emptied the collector feed for two runs and this
      // branch served FIXTURE_ATTENTION for ~10 minutes.
      console.error(
        "[attention] no live attention source reachable (feed " +
          (feed ? "present, " + feed.attention.length + " entries" : "unreadable") +
          ";" +
          (laptopLegsNote() || " laptop legs untested") +
          ") — serving empty, NOT fixtures",
      );
      provenance.attention =
        "unavailable (no live attention source reachable; fixtures withheld in live mode)" + laptopLegsNote();
      return [];
    },
    async orchestration(): Promise<OrchestrationSection | null> {
      // #899: the orchestration section rides the fleet feed, embedded
      // by the collector from the latest orch_runs.document since the
      // #10504 reader flip (orchestration.json export as its fallback).
      // The
      // section carries its own provenance; absent = not measured yet.
      // #1140: three states, told apart — live (accepted, served in
      // the normalized contract shape, #1110), invalid (a section is
      // present but failed validation: name the failed check, never
      // claim the job "has not published"), absent (no section key).
      // #1139 adds the fourth — stale — tracked as a diagnosis on the
      // source so the attention/today surfaces can banner it.
      const feed = await getFeed();
      const collection = feed?.meta?.sections.orchestration;
      lastOrchestrationDiagnosis = diagnoseOrchestrationSection(feed?.orchestration ?? null);
      if (feed?.orchestration) {
        const section = normalizeOrchestrationSection(feed.orchestration);
        if (section) {
          provenance.orchestration =
            collection?.status === "error"
              ? `error — collector error: ${collection.error ?? "collection failed"}; serving embedded section ${section.runId}`
              : `live (orchestration section ${section.runId} · ${feedAgeText(section.generatedAt)})`;
          // #1739: the orchestration publish step is an event-log
          // writer. A new runId = a new publish: record the publish
          // itself, the run's own published actions, and every item
          // whose tier changed since the previous publish.
          // Fire-and-forget — the injected callback never throws into
          // this read and nothing here awaits an event write.
          const tierById = new Map<string, string>();
          for (const item of section.tiers.needsDrew) tierById.set(item.id, "needs-user");
          for (const item of section.tiers.needsOrchestrator) tierById.set(item.id, "needs-orchestrator");
          const publishRef = `orchestration:${section.runId}`;
          const alreadyRecorded = opts?.hasEvent
            ? await opts.hasEvent("orchestration-published", publishRef).catch(() => false)
            : false;
          if (opts?.onEvent && section.runId !== lastOrchEventRunId && !alreadyRecorded) {
            for (const action of section.actions) {
              opts.onEvent({
                at: action.at,
                actor: "orchestrator",
                kind: action.kind,
                ref: orchestrationActionRef(action.target),
                summary: capUnits(action.summary, 500),
              });
            }
            if (lastOrchEventRunId !== null) {
              const allIds = new Set([...lastOrchTierById.keys(), ...tierById.keys()]);
              for (const id of allIds) {
                const prev = lastOrchTierById.get(id);
                const tier = tierById.get(id);
                if (prev !== tier) {
                  opts.onEvent({
                    actor: "orchestrator",
                    kind: "tier-change",
                    ref: id,
                    summary: capUnits(`tier ${prev ?? "—"} → ${tier ?? "—"} (run ${section.runId})`, 500),
                  });
                }
              }
            }
            // #17453: the publish marker is emitted LAST. EventsStore
            // serializes record() calls, so a durable marker now proves
            // the run's action/tier-change siblings were recorded before
            // it — a crash mid-publish loses the marker, not a sibling,
            // and the replay guard below can trust the marker again.
            opts.onEvent({
              actor: "orchestrator",
              kind: "orchestration-published",
              ref: `orchestration:${section.runId}`,
              summary:
                `orchestration run ${section.runId} published: ` +
                `${section.tiers.needsDrew.length} needs-user, ${section.tiers.needsOrchestrator.length} needs-orchestrator`,
            });
            lastOrchEventRunId = section.runId;
            lastOrchTierById = tierById;
          } else if (alreadyRecorded) {
            // #17453: a durable marker alone does not prove this run was
            // FULLY emitted — under the pre-#17453 marker-first order a
            // crash (or a sibling write dropped by validation) after the
            // marker persisted left a marker-only store, and treating it
            // as complete lost the run's action/tier-change events
            // permanently: the tier baseline advanced past them, so no
            // later diff could regenerate them. Reconcile instead:
            // re-emit exactly the action siblings whose durable identity
            // is absent, and — when any sibling proves the publish was
            // partial (or there are no actions to prove it complete) —
            // the tier changes computed from this process's baseline.
            // hasEvent failures stay fail-open (catch → false: emit,
            // preferring a visible duplicate over silent loss).
            if (opts?.onEvent && section.runId !== lastOrchEventRunId) {
              let anyActionMissing = false;
              for (const action of section.actions) {
                const ref = orchestrationActionRef(action.target);
                const recorded = opts.hasEvent ? await opts.hasEvent(action.kind, ref).catch(() => false) : false;
                if (!recorded) {
                  anyActionMissing = true;
                  opts.onEvent({
                    at: action.at,
                    actor: "orchestrator",
                    kind: action.kind,
                    ref,
                    summary: capUnits(action.summary, 500),
                  });
                }
              }
              if (lastOrchEventRunId !== null && (anyActionMissing || section.actions.length === 0)) {
                const allIds = new Set([...lastOrchTierById.keys(), ...tierById.keys()]);
                for (const id of allIds) {
                  const prev = lastOrchTierById.get(id);
                  const tier = tierById.get(id);
                  if (prev !== tier) {
                    opts.onEvent({
                      actor: "orchestrator",
                      kind: "tier-change",
                      ref: id,
                      summary: capUnits(`tier ${prev ?? "—"} → ${tier ?? "—"} (run ${section.runId})`, 500),
                    });
                  }
                }
              }
            }
            lastOrchEventRunId = section.runId;
            lastOrchTierById = tierById;
          }
          // #1290: the per-item extension seam. The section gate above
          // never learns the extension fields; each tier item's
          // extensions are validated here, fail-soft (a malformed
          // extension drops, never the item or the section), and
          // needs-user items gain their contract fallbacks (whyUser,
          // ifIgnored, the standing-toggle delegation default).
          const standingAuto = opts?.standingAuto
            ? await opts.standingAuto().catch(() => INITIAL_STANDING_AUTO)
            : INITIAL_STANDING_AUTO;
          section.tiers = {
            needsDrew: section.tiers.needsDrew.map((item) =>
              withUserFallbacks(sanitizeTierItemExtensions(item), section.generatedAt, standingAuto),
            ),
            needsOrchestrator: section.tiers.needsOrchestrator.map((item) => sanitizeTierItemExtensions(item)),
          };
          return section;
        }
        const problem = orchestrationSectionProblem(feed.orchestration);
        console.error(`aggregator: orchestration section present but invalid (${problem}); the today view derives`);
        provenance.orchestration = `invalid — orchestration section present but failed validation (${problem}); the today view derives`;
        return null;
      }
      provenance.orchestration =
        collection?.status === "error"
          ? `error — collector error: ${collection.error ?? "collection failed"}; no orchestration section was embedded`
          : collection?.status === "skipped"
            ? "skipped — collector intentionally skipped orchestration collection"
            : feed
              ? "none yet — the orchestration job (#899) has not published a section; the today view derives"
              : "unavailable (no fleet feed file yet)";
      return null;
    },
    async dns(): Promise<DnsSection | null> {
      // Slice 3 (#906 §1): the register rides the fleet feed, parsed
      // from #902's register file by the collector. The page renders
      // the register; it never edits it.
      const feed = await getFeed();
      const collection = feed?.meta?.sections.dns;
      if (feed?.dns && isDnsSection(feed.dns)) {
        provenance.dns =
          collection?.status === "error"
            ? `error — collector error: ${collection.error ?? "collection failed"}; serving embedded DNS section`
            : `live (fleet feed · ${feedAgeText(feed.generatedAt)} · register parsed ${feed.dns.generatedAt})`;
        return feed.dns;
      }
      provenance.dns =
        collection?.status === "error"
          ? `error — collector error: ${collection.error ?? "collection failed"}; no DNS section was embedded`
          : collection?.status === "skipped"
            ? "skipped — collector intentionally skipped DNS collection"
            : feed
              ? "not collected yet — the collector has not embedded a register section"
              : "unavailable (no fleet feed file yet)";
      return null;
    },
    async aa(batch?: string | null): Promise<AaFeedSection | null> {
      // AA cost explorer: the section rides the fleet feed, read from
      // Turso ainventory tables by the collector. Its absent form is a real
      // section (the page renders the reason); a missing section means
      // the collector has not embedded one yet.
      const feed = await getFeed();
      const collection = feed?.meta?.sections.aa;
      // #3302: a selected historical batch is a collector-built cache file
      // beside the feed. The feed's latest section carries the index, so the
      // historical render keeps the same selector list.
      if (batch !== undefined && batch !== null && batch !== "") {
        const batchList = feed?.aa && isAaSection(feed.aa) && feed.aa.status === "ok" ? (feed.aa.batches ?? []) : [];
        if (!isBatchUuid(batch)) {
          provenance.aa = "live (fleet feed · invalid ?batch value)";
          return {
            status: "absent",
            reason: "invalid batch id",
            generatedAt: feed?.generatedAt ?? new Date().toISOString(),
          };
        }
        try {
          const parsed: unknown = JSON.parse(
            await readFile(join(dirname(cfg.feedFile), "aa-batches", aaCacheFileName(batch)), "utf8"),
          );
          if (isAaBatchCacheEntry(parsed) && isAaSection(parsed.section) && parsed.section.status === "ok") {
            // #3302: the collector marks a cache stale when the opencode config
            // changed under it (configFingerprint mismatch) and rebuilds a few
            // per tick. Serving such a payload as ordinary success would show
            // the old catalog and coverage with no warning, so honour the
            // index's cache-validity flag.
            const staleCache = batchList.find((b) => b.importBatch === batch)?.cached === false;
            if (staleCache) {
              provenance.aa = `live (fleet feed · historical batch ${batch.slice(0, 8)} · collected ${parsed.section.generatedAt} · awaiting rebuild)`;
              return {
                ...parsed.section,
                batches: batchList,
                stale: true,
                staleReason:
                  "this version is awaiting rebuilding — its opencode config or the current-price overlay changed since it was built",
              };
            }
            // #8211: the cached payload is batch-bound, but its prices are
            // the batch-independent current overlay (v_current_prices).
            // When the entry was built under a different overlay than the
            // feed's latest section now carries, re-derive the served
            // section's prices and catalog rates from the current overlay
            // instead of serving the frozen snapshot — no batch data is
            // refetched. When the feed carries no current overlay to
            // refresh from, frozen prices are served stale-marked, never
            // silently.
            const currentPrices =
              feed?.aa && isAaSection(feed.aa) && feed.aa.status === "ok" ? feed.aa.prices : undefined;
            if (currentPrices !== undefined) {
              if ((parsed.pricesFingerprint ?? null) === aaPricesFingerprint(currentPrices)) {
                provenance.aa = `live (fleet feed · historical batch ${batch.slice(0, 8)} · collected ${parsed.section.generatedAt})`;
                return { ...parsed.section, batches: batchList };
              }
              provenance.aa = `live (fleet feed · historical batch ${batch.slice(0, 8)} · collected ${parsed.section.generatedAt} · price overlay refreshed at serve)`;
              return { ...aaApplyPriceOverlay(parsed.section, currentPrices), batches: batchList };
            }
            provenance.aa = `live (fleet feed · historical batch ${batch.slice(0, 8)} · collected ${parsed.section.generatedAt})`;
            if (parsed.section.prices?.length) {
              return {
                ...parsed.section,
                batches: batchList,
                stale: true,
                staleReason:
                  "the current price overlay is unavailable in the latest feed, so this version's token prices are shown as collected and may be out of date",
              };
            }
            return { ...parsed.section, batches: batchList };
          }
        } catch {
          // No cache file yet — fall through to the honest absent form.
        }
        provenance.aa = `live (fleet feed · batch ${batch.slice(0, 8)} not cached yet)`;
        return {
          status: "absent",
          reason: `batch ${batch} is indexed but its payload has not been built yet — the collector builds a few versions per tick`,
          generatedAt: feed?.generatedAt ?? new Date().toISOString(),
        };
      }
      if (feed?.aa && isAaSection(feed.aa)) {
        const detail =
          feed.aa.status === "ok"
            ? `live (fleet feed · ${feedAgeText(feed.generatedAt)} · ainventory batch ${feed.aa.batch.slice(0, 8)} · collected ${feed.aa.generatedAt})`
            : `live (fleet feed · ${feedAgeText(feed.generatedAt)} · AA section absent: ${feed.aa.reason})`;
        provenance.aa =
          collection?.status === "error"
            ? `error — collector error: ${collection.error ?? "collection failed"}; ${detail}`
            : detail;
        return feed.aa;
      }
      provenance.aa =
        collection?.status === "error"
          ? `error — collector error: ${collection.error ?? "collection failed"}; no AA section was embedded`
          : collection?.status === "skipped"
            ? "skipped — collector intentionally skipped AA collection"
            : feed
              ? "not collected yet — the collector has not embedded an AA section"
              : "unavailable (no fleet feed file yet)";
      return null;
    },
    async registry(): Promise<SessionRecord[]> {
      if (registryInFlight) return registryInFlight;
      const firstHitStarted = performance.now();
      const pending = (async () => {
        // Slice 3 (#906 §3): feed records (sandbox OpenCode +
        // Muse launches) merged with the laptop server's live
        // sessions, accumulated into the durable store.
        let droppedSessionElements = 0;
        const feed = await getFeed();
        let mapped: MappedSessions | null = null;
        try {
          mapped = await laptopMapped();
          if (mapped) droppedSessionElements = mapped.droppedElements;
        } catch {
          /* laptop part fails soft, like attention */
        }
        const droppedNote =
          droppedSessionElements > 0
            ? ` · dropped ${droppedSessionElements} malformed OpenCode wire element(s) (#2543)`
            : "";
        const unchangedSnapshot =
          registrySnapshotInitialized &&
          !registryNeedsPersist &&
          feed === registrySnapshotFeed &&
          mapped === registrySnapshotLaptop;
        if (unchangedSnapshot) {
          const existing = await loadRegistryStore();
          lastRegistryMergedCount = existing.length;
          const incomingCount = (feed?.registry?.length ?? 0) + (mapped?.entries.length ?? 0);
          provenance.registry =
            incomingCount > 0
              ? `live (${existing.length} session records · ${incomingCount} from the latest feed · feed ${feed ? feedAgeText(feed.generatedAt) : "absent"})${droppedNote}`
              : `store only (no live registry source reachable)${droppedNote}`;
          return existing;
        }

        const incoming: SessionRecord[] = [];
        if (feed?.registry) {
          for (const r of feed.registry) if (isSessionRecord(r)) incoming.push(r);
        }
        if (mapped) {
          for (const e of mapped.entries) {
            incoming.push(recordFromSessionEntry(e, mapped.tokensBySession.get(e.sessionId)));
          }
        }
        if (incoming.length > 0) {
          const mergeStarted = performance.now();
          const merged = await mergeIntoRegistry(incoming);
          opts?.onRegistryTiming?.("registryMergeMs", performance.now() - mergeStarted);
          rememberRegistrySnapshot(feed, mapped);
          lastRegistryMergedCount = merged.length;
          // #1138: the headline number is the MERGED total — the same
          // count the /sessions header renders — with the latest feed's
          // contribution labelled as what it is. (This string used to
          // headline the incoming batch, so one page carried two counts
          // for "records" with nothing explaining the difference.)
          provenance.registry = `live (${merged.length} session records · ${incoming.length} from the latest feed · feed ${feed ? feedAgeText(feed.generatedAt) : "absent"})${droppedNote}`;
          return merged;
        }
        const mergeStarted = performance.now();
        const store = await mergeIntoRegistry([]);
        opts?.onRegistryTiming?.("registryMergeMs", performance.now() - mergeStarted);
        rememberRegistrySnapshot(feed, mapped);
        lastRegistryMergedCount = store.length;
        provenance.registry = `store only (no live registry source reachable)${droppedNote}`;
        return store;
      })().finally(() => {
        opts?.onRegistryTiming?.("registryReadMs", performance.now() - firstHitStarted);
        registryInFlight = null;
      });
      registryInFlight = pending;
      return pending;
    },
    async coverage(): Promise<SourceCoverage[]> {
      const feed = lastFeed ?? (await getFeed());
      const out: SourceCoverage[] = [];
      out.push({
        source: "opencode-sandbox",
        label: "OpenCode · sandbox server",
        wired: Boolean(feed),
        detail: feed
          ? `via fleet feed (${feedAgeText(feed.generatedAt)}, collected ${feed.generatedAt})`
          : "no fleet feed file — sandbox sessions are not visible",
      });
      out.push({
        source: "opencode-laptop",
        label: "OpenCode · laptop server",
        wired: laptopSeen === true,
        detail:
          laptopSeen === true
            ? "live from the OpenChamber-managed server (45 s cache)"
            : laptopSeen === false
              ? "unreachable on the last read — laptop sessions may be missing"
              : "not read yet this process",
      });
      const claudeRecords = (feed?.registry ?? []).filter((r) => r.source === "claude-code");
      out.push({
        source: "claude-code",
        label: "Muse",
        wired: claudeRecords.length > 0,
        detail:
          claudeRecords.length > 0
            ? `via launch records in the fleet feed (${claudeRecords.length} recorded) — a Muse session is visible only when its launch appended a record (scripts/record-claude-launch.ts); the runtime exposes no session list to scrape`
            : "no launch records in the feed yet — Muse sessions register by appending a launch record (scripts/record-claude-launch.ts, #906 §3); the runtime exposes no session list to scrape",
      });
      return out;
    },
    provenance: () => provenance,
    diagnostics: () => ({ orchestration: lastOrchestrationDiagnosis }),
    provenanceDetail: (): ProvenanceDetail => {
      // #1138: facet state derives from the facet's own string (the
      // strings are the contract every facet already maintains),
      // plus two facts strings can't carry: the orchestration
      // diagnosis (stale/invalid precision) and the feed's age (a
      // "live" string over a dead feed is stale, #1148's threshold).
      const feedAgeMs = lastFeed ? Math.max(0, Date.now() - Date.parse(lastFeed.generatedAt)) : undefined;
      const facet = (key: keyof Provenance): ProvenanceFacet => {
        const text = provenance[key];
        let state: ProvenanceFacet["state"];
        if (text.startsWith("error")) state = "error";
        else if (text.startsWith("unavailable")) state = "unavailable";
        else if (text.startsWith("live")) state = "live";
        else if (text.startsWith("invalid")) state = "invalid";
        else if (text.startsWith("none yet") || text.startsWith("not collected yet") || text.startsWith("skipped"))
          state = "absent";
        else if (text.startsWith("store only")) state = "live";
        else state = "fixtures";
        // #1500: a mixed items pass — pool-served refs plus a fixture
        // fallback for refs outside the pool — is its own facet state,
        // not plain "live": the fallback is exactly what a reader of
        // the item pages needs the facet to say.
        if (key === "items" && state === "live" && /\+ fixtures for \d+ ref\(s\) outside the pool/.test(text)) {
          state = "partial-fixtures";
        }
        // #14065 slice 3: the same mixed pass in live mode now leaves
        // the outside refs unresolved instead of inventing them.
        if (key === "items" && state === "live" && /\+ unavailable for \d+ ref\(s\) outside the pool/.test(text)) {
          state = "partial-unavailable";
        }
        const feedBacked = text.includes("fleet feed");
        if (state === "live" && feedBacked && feedAgeMs !== undefined && feedAgeMs >= FEED_STALE_MS) {
          state = "stale";
        }
        const out: ProvenanceFacet = { text, state };
        const since = unavailableSince[key];
        if ((state === "unavailable" || state === "partial-unavailable") && since !== undefined) {
          out.unavailableSince = new Date(since).toISOString();
        }
        if (key === "orchestration") {
          if (lastOrchestrationDiagnosis.state === "stale" && state === "live") out.state = "stale";
          if (lastOrchestrationDiagnosis.state === "invalid") out.state = "invalid";
          if (lastOrchestrationDiagnosis.ageMs !== undefined) out.ageMs = lastOrchestrationDiagnosis.ageMs;
        } else if (feedBacked && feedAgeMs !== undefined) {
          out.ageMs = feedAgeMs;
        }
        if (key === "registry") {
          // The registry facet's age is the age of the feed its records
          // merge from, so it derives from the loaded feed alone —
          // gating it on lastRegistryMergedCount made the age (and the
          // #1148 watchdog's registry item, which reads it) depend on
          // some earlier request having called registry() (Codex P2,
          // PR #2431). The COUNT still requires a real merge.
          if (lastRegistryMergedCount !== null) {
            out.count = lastRegistryMergedCount;
            out.countLabel = "session records";
          }
          if (feedAgeMs !== undefined) {
            out.ageMs = feedAgeMs;
            if (out.state === "live" && feedAgeMs >= FEED_STALE_MS) out.state = "stale";
          }
        }
        return out;
      };
      return {
        board: facet("board"),
        roadmap: facet("roadmap"),
        items: facet("items"),
        comments: facet("comments"),
        quota: facet("quota"),
        usage: facet("usage"),
        attention: facet("attention"),
        orchestration: facet("orchestration"),
        dns: facet("dns"),
        registry: facet("registry"),
        aa: facet("aa"),
      };
    },
  };
}

export { refUrl };
