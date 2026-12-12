// The aggregator's read model. Everything the views render is one of
// these shapes; every data source (fixtures, live readers) produces them.
//
// The keys follow the design record's link-registry contract:
// repo-qualified issue/PR references per item, and a comment-activity
// projection keyed by them.

/** The four working repositories (design record, "Request and intent"). */
export const REPOS = [
  "developing-today/code",
  "developing-today-forks/opencode",
  "developing-today-forks/openchamber",
  "dezren39/darwin-nix",
] as const;

/** "owner/repo#123" — the registry's canonical key for an issue or PR. */
export type RefKey = string;

export interface GhRef {
  repo: string; // owner/repo
  number: number;
}

export type GhKind = "issue" | "pr";
export type GhState = "open" | "closed" | "merged";

/** Live state of one GitHub issue or PR, as the projector projects it. */
/** Per-item resolution source (#1141): which tier of Source.items()
 *  produced a GhItem. "pool" and "projector" are live data; "fixture"
 *  is invented fallback state and must never render as if it were live. */
export type ItemResolution = "pool" | "projector" | "fixture";

export interface GhItem {
  ref: RefKey;
  kind: GhKind;
  url: string;
  title: string;
  state: GhState;
  draft?: boolean;
  labels: string[];
  author: string;
  updatedAt: string;
  /** PRs only: the latest review verdict, if any. */
  reviewDecision?: "approved" | "changes_requested" | "review_required" | null;
  /** Project-pool items only (#910 stage 5): the org Project's fields. */
  projectStatus?: string | null;
  projectArea?: string | null;
  projectHorizon?: string | null;
  projectKind?: string | null;
  /** How this item was resolved (#1141). Absent = the source did not
   *  say (e.g. whole-source fixtures mode, whose provenance already
   *  reports fixtures for every facet). */
  resolution?: ItemResolution;
}

/** A GitHub milestone as the collector ingests it per item (#9067):
 * the title plus the two stamps the release accounting needs — dueOn
 * is the release date for release milestones (program milestones are
 * rolling and carry null), closedAt marks a closed release. */
export interface MilestoneRef {
  title: string;
  dueOn: string | null;
  closedAt: string | null;
}

export interface SubIssuesSummary {
  total: number;
  completed: number;
}

export interface SpawnRollup {
  total: number;
  done: number;
  inProgress: number;
  /** Direct spawned designs that block this design's tracking issue. */
  blocking: RefKey[];
}

/**
 * One item of the org GitHub Project pool (#910 stage 5): a Project
 * item plus its linked issue/PR, as read by the fleet-feed collector
 * via GraphQL Projects v2 and carried in the feed's `projects`
 * section. This is the live resolution source for GhItems — the
 * Projects-scope token can read the Project (whose items carry their
 * linked issue's state) but not arbitrary issues.
 */
export interface ProjectPoolItem {
  /** Stable local board-registry key; refs remain board-agnostic. */
  boardId?: string;
  /** Project item node id (PVTI_…). */
  id: string;
  /** Project item database id, used in the item URL's itemId param. */
  databaseId?: number;
  /** URL of the item in the Project (board + item pane). */
  url: string;
  /** URL of the Project itself. */
  projectUrl: string;
  /** "owner/repo#123" — same canonical key as GhItem.ref. */
  ref: RefKey;
  repo: string;
  number: number;
  /** URL of the linked issue/PR. */
  issueUrl: string;
  title: string;
  /** Linked issue/PR state (PRs may be "merged"). */
  state: GhState;
  contentKind: GhKind;
  draft?: boolean;
  labels?: string[];
  author?: string;
  updatedAt?: string;
  /** Completion timestamps from the linked issue/PR, when the
   * projection carried them: an issue's closedAt, a PR's mergedAt
   * (or its closedAt when closed unmerged). The digest's Done
   * section selects by these, never by updatedAt (#5279 Codex). */
  closedAt?: string;
  mergedAt?: string;
  /** The linked issue's GitHub milestone, when it has one (#9067). */
  milestone?: MilestoneRef;
  /** GitHub's authoritative direct-child counts for this issue. */
  subIssuesSummary?: SubIssuesSummary;
  /** Derived design-spawn counts, added to the projects API projection. */
  spawnRollup?: SpawnRollup;
  /** Project single-select fields; null when unset on the item. */
  status: string | null;
  area: string | null;
  horizon: string | null;
  /** The Project's "Kind" field (Task | Epic) — not the GhItem kind. */
  kind: string | null;
  /** Issue graph edges (#2399, part 1 of #1122): the data contract the
   *  weighted render (part 2, #2400) consumes. All edges are issue-only
   *  (PRs and drafts never carry them) and all are absence-friendly: a
   *  missing edge means "GitHub has none", never an error; incomplete
   *  returned endpoints are retained in edgeDiagnostics. Refs use the
   *  same "owner/repo#123" canonical key as ref. */
  /** Sub-issue parent of the linked issue. Absent when it has none. */
  parentRef?: RefKey;
  /** Refs this item is blocked by (GitHub "blocked by"). Absent when none. */
  blockedBy?: RefKey[];
  /** Refs this item blocks (GitHub "blocks"). Absent when none. */
  blocks?: RefKey[];
  /** Project relation endpoints the collector could not turn into refs.
   *  These are retained so a graph can distinguish incomplete source data
   *  from a valid ref outside the loaded pool. */
  edgeDiagnostics?: ProjectPoolEdgeDiagnostic[];
  /** Epic membership: the nearest sub-issue ancestor (following
   *  parentRef chains within the fetched pool) whose pool item has
   *  Project Kind "Epic". Absent for epics themselves, for items with
   *  no epic ancestor, and when the parent chain leaves the pool (the
   *  collector only knows Kind for items on the board). */
  epicRef?: RefKey;
  /** Former parent refs retained by the PM metadata record after a split. */
  historicalParentRefs?: RefKey[];
}

export interface ProjectPoolEdgeDiagnostic {
  relation: "parent" | "blockedBy" | "blocks";
  state: "unavailable" | "malformed";
  /** Best-effort raw canonical ref; null when the endpoint had no usable identity. */
  target: string | null;
}

/** One configured field on Project #4, exported for repository-readable audits. */
export interface ProjectAuditField {
  id: string;
  name: string;
  dataType: string;
  options?: { id: string; name: string }[];
}

/** One saved view on Project #4. */
export interface ProjectAuditView {
  id: string;
  name: string;
  layout: string;
  filter: string | null;
}

/** Scheduled, read-only Project #4 audit snapshot carried by the fleet feed. */
export interface ProjectAudit {
  title: string;
  number: number;
  url: string;
  generatedAt: string;
  totalItems: number;
  /** Total across all registered boards in a multi-board feed. The audit's
   *  distributions and totalItems remain scoped to its own board. */
  poolTotalItems?: number;
  fields: ProjectAuditField[];
  views: ProjectAuditView[];
  counts: {
    status: Record<string, number>;
    area: Record<string, number>;
    repo: Record<string, number>;
  };
}

export type CommentKind = "issue_comment" | "review" | "review_comment";

/** One entry of the comment projection, PR-interior comments included. */
export interface Comment {
  id: string;
  ref: RefKey;
  kind: CommentKind;
  author: string;
  body: string;
  createdAt: string;
  url: string;
  /** review_comment: the file and line the comment is anchored to. */
  path?: string;
  line?: number;
  /** review: approved | changes_requested | commented. */
  reviewState?: string;
  /** The projector keeps deleted comments as tombstones. */
  deleted?: boolean;
}

/** Why a reference is attached to an item (registry relation). */
export type Relation = "tracks" | "implements" | "relates";

export interface Link {
  ref: RefKey;
  relation: Relation;
}

/** A board column. Kaneo's own column ids are kept. */
export type BoardStatus = "in-progress" | "in-review" | "done" | string;

/** One card on the cross-repo WIP board. */
export interface BoardItem {
  /** The registry subject: "kaneo:<projectSlug>/<taskId>" or "gh:<ref>". */
  id: string;
  title: string;
  /** Repository the item belongs to (its Kaneo project's repo, or the ref's). */
  repo: string;
  source: "kaneo" | "github" | "orchestrator";
  /** Orchestrator in-flight entries only: the linedUp task's own status
   *  ("in-progress" | "queued" | "blocked"); the board status of such an
   *  entry is the synthetic lane key "in-flight" instead. */
  orchStatus?: string;
  /** Orchestrator in-flight entries only: the goal it is lined up under. */
  goal?: string;
  /** Orchestrator in-flight entries only: flattened blocked-by labels. */
  blockedBy?: string[];
  status: BoardStatus;
  priority?: string;
  updatedAt?: string;
  /** Kaneo task link, when the item lives on a Kaneo board. */
  kaneoUrl?: string;
  /** Every linked issue/PR, from any of the four repos. */
  links: Link[];
}

/** One row of the Grist "Roadmap" table (doc "Program roadmap"). */
export interface RoadmapRow {
  id: number;
  /** The registry subject: "grist:<docId>/<tableId>/<rowId>". */
  subject: string;
  title: string;
  area: string;
  status: string;
  horizon: string;
  /** Validation warning; the original Grist/seed value remains available in `horizon`. */
  horizonError?: string;
  source: string;
  notes: string;
  links: Link[];
  /** Genealogy overlay from the Project pool; absent when no linked item resolves. */
  priority?: RefKey | null;
  afterRefs?: RefKey[];
  releaseRef?: RefKey | null;
  /** Grist UI link for this row's document (#1136), when known. */
  gristUrl?: string;
  /** Repo-file link for this row's source file + heading (#1738), when
   * the row was parsed from a repo roadmap file rather than Grist. */
  fileUrl?: string;
}

/** Where each facet's data came from, shown in the UI footer. */
export interface Provenance {
  board: string;
  roadmap: string;
  items: string;
  comments: string;
  quota: string;
  usage: string;
  attention: string;
  orchestration: string;
  dns: string;
  registry: string;
  aa: string;
}

/**
 * One facet's freshness, structured (#1138): the human string above,
 * plus the machine state the freshness chips render. `count` always
 * ships with its noun (`countLabel`) so a chip can never show a bare
 * number that contradicts a page header counting the same thing.
 */
export interface ProvenanceFacet {
  /** The provenance string, unchanged — also the chip's tooltip. */
  text: string;
  /** "unavailable" (#14065): live mode could not read the source and
   * withheld the fixtures rather than render invented rows.
   * "partial-unavailable" (#14065 slice 3): items served live for the
   * project pool, with refs outside it left unresolved. */
  state:
    | "live"
    | "partial-fixtures"
    | "partial-unavailable"
    | "fixtures"
    | "stale"
    | "absent"
    | "invalid"
    | "error"
    | "unavailable";
  ageMs?: number;
  count?: number;
  countLabel?: string;
  /** #14065: when the facet last turned "unavailable" or
   * "partial-unavailable" in this process (ISO time). Set only while it
   * still is, so a reader can say since when the source has been gone. */
  unavailableSince?: string;
}

/** Per-facet freshness detail, keyed exactly like Provenance. */
export type ProvenanceDetail = Record<keyof Provenance, ProvenanceFacet>;

// ---------------------------------------------------------------------------
// Quota + throughput view (#851). Machine-first: the same shapes the API
// returns are what the GUI renders. No code from the CCC reference design
// (FSL-1.1-MIT) is vendored — this is the data model only.
// ---------------------------------------------------------------------------

/** "error"/"stale" are gatherer-overlay states (#1151): the gatherer
 * could not read the pool, or its read is past the freshness bound.
 * "lapsed" is a confirmed terminal subscription state, not a provider
 * failure. None are rendered as healthy or as zero usage. */
export type QuotaState = "healthy" | "near" | "walled" | "error" | "stale" | "lapsed";

/** One usage window a provider exposes (5-hour, weekly, monthly, ...). */
export interface QuotaWindow {
  name: string;
  unit: "requests" | "tokens" | "usd" | "messages" | "other";
  limit: number | null;
  used: number;
  /** ISO timestamp when this window resets. */
  resetsAt: string | null;
  /** Percent used, 0–100+, computed when `limit` is known. */
  percent?: number;
}

/** Result of the quota-view pattern extraction, separate from live quota state. */
export interface ExtractionHealth {
  status: "matched" | "gap" | "intentional" | "unavailable";
  matched: boolean | null;
  reason?: "section-missing" | "extractor-null" | "extractor-threw" | "uninstrumented" | "not-recorded";
  /** Number of windows/metrics extracted when matched. */
  count: number;
}

/** One pool (plan + identity) with its windows and live burn. */
export interface QuotaPool {
  id: string;
  provider: string;
  plan: string;
  /** E.g. "Antigravity has TWO pools: Gemini models, and the Claude models it supports." */
  note?: string;
  state: QuotaState;
  /** Set when walled: the ISO time the wall lifts. */
  wallLiftsAt?: string;
  windows: QuotaWindow[];
  /** tokens/min over the recent window, when measurable. */
  burnTokensPerMin?: number;
  /** Per-window exhaustion interval forecasts (#3983), set by the
   * collector from the measured burn history. Additive for existing
   * consumers; absent when the collector did not derive them. */
  exhaustion?: ExhaustionForecast[];
  /** Sessions currently burning this pool, with cumulative tokens. */
  activeSessions?: { session: string; model: string; tokens: number }[];
  /** Pattern-extraction health; absent on older fleet feeds. */
  extractionHealth?: ExtractionHealth;
  /** Gatherer freshness for this pool (#1151), set when
   * quota-current.json carried an entry for it. */
  freshness?: PoolFreshness;
  /** Per-credential rows (#1113): set only when the gatherer carried
   * two or more credentials for this pool's service whose reads
   * genuinely differ (windows or state). Absent when the credentials
   * share one pool read — never a fake split. The pool's own windows
   * stay the headline. */
  credentials?: QuotaCredentialRow[];
}

/** One window's time-to-exhaustion forecast (#3983): an interval
 * projected from the measured burn-rate distribution of the #3933
 * contract, or an explicit unknown — never a fabricated date. */
export interface ExhaustionForecast {
  pool: string;
  provider: string;
  window: string;
  unit: string;
  state: "forecast" | "unknown" | "exhausted";
  /** Why no forecast exists, when state is "unknown". */
  reason?:
    | "missing_limit"
    | "missing_reset"
    | "reset_passed"
    | "stale_source"
    | "no_measured_burn"
    | "insufficient_observations"
    | "zero_rate";
  /** limit - used for the window; null when the limit is unknown. */
  remaining: number | null;
  resetsAt: string | null;
  /** The named measurement window pair rates must fit inside. */
  rateWindowMs: number;
  /** Gatherer source for the pool read, when freshness is known. */
  source: string | null;
  /** Same-period pair rates behind the percentiles, when forecast. */
  sampleRates?: number;
  ratesPerMin?: { p50: number; p80: number };
  p50ExhaustsAt?: string;
  p80ExhaustsAt?: string;
  p50VsReset?: "before" | "after";
  p80VsReset?: "before" | "after";
  /** When state is "exhausted": the collection instant (already there). */
  exhaustsAt?: string;
}

/** One credential's own quota read within a pool (#1113). */
export interface QuotaCredentialRow {
  /** The gatherer's credential label (e.g. "OpenAI 2"), or the
   * provider name/id when the entry carried no label. */
  label: string;
  /** The stable credential id, when the entry carried one. Rows are
   * keyed by this, never by label alone (#2978 Codex finding). */
  credentialId?: string;
  providerId: string;
  /** This credential's percent windows; empty when its newest read
   * is an error or stale — the state rides on freshness instead. */
  windows: QuotaWindow[];
  freshness: PoolFreshness;
}

/** Per-pool freshness from the quota gatherer (#1151). */
export interface PoolFreshness {
  measuredAt: string;
  source: string;
  state: "ok" | "stale" | "error" | "lapsed";
  /** Why the gatherer could not read the pool, when state is "error" or "lapsed". */
  error?: string;
}

/** One provider's freshness in the gatherer summary. */
export interface GathererProviderFreshness {
  providerId: string;
  serviceId: string;
  credentialLabel?: string;
  state: "ok" | "stale" | "error" | "lapsed";
  measuredAt: string | null;
  source: string;
  error?: string;
}

/** The gatherer's presence in the quota payload (#1151): tick time,
 * health, and every provider it read — including providers with no
 * pool on the page (OpenCode Go workspaces, Antigravity models). */
export interface GathererSummary {
  generatedAt: string;
  source: string;
  tickAt: string | null;
  ok: boolean;
  durationMs?: number | null;
  error?: string;
  providers: GathererProviderFreshness[];
}

/** Historical burn between resets, so headroom is projected, not observed. */
export interface BurnSegment {
  provider: string;
  pool: string;
  from: string;
  to: string;
  tokens: number;
}

export interface QuotaView {
  pools: QuotaPool[];
  /** Safe per-credential lifecycle status from the configured provider set. */
  credentialLifecycle?: import("./credential-lifecycle.ts").CredentialLifecycleRow[];
  /** Gatherer overlay provenance (#1151); absent when no
   * quota-current.json was read. Additive for existing consumers. */
  gatherer?: GathererSummary;
  /** Provider-auth keeper alerts (#6671), carried from
   * quota-current.json by overlayQuotaCurrent; the board renders
   * every non-ok keeper. Absent when no gatherer file was read. */
  providerAuth?: import("./provider-auth-alerts.ts").ProviderAuthAlert[];
  /** Feed-load sanitization counts (#2429/#3921): present only when the
   * loader dropped malformed pools, credentials, windows, active sessions,
   * or burn segments, so an
   * incomplete read is distinguishable from a successful empty one
   * in the public payload (/api/quota.json projects this view). Optional
   * pool freshness and burn-rate drops are counted without dropping the pool.
   * Additive for existing consumers. */
  dropped?: {
    pools: number;
    credentials: number;
    windows: number;
    activeSessions: number;
    burn: number;
    poolFreshness: number;
    burnTokensPerMin: number;
    credentialLifecycle?: number;
  };
  burn: BurnSegment[];
  /** Guidance for choosing the next pool (burn order + reset rules). */
  choices: {
    /** Pools with headroom for a new session, best first. */
    hasHeadroom: string[];
    /** Pools about to reset with unused headroom (burn-it-before-reset). */
    burnBeforeReset: string[];
    /** Pools too close to their limit to start a second session. */
    doNotStart: string[];
  };
}

// ---------------------------------------------------------------------------
// "Needs you" attention view (#852). One classification per live session,
// machine-first. Classification rules are in derive.ts, not here.
// ---------------------------------------------------------------------------

export type AttentionState =
  | "in-motion"
  | "stopped-for-question"
  | "errored"
  | "needs-poke"
  | "stalled-on-cli"
  | "stuck-retrying";

/** Which runtime a session belongs to (slice 2, #898 §5). */
export type SessionSource = "opencode-sandbox" | "opencode-laptop" | "jules" | "claude-code";

export const SESSION_SOURCE_LABELS: Record<SessionSource, string> = {
  "opencode-sandbox": "OpenCode · sandbox",
  "opencode-laptop": "OpenCode · laptop",
  jules: "Jules",
  "claude-code": "Muse",
};

/** The raw feed entry for one session, as the projector / watch cron emits. */
export interface SessionFeedEntry {
  sessionId: string;
  /** Owning runtime; feed entries default to the sandbox server. */
  source?: SessionSource;
  /** Parent session id for sub-sessions (OpenCode `parentID`), else null/absent. */
  parentId?: string | null;
  /** Subagent name when the session is a spawned sub-session (e.g. "explore"). */
  agent?: string;
  /** Run outcome when the runtime reports one (succeeded/failed/interrupted). */
  outcome?: string | null;
  createdAt?: string;
  title?: string;
  directory?: string;
  branch?: string;
  model?: string;
  provider?: string;
  lastActivityAt: string | null;
  messageCount?: number;
  messageDelta?: number;
  activeToolCalls?: number;
  lastTurnError?: string | null;
  /** A question the session is waiting on, if any. */
  awaitingQuestion?: string | null;
  /** Longest running shell/CLI call, with age, when one is open. */
  longRunningCall?: { command?: string; startedAt: string } | null;
  /** Count of consecutive identical errors (retry-loop detection). */
  repeatedErrorCount?: number;
  pr?: string | null;
  /** Keeper/supervision annotation for this session, when one exists
   *  (jules-review-state.json supervision entries mentioning the id). */
  supervisionNote?: string;
}

/** One classified session, with the evidence for its state inline. */
export interface AttentionEntry extends SessionFeedEntry {
  state: AttentionState;
  order: number; // lower = more urgent
  evidence: string;
}

/**
 * Slice 2 tiers (#898 §2): who has to act on a session. NEEDS DREW is the
 * default view and only holds items with an explainable `drewReason`;
 * everything else the fleet can work itself is NEEDS ORCHESTRATOR.
 */
export type AttentionTier = "needs-drew" | "needs-orchestrator" | "in-motion";

export interface TieredEntry extends AttentionEntry {
  tier: AttentionTier;
  /** When the orchestration job first observed this session in its tier. */
  tierSince?: string;
  /** Why this needs Drew — present iff tier is "needs-drew". */
  drewReason?: string;
  /** Published contract for a session matched to a Needs User tier item. */
  publishedTierItem?: TierItem;
  /** What the fleet will do with it — present iff tier is "needs-orchestrator". */
  orchestratorNote?: string;
}

/** One session source's wiring status, for the coverage note (#898 §5). */
export interface SourceCoverage {
  source: SessionSource;
  label: string;
  wired: boolean;
  detail: string;
}

export function refKey(ref: GhRef): RefKey {
  return `${ref.repo}#${ref.number}`;
}

export function parseRef(key: RefKey): GhRef {
  const m = /^([\w.-]+\/[\w.-]+)#(\d+)$/.exec(key);
  if (!m) throw new Error(`not a repo-qualified ref: ${key}`);
  const number = Number(m[2]);
  if (!Number.isSafeInteger(number)) throw new Error(`ref number is not a safe integer: ${key}`);
  return { repo: m[1], number };
}

/** The one shared ref-validity rule (#4952): a value is a usable RefKey
 *  only if parseRef accepts it — owner/repo#N shape AND a safe-integer
 *  number. Boundary validators and store-load gates route through this
 *  instead of re-checking the shape with a local regex whose \d+ group
 *  admits numbers parseRef (and refUrl) then throw on. */
/** The ref contract (design #6242, closed out by the Phase 4 inventory on
 *  #6243): a ref is an annotation, not identity. (1) Validity is
 *  isValidRef only - no local shape checks. (2) An invalid ref is dropped
 *  at the consumption step beside its gate: the item survives, the drop
 *  is traced (log or count). (3) Producers mint only valid refs: scrapes
 *  route through refsInText / titleRefs, which filter with isValidRef,
 *  and constructors validate before minting. (4) Rendering or deriving
 *  reaches refUrl for stored or feed-derived refs only through a guard
 *  (an isValidRef check, a load/read gate upstream, or a safe-link
 *  helper); an invalid ref renders as plain text, never a throw.
 *  Code-built refs (issue(n), fixture literals, validated config) are
 *  exempt from (4): parseRef's throw is their test-time assertion. */

export function isValidRef(value: unknown): value is RefKey {
  if (typeof value !== "string") return false;
  try {
    parseRef(value as RefKey);
    return true;
  } catch {
    return false;
  }
}

const GH_URL = /https:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/(?:issues|pull)\/(\d+)/g;

/** Every GitHub issue/PR URL in a piece of text, as ref keys (deduplicated). */
export function refsInText(text: string): RefKey[] {
  const out = new Set<RefKey>();
  for (const m of text.matchAll(GH_URL)) {
    const key = m[1] + "#" + m[2];
    if (isValidRef(key)) out.add(key);
  }
  return [...out];
}

export function refUrl(key: RefKey, kind: GhKind = "issue"): string {
  const { repo, number } = parseRef(key);
  return `https://github.com/${repo}/${kind === "pr" ? "pull" : "issues"}/${number}`;
}

// ---------------------------------------------------------------------------
// Orchestration section (#899): the recurring orchestration job's output,
// carried in the fleet feed and served at /api/orchestration.json. The
// dashboard's today view (#898) consumes it: tiered needs-you items with
// per-item reasons, a flat dependency view, and per-goal measurements.
// The orchestrator republishes the whole section every run; an item
// absent from the newest section has expired out.
// ---------------------------------------------------------------------------

/** Assignment/measurement horizon buckets (the #899 priority ladder). */
export type Horizon = "today" | "tomorrow" | "next-3-days" | "longer" | "incoming";

export type TierName = "needs-drew" | "needs-orchestrator";

/** Where a queue item came from — same source labels as the session feed. */
export type OrchestrationSource =
  | "opencode-sandbox"
  | "opencode-laptop"
  | "jules"
  | "claude"
  | "backlog"
  | "tracked"
  | "github"
  /** Aggregator-synthesized watchdog items (#1148): derived live from
   *  health/probe diagnoses, never published by the orchestrator. */
  | "watchdog";

/** A prerequisite: "blocked by X; X is being worked by session S". */
export interface DependencyRef {
  /** Human label of the prerequisite task. */
  task: string;
  /** "owner/repo#123" when the prerequisite is a GitHub item. */
  ref?: RefKey;
  status: import("./orchestration-dependency.ts").DependencyStatus;
  /** Session working the blocker, when one is. */
  workerSessionId?: string;
  /** Human label for the worker, e.g. "opencode-laptop · Jules 4259…". */
  workerLabel?: string;
}

/** One classified queue item in a needs-* tier. */
export interface TierItem {
  /** sessionId | "owner/repo#123" | "jules:<id>" | tracked goal id. */
  id: string;
  kind: "session" | "decision" | "task" | "gap";
  title: string;
  source: OrchestrationSource;
  /** AttentionState for sessions; a free label otherwise. */
  state?: string;
  /** One line: why this item sits in this tier. */
  reason: string;
  /** ISO: first classified into this tier. */
  since: string;
  /** ISO: most recent orchestrator run that still observed the item. */
  lastSeenAt: string;
  ref?: RefKey;
  sessionId?: string;
  /** The pending question, trimmed, for question-stopped items. */
  question?: string;
  /** Task items: ladder bucket. */
  horizon?: Horizon;
  blockedBy?: DependencyRef[];
  /** The orchestrator's recorded resolution or handoff note. */
  recommendedAction?: string;
  /** #1290 extension fields — all optional, validated per item fail-soft
   *  in the live source (src/tier-items.ts); the section gate in feed.ts
   *  never learns them, so a malformed extension drops, never the item. */
  whyUser?: WhyUserClass;
  /** 1–3 sentence plain-language version of the item. */
  summary?: string;
  /** What happens if this sits unanswered. When the publisher omits it,
   *  the live source computes the fallback from `since`. */
  ifIgnored?: string;
  options?: TierItemOption[];
  questions?: TierItemQuestion[];
  delegation?: TierItemDelegation;
}

/** Why an item needs the user, per the #1290 contract. Naming is
 *  role-based (2026-10-27 decision): no new Drew-named identifiers — the
 *  legacy `needsDrew` tier array name is the published shape and stays. */
export type WhyUserClass = "decision" | "missing-info" | "approval" | "access" | "policy";

/** A publisher-offered answer option on a needs-user item (#1290).
 *  Picking one posts the `answer` verb with the option's id. */
export interface TierItemOption {
  id: string;
  label: string;
  /** The survey question this shortcut answers, when it is one of the
   *  question's alternate controls. */
  questionId?: string;
  description?: string;
  /** Predicted effect of picking this option, shown under its button. */
  effect?: string;
}

export type TierItemQuestionType = "single" | "multi" | "text" | "yesno";

/** One survey question on a needs-user item (#1290). `covers` names the
 *  decision the answer settles; it is mandatory, so a survey can never
 *  be decoration. */
export interface TierItemQuestion {
  id: string;
  prompt: string;
  type: TierItemQuestionType;
  options?: { id: string; label: string }[];
  /** The sanitizer defaults an absent flag to true. */
  required: boolean;
  covers: string;
}

export type DelegationMode = "user" | "first-pass" | "auto";
export type DelegationStatus = "idle" | "working" | "proposal-ready" | "unable" | "done";

/** A drafted, NOT-yet-applied first-pass proposal (#1290/#1293). Present
 *  exactly when the delegation status is `proposal-ready`. Proposal
 *  identity is (item id, delegation runId, delegation updatedAt). */
export interface DelegationProposal {
  summary: string;
  detail?: string;
  proposedChanges?: string[];
  at: string;
}

/** The structured inability record — the ONLY way a delegated item comes
 *  back to the user (#1292). Present exactly when status is `unable`. */
export interface DelegationUnable {
  reason: string;
  whatItTried: string[];
  whatItNeeds: string;
  at: string;
}

/** Delegation state for a needs-user item (#1290), validated as a unit
 *  by the per-item sanitizer: any inconsistency drops the whole field,
 *  never the item. */
export interface TierItemDelegation {
  mode: DelegationMode;
  status: DelegationStatus;
  updatedAt: string;
  runId?: string;
  proposal?: DelegationProposal;
  unable?: DelegationUnable;
}

/** One task lined up under a goal, with its ladder bucket. */
export interface LinedUpTask {
  title: string;
  ref?: RefKey;
  status: "in-progress" | "queued" | "blocked" | "done-recently";
  horizon: Horizon;
  /** Why this bucket (due date, Drew's pick, NEXT marker, …). */
  horizonWhy: string;
  blockedBy?: DependencyRef[];
}

/** The orchestrator's measurement of one of Drew's top goals. */
export interface GoalMeasurement {
  /** Tracked/user goal id when known. */
  goalId: string | null;
  goal: string;
  momentum: "moving" | "stalled" | "blocked" | "no-work-lined-up";
  /** One line. */
  summary: string;
  linedUp: LinedUpTask[];
  /** What progressed since the previous orchestrator run, as evidence lines. */
  progressedSinceLastRun: string[];
  stalled: { title: string; since: string; blocker?: string }[];
  /** Findings, e.g. "goal has no tasks lined up". */
  gaps: string[];
}

/** The whole orchestration section, as embedded in the fleet feed. */
/**
 * The orchestration section's own provenance (#1110): the sources the
 * producing run read, as the orchestration job publishes them. The
 * object form is the contract — the publisher has always emitted it,
 * and it is strictly richer than a joined string. The aggregator's
 * feed boundary also accepts the legacy plain-string form older runs
 * published and normalizes it to this shape (see feed.ts), so every
 * consumer sees exactly this type.
 */
export interface OrchestrationProvenance {
  /** One human-readable note per source the run read. */
  sources: string[];
  /** The producing run, when the publisher records it here too. */
  runId?: string;
}

export interface OrchestrationSection {
  version: 1;
  /** ISO timestamp of the orchestrator run that produced this section. */
  generatedAt: string;
  /** "orch-<ISO>" — the producing run. */
  runId: string;
  /** What the producing run read (the section's own provenance). */
  provenance: OrchestrationProvenance;
  tiers: { needsDrew: TierItem[]; needsOrchestrator: TierItem[] };
  /** Flat cross-item dependency view for one-place rendering. */
  dependencies: (DependencyRef & { taskRef?: RefKey })[];
  goals: GoalMeasurement[];
  /** What the producing run pushed back into motion. */
  actions: { at: string; kind: string; target: string; summary: string }[];
}

// ---------------------------------------------------------------------------
// Slice 3 (#906): pluggable pages, dashboard comments, the DNS register
// view, and the agent/session identity registry.
// ---------------------------------------------------------------------------

/** One row of the DNS/domain register (#902's register file, parsed). */
export interface DnsEntry {
  domain: string;
  registrar: string;
  dnsHost: string;
  /** Next renewal date, "YYYY-MM-DD". */
  renewal: string;
  /** "ON" | "OFF" | "unknown" — as the register states it. */
  autoRenew: string;
  /** List renewal price in USD, when the register names one. */
  priceUsd: number | null;
  priorYearCost: string;
  /** The register's "Where it's used" evidence cell. */
  used: string;
  /** The register's "Plan / status" cell. */
  plan: string;
  /** The register's "Review?" cell. */
  review: string;
  /** Derived from `plan`: in use, earmarked for a project, or unused. */
  status: "active" | "earmarked" | "unused";
}

/** The register as the collector embeds it in the fleet feed. */
export interface DnsSection {
  /** ISO timestamp of the collector run that parsed the register. */
  generatedAt: string;
  /** Where the register came from (file + pipeline owner). */
  source: string;
  /** Sum of list renewal prices across the register, USD/yr. */
  totalAnnualListUsd: number;
  entries: DnsEntry[];
}

// ---------------------------------------------------------------------------
// AA cost explorer: the Artificial Analysis import data (Turso
// `ainventory_*`, latest import batch) as the collector embeds it in the
// fleet feed. The figures are the import snapshot's — AA Intelligence
// Index v4.3.2, Test_Runs snapshots of Sep–Oct 2026 — not a live AA pull;
// the section's provenance says exactly which batch and files they are.
// ---------------------------------------------------------------------------

/** One import source file behind the AA section (freshness evidence). */
export interface AaSourceInfo {
  name: string;
  kind: string;
  /** When the ainventory import read the file. */
  importedAt: string | null;
  /** The file's own modification time in Drive. */
  driveModifiedAt: string | null;
}

/** One row of ainventory.v_rankings (the explorer's headline table). */
export interface AaRanking {
  rowIndex: number;
  testRunKey: string;
  modelVariantKey: string;
  /** Display family name, e.g. "GPT-6.1 Sol". */
  family: string;
  creator: string;
  effort: string | null;
  benchmarkVersionKey: string | null;
  rawScore: number | null;
  adjustedScore: number | null;
  costTask: number | null;
  timeTaskSec: number | null;
  speedTps: number | null;
  qualStatus: string | null;
  availability: string | null;
  eligible: boolean;
  intelEffPerUsd: number | null;
  usdPerUsableUnit: number | null;
  pointsPerDollar: number | null;
  pointsPerSecond: number | null;
  balancedValue: number | null;
  smartValue: number | null;
  speedValue: number | null;
  rankBalanced: number | null;
  rankSmart: number | null;
  rankSpeed: number | null;
  rankIntelligence: number | null;
  rankLowCost: number | null;
}

/** One row of ainventory.v_threshold_metrics: is this config "usable"
 * (clears the surplus bar) at a given target intelligence level? */
export interface AaThreshold {
  testRunKey: string;
  target: number;
  usable: boolean;
  levelledScore: number | null;
  costTask: number | null;
  /** Minutes per task at this config. */
  timeMin: number | null;
  usdPerUsablePoint: number | null;
}

/** One AA Intelligence Index row of ainventory.measurement_events (canonical, code#4401). */
export interface AaConfig {
  modelName: string;
  benchmark: string;
  /** The import's effort label, verbatim (e.g. "Adaptive Reasoning,
   * High Effort, Default Fallback") — never shortened or invented. */
  effort: string | null;
  intelligence: number | null;
  costPerTaskUsd: number | null;
  speedTps: number | null;
}

/** One Test_Runs row, mapped by the sheet's own header row: per-config
 * timing. Null timing = the import never measured it — the page says
 * "not measured", it does not estimate. */
export interface AaTestRun {
  testRunKey: string;
  modelVariantKey: string;
  snapshotDate: string | null;
  intelligence: number | null;
  costPerTaskUsd: number | null;
  outputSpeedTps: number | null;
  ttftSeconds: number | null;
  firstAnswerSeconds: number | null;
  e2e500Seconds: number | null;
  timePerTaskSeconds: number | null;
}

/**
 * One Coding Agent Index row of ainventory.measurement_events (the
 * import's Coding_Agent_Results rows): a model + effort + agent
 * harness observation, kept strictly separate from the AA Intelligence
 * Index — no score conversion between the indexes (the ChatGPT
 * explorers' cross-benchmark rule). Component scores are the published
 * fractions (0–1) of DeepSWE v1.1 / Terminal-Bench 4.0 / SWE-Atlas-QnA;
 * the page renders them as percents.
 */
export interface AaCaiRow {
  /** Model name as reported, effort included, e.g. "GPT-6.1 Sol (xhigh)". */
  modelName: string;
  /** Family display name: modelName with the trailing "(effort)" removed. */
  family: string;
  /** Creator display name, mapped from the observation key's creator slug. */
  creator: string;
  /** Effort label as reported ("not stated" stays "not stated"). */
  effort: string | null;
  /** Benchmark version, e.g. "v1.5" (one historical "v1.4" row rides along). */
  version: string | null;
  /** Coding Agent Index score (0–100 scale of that index). */
  score: number | null;
  /** Published cost per coding task, USD; null = not published/comparable. */
  cost: number | null;
  /** Average agent wall time per task, seconds. */
  wallSec: number | null;
  /** Total token usage per task. */
  tokensPerTask: number | null;
  /** Agent harness the observation ran under, e.g. "Codex". */
  harness: string | null;
  deepSwe: number | null;
  terminalBench: number | null;
  sweAtlas: number | null;
  snapshotDate: string | null;
  sourceUrl: string | null;
}

/**
 * One current token price from the ainventory event log
 * (v_current_prices — the #1248 append-only price events, resolved to
 * current): USD per 1M tokens for one model id (models.dev-style
 * "provider/model"), one context band, one rate window. windowKind is
 * "flat" unless the provider runs a time-of-day schedule.
 */
export interface AaPrice {
  /** Models.dev-style id the price is recorded under. */
  modelName: string;
  inputPer1M: number | null;
  outputPer1M: number | null;
  cacheReadPer1M: number | null;
  cacheWritePer1M: number | null;
  contextMinTokens: number | null;
  contextMaxTokens: number | null;
  windowKind: string | null;
}

/**
 * Pool/catalog coverage, computed by the collector from the repo's
 * .opencode/opencode.jsonc (provider catalog + model_routes leaves,
 * nested routes expanded) against the AA-measured model names.
 * Best-effort: name matching is normalization + a small alias map in
 * src/aa.ts, so a miss means "not matched", never "does not exist".
 */
export interface AaCoverage {
  /** AA-measured models with no seat in any route pool. */
  measuredNotPooled: string[];
  /** The subset of those that a provider catalog does carry — measured,
   * reachable, but unrouted (the actionable list). */
  catalogNotPooledMeasured: string[];
  /** Measured models no provider catalog carries under a matched name. */
  measuredNotInCatalog: string[];
  /** Catalog model ids (provider/model) with no AA measurement and no
   * pool seat — e.g. _commandcode/reflection/beam:free. Display names
   * are catalog ids, not AA names, so they can be found in the config. */
  catalogNotPooledUnmeasured: string[];
}

/**
 * One explorer data point: a rankings row joined with its Test_Runs
 * timing row (same testRunKey) and enriched with the derived values
 * the Cost Explorer's charts and perspectives plot — per-dollar and
 * per-second intelligence, Pareto-frontier flags for each chart's axis
 * pair, and the 3-axis dominators ("beaten by") list in the reference
 * design's sense. Built by aaPoints() in src/aa.ts; null always means
 * "not measured", never an estimate.
 */
export interface AaPoint {
  key: string;
  family: string;
  creator: string;
  effort: string | null;
  benchmark: string | null;
  score: number | null;
  cost: number | null;
  time: number | null;
  tps: number | null;
  ttft: number | null;
  pointsPerDollar: number | null;
  pointsPerSecond: number | null;
  /** score / cost, computed when the import's own column is absent. */
  scorePerDollar: number | null;
  /** score / time, computed when the import's own column is absent. */
  scorePerSecond: number | null;
  eligible: boolean;
  qualStatus: string | null;
  /** Agent harness (CAI points only; null on AA points). */
  harness: string | null;
  /** Total tokens per task (CAI points only; the import's AA rows
   * do not carry a per-task token count). */
  tokensPerTask: number | null;
  /** CAI component scores as published fractions (CAI points only). */
  components: { deepSwe: number | null; terminalBench: number | null; sweAtlas: number | null } | null;
  /** On the cost×score Pareto frontier (cheaper-or-equal, smarter-or-equal unbeaten). */
  frontierCost: boolean;
  /** On the time×score Pareto frontier. */
  frontierTime: boolean;
  /** On the cost×time Pareto frontier (lower-left unbeaten). */
  frontierCostTime: boolean;
  /** "Family effort" labels beating this point on score + cost + time at once. */
  beatenBy: string[];
}

/**
 * One model in the fleet's own catalog (the Model Explorer tab): a
 * provider/model entry from .opencode/opencode.jsonc, its pool seats
 * (route ids whose expanded leaves include it), the plan the provider
 * door belongs to (collector-carried registry facts — see
 * AA_PLAN_FACTS in src/aa.ts), and its best AA measurement when the
 * import measured a model of the same normalized name. Assembled by
 * aaCatalogFromConfig() in src/aa.ts.
 */
export interface AaCatalogEntry {
  /** Full catalog id, "provider/model…" (model part may contain /); data-only rows use aa/<provider>/<model>/<effort>. */
  id: string;
  /** False for ranking-only rows absent from every configured provider catalog. */
  configured?: boolean;
  /** AA ranking effort; populated on ranking-only rows. */
  effort?: string | null;
  /** True when the source ranking key explicitly marks this row estimated. */
  estimated?: boolean;
  provider: string;
  /** The provider's display name in the config, else its id. */
  providerName: string;
  model: string;
  /** The model's display name in the config, else the model id part. */
  name: string;
  contextLimit: number | null;
  outputLimit: number | null;
  /** Effort variant ids the config defines for this model, ladder order. */
  variants: string[];
  /** Route ids seating this model (nested routes expanded). */
  routes: string[];
  /** The provider sits in the config's disabled_providers — catalogued but not callable. */
  disabled: boolean;
  /** Plan label from the collector's registry facts, when one is recorded. */
  plan: string | null;
  /** Effective value multiplier of the plan (list-rate dollars per $1), when recorded. */
  multiplier: number | null;
  /** Short plan note (caps, expiries, caveats), when recorded. */
  planNote: string | null;
  /**
   * The model's published OpenCode Go monthly cap in USD, where Go lists
   * one (docs reading, AA value report 2026-10-20) — per-model caps, not
   * a shared pool; the fleet's older workspaces may meter pooled.
   */
  goCapUsd: number | null;
  /** Best AA intelligence measured for this model name, when measured. */
  aaScore: number | null;
  /** $/task of that best-scoring AA measurement. */
  aaCostPerTask: number | null;
  /** Fastest measured time/task among the family's ranked rows. */
  aaTimePerTask: number | null;
  /**
   * Current token rates (USD per 1M) from the ainventory price event
   * log, when a price is recorded for this model — the Model Explorer's
   * task-projection calculator prices from these, and only these.
   * `bands` are the recorded context bands (the projection picks the
   * band the task's per-turn input falls in, like Site 2's long-tier
   * rule); `windowed` marks a provider with a time-of-day schedule
   * (the projection's DeepSeek peak/off-peak toggle reads it).
   */
  rate?: {
    bands: {
      minTokens: number | null;
      maxTokens: number | null;
      input: number | null;
      output: number | null;
      cacheRead: number | null;
      cacheWrite: number | null;
      /** Rate window of the price row: "flat", or a time-of-day window
       * ("peak" / "offpeak") for scheduled providers (DeepSeek). */
      window: string | null;
    }[];
    windowed: boolean;
  } | null;
}

/**
 * One selectable AA workbook version (#3302). The index is built from
 * ainventory.sources rows with kind='drive-workbook' — the complete
 * register; ingest_batches is optional metadata only. Carriers whose
 * batch-bound semantic content has the same fingerprint are collapsed
 * into the newest entry.
 */
export interface AaBatchSummary {
  /** ainventory import batch id (the ?batch= value). */
  importBatch: string;
  /** Workbook file name from sources.name. */
  name: string | null;
  /** When ainventory imported the workbook. */
  importedAt: string | null;
  /** The workbook file's own Drive modification time. */
  driveModifiedAt: string | null;
  /** ingest_batches.ran_at when a metadata row exists, else null. */
  ranAt: string | null;
  /** ingest_batches.inserted_counts when a metadata row exists. */
  insertedCounts: Record<string, number> | null;
  /** Human label: date + short file name. */
  label: string;
  /** sha256 of the batch-bound semantic payload; null until built. */
  fingerprint: string | null;
  /** Whether a usable per-batch payload file exists. */
  cached: boolean;
  /** True for the newest surviving entry. */
  latest: boolean;
}

/** The AA explorer section as the collector embeds it in the fleet feed. */
export interface AaSection {
  status: "ok";
  /** ISO timestamp of the collector run that built the section. */
  generatedAt: string;
  /** ainventory import batch (v_latest_import_batch) the rows came from. */
  batch: string;
  /** Selectable workbook versions, newest first, carrier duplicates
   * collapsed by content fingerprint (#3302). Absent in older feeds. */
  batches?: AaBatchSummary[];
  sources: AaSourceInfo[];
  rankings: AaRanking[];
  thresholds: AaThreshold[];
  configs: AaConfig[];
  testRuns: AaTestRun[];
  /** Absent when the collector could not read .opencode/opencode.jsonc. */
  coverage?: AaCoverage;
  /** The fleet catalog for the Model Explorer tab, from the same
   * config read as coverage; absent on the same condition. */
  catalog?: AaCatalogEntry[];
  /** Coding Agent Index rows of the same batch (separate benchmark
   * family — the explorer's "Coding agents" perspective); absent when
   * the collector's payload predates them. */
  cai?: AaCaiRow[];
  /** Current token prices from the ainventory price event log
   * (v_current_prices); absent on the same condition as cai. */
  prices?: AaPrice[];
  /** Set by the collector when this section is the last good payload
   * re-served after a failed collection (code#3332); absent on a fresh
   * build. generatedAt stays the good build's time. */
  stale?: boolean;
  /** Why the latest collection failed, when stale. */
  staleReason?: string;
}

/** The section's degraded form: the collector could not reach Turso
 * (or the payload failed its check) and no last good payload exists
 * to fall back to (code#3332) — the page renders the reason, and the
 * feed never fails over it. */
export interface AaAbsentSection {
  status: "absent";
  reason: string;
  generatedAt: string;
}

export type AaFeedSection = AaSection | AaAbsentSection;

/**
 * A dashboard comment (#906 §2). Distinct from the projector's `Comment`
 * (GitHub's own stream): these are written ON the dashboard, keyed by a
 * stable object ref — "gh:<owner/repo#N>" for GitHub-backed objects,
 * "orch:<tier item id>", "session:<sessionId>", a board item id
 * ("kaneo:…"/"gh:…"), or a roadmap subject ("grist:…") — so threads
 * survive feed republishes.
 */
export type DashCommentKind = "message" | "note" | "github";

/** Who wrote a dashboard comment. No anonymous comments exist. */
export interface DashAuthor {
  kind: "drew" | "muse" | "agent";
  /** Stable identity id ("drew", "muse", a registry/session id, …). */
  id: string;
  /** Human display name, rendered verbatim. */
  label: string;
  /** For agent authors: the session the comment came from, when known. */
  sessionId?: string;
}

/** How a comment's author was established (#1253 §5). */
export type CommentProvenance = "verified" | "asserted-legacy";

/** How a registry record's author identity was established (#1253 §5). */
export type RegistryProvenance = "verified" | "asserted-legacy";

export interface DashComment {
  id: string;
  /** The object ref the thread hangs on (see above). */
  objectRef: string;
  kind: DashCommentKind;
  author: DashAuthor;
  /** True only when a privileged Drew/Muse author supplied the configured operator token. */
  authorVerified?: boolean;
  /**
   * Where the author came from (#1253 split 4, #9606): "verified" when
   * the server derived it from a validated Cloudflare Access identity,
   * "asserted-legacy" when it is the caller's own claim (Access not
   * configured, or a record written before provenance existed). Absent
   * on old records; read it through commentProvenance().
   */
  provenance?: CommentProvenance;
  /** Owner-confirmed display link only; never changes author or provenance. */
  linkedIdentity?: { source: RegistrySource; id: string };
  body: string;
  createdAt: string;
  /** kind "message": the orchestrator's triage state. */
  triageState?: "new" | "triaged";
  /** kind "github": the explicit target issue/PR the comment posts to. */
  githubRef?: RefKey;
  /** kind "github": pending until a fleet poster lands it, then posted. */
  githubState?: "pending" | "posted" | "failed";
  /** kind "github", once posted: the live comment URL. */
  githubUrl?: string;
  /** kind "github", when githubState is "failed": the last error a
   *  fleet poster reported (#1210), rendered so a failed comment
   *  shows why it failed, not just that it did. Cleared on posting. */
  githubError?: string;
  /** kind "github", when githubState is "failed": when the most
   *  recent failure was reported (#8586), so the queue renders the
   *  failure's age rather than the comment's age. Refreshed on every
   *  repeat failure alongside githubError; cleared on posting.
   *  Absent on records written before the field existed — readers
   *  fall back to createdAt for those. */
  githubFailedAt?: string;
}

/** Runtime families the session registry tracks. */
export type RegistrySource = SessionSource | "cron";

/**
 * One session in the identity registry (#906 §3): a stable id, a human
 * label, the agent identity it ran as, its parent (sub-sessions), its
 * lifecycle, its token totals where the source reports them, and the
 * task refs it is loosely linked to (from its PR/title/launch record).
 */
export interface SessionRecord {
  /** The session's own stable id (OpenCode ses_…, Jules id, launch id). */
  id: string;
  source: RegistrySource;
  /** Human display name (session title, or a launch-record label). */
  label: string;
  /** Agent identity: "opencode:main", "opencode:<subagent>", "claude-code", "jules", "cron:<job>", … */
  agentId: string;
  /** Display name for the agent identity. */
  agentLabel: string;
  /** Missing on pre-migration rows; those remain asserted-legacy. */
  provenance?: RegistryProvenance;
  /** Parent session id for sub-sessions, else null. */
  parentId: string | null;
  startedAt?: string;
  lastSeenAt?: string;
  /** Runtime-reported outcome or lifecycle label ("in-progress", …). */
  status: string;
  model?: string;
  title?: string;
  directory?: string;
  /** Cumulative tokens (input+output+reasoning), when reported. */
  tokensTotal?: number;
  /** Loose task linkage: GitHub refs this session is working. */
  taskRefs: RefKey[];
}

// ---------------------------------------------------------------------------
// Usage & billing hub (design 2026-10-25, hub-design §1–§4). Family 2
// (SaaS services), the PAYG dollars view, charges evidence, the bubble
// flags, and the append-only snapshot store's record shape. The hub
// evolves the quota page in place: QuotaView above stays untouched for
// its existing consumers; UsageView rides beside it via Source.usage().
// ---------------------------------------------------------------------------

/** How a number was obtained — manual/console reads are first-class. */
export type UsageSourceClass = "api" | "console" | "manual" | "estimate" | "invoice";

export type UsageUnit =
  | "pct"
  | "usd"
  | "cny"
  | "count"
  | "gb"
  | "tokens"
  | "minutes"
  | "hours"
  | "ms"
  | "rows"
  | "ops"
  | "neurons"
  | "other";

/** One measured (or allowance-only) metric on a SaaS service card. */
export interface UsageMetric {
  id: string;
  label: string;
  /** null = an allowance is recorded but usage was not measured. */
  used: number | null;
  limit: number | null;
  unit: UsageUnit;
  /** 0–100+, present when used and limit are both known (or unit is pct). */
  percent?: number;
  /** `used` is a lower bound (e.g. capped API result), so derived
   * percentages must read "at least N%". */
  lowerBound?: boolean;
  /** In the §2 highlight set (front page); false = detail view only. */
  highlight: boolean;
  note?: string;
}

/**
 * A Decision-004 PAYG estimate: low/high as recorded. The counted
 * figure (1.2 × high) is derived at render time, never stored.
 */
export interface PaygEstimate {
  low: number;
  high: number;
  /** What the low/high describe, e.g. "per month" or "Oct 24–25 accrual". */
  period: string;
  note?: string;
}

/** The counted figure for an estimate: 1.2 × high (Decision 004). */
export function countedEstimate(e: PaygEstimate): number {
  return Math.round(e.high * 1.2 * 100) / 100;
}

export type SaasGroup = "database" | "object-storage" | "compute" | "dev-platform" | "domains" | "account-tooling";

export const SAAS_GROUP_LABELS: Record<SaasGroup, string> = {
  database: "Database",
  "object-storage": "Object storage",
  compute: "Compute / platform",
  "dev-platform": "Dev platform",
  domains: "Domains",
  "account-tooling": "Account tooling / flat",
};

/** One dated source read, preserved verbatim-ish for the detail view. */
export interface DatedRead {
  /** ISO date (or datetime) of the read. */
  at: string;
  text: string;
}

/** One family-2 service: a card on the hub, a page at /quota/service/<id>. */
export interface ServiceSources {
  /** The quota-view.md Part (b) section this card was built from, e.g. "### Turso". */
  quotaViewSection: string;
  /** The Summary (b) tracker row's first cell, or null when the service has no row. */
  trackerRow: string | null;
  /** The evidence-baseline research record behind the card's interpretation. */
  baselineDoc: string;
}

export interface SaasService {
  id: string;
  name: string;
  group: SaasGroup;
  /** Plan + price as recorded, e.g. "Workers Paid $5/mo + R2 Paid $0 base". */
  plan: string;
  status: "active" | "candidate" | "no-account" | "unknown";
  metrics: UsageMetric[];
  /** The recorded PAYG estimate, or null when none exists. */
  paygEstimate: PaygEstimate | null;
  /** Why there is no estimate: "not applicable — …" / "not estimable from local records". */
  paygNote?: string;
  /** USD invoiced/charged this period, when a record states it. */
  billedUsd?: number | null;
  /** ISO date/datetime of the freshest dated read behind this card. */
  measuredAt: string | null;
  sourceClass: UsageSourceClass;
  /** Where the card's facts came from, human-readable. */
  sourceNote: string;
  /** Research provenance behind the card (#1058): tracker row, baseline, quota-view section. */
  sources?: ServiceSources;
  /** Renewal/reset as recorded (may be prose, e.g. "cycle ends 2026-10-31"). */
  nextDate?: string | null;
  /** Expected re-measure cadence in days; older reads render stale. */
  cadenceDays: number;
  /** Dated disagreements between sources, shown not resolved (§1.1). */
  conflicts: string[];
  /** Every dated read the extractor found, freshest first (detail view). */
  reads: DatedRead[];
  /** The section's usage prose, trimmed (detail view + shell cards). */
  usageNote?: string;
  /** Pattern-extraction health; absent on older fleet feeds. */
  extractionHealth?: ExtractionHealth;
}

/** A service evaluated in free-services-to-check.md but not represented
 * by an instrumented quota card. Values are copied from that tracker so
 * the overview never invents provider states or pricing behavior. */
export interface UninstrumentedSaasService {
  name: string;
  whatFor: string;
  /** Tracker status text with its dated check kept in checkedAt. */
  status: string;
  checkedAt: string | null;
  overageBehavior: string;
  guardrailNotes: string;
}

/** One line of the PAYG dollars card (§1.2). */
export interface PaygLine {
  id: string;
  label: string;
  /** Accrued this period, when a figure was recorded. */
  accruedUsd: number | null;
  collectedUsd?: number | null;
  estimate?: PaygEstimate | null;
  /** Settled figure reconciled against an invoice record (#1056) — or,
   * for the Meta line, the collected console figure (money that actually
   * moved). Present only once the line has been reconciled. */
  settledUsd?: number | null;
  /** ISO date of the settling invoice/record. */
  settledAt?: string | null;
  /** Full timestamp of the settling record, when the line was reconciled
   * from one — settledAt is date-only, and the write-back in
   * recordsFromPaygLines must preserve the record's original instant so
   * a same-day correction orders correctly (CodeRabbit, PR #10433). */
  settledTs?: string | null;
  /** Source class of the settling record ("invoice" for Cloudflare). */
  settledSource?: UsageSourceClass | null;
  /** settledUsd minus the comparison figure (the estimate's high when the
   * line carries an estimate, else accruedUsd), signed USD. */
  settledVarianceUsd?: number | null;
  /** ISO date the estimate's period ended, when known — drives the
   * stale-estimate flag below. */
  estimatePeriodEnd?: string | null;
  /** Stewardship flag rule (#1056): an unreconciled estimate whose period
   * ended more than one invoice cycle ago, with no settled record. */
  staleEstimate?: boolean;
  /** Unbilled accrual counted toward the $5 bubble (the counted figure). */
  unbilledUsd: number | null;
  note: string;
  measuredAt: string | null;
  sourceClass: UsageSourceClass;
}

/** One observed charge (§2.4 evidence — Plaid/Gmail/receipt class). */
/**
 * What kind of money a charge is (#19406): pay-as-you-go usage, a
 * flat subscription/plan renewal, or not evidenced either way.
 */
export type ChargeBillingType = "payg" | "subscription" | "unknown";

export interface ChargeRow {
  /** ISO date the charge posted/was observed. */
  at: string;
  label: string;
  amountUsd: number;
  /** Payment method as recorded, e.g. "Visa •7535". */
  method: string;
  /** Evidence source for this row. */
  source: string;
  /**
   * PAYG, subscription or unknown, from the source descriptor
   * (#19406, charges-match classifyBillingType). Set on auto-matched
   * rows; absent on hand-fed rows, which reads as unknown.
   */
  billingType?: ChargeBillingType;
}

/**
 * One tripped bubble rule (§1.3): a metric over 80% of its limit, or
 * projected unbilled PAYG over $5 (unbilled accrual only, Q3 default).
 * "quota-action" entries are the eligible quota actions from
 * buildQuotaActions (derive.ts, #1174) — expiry/cancellation, walled,
 * and high-usage — rendered on the same strip, never a second list.
 */
export interface AttentionFlag {
  kind: "over-limit" | "payg-unbilled" | "unmatched-charge" | "credential-lifecycle" | "quota-action";
  label: string;
  detail: string;
  href: string;
  /** Percent (over-limit) or counted dollars (payg-unbilled); worst first. */
  severity: number;
}

/**
 * One actionable quota entry (#1174): an expiring/cancelled plan
 * period, a walled pool, or a high-usage window whose reset is far
 * enough away to act on. Derived once by buildQuotaActions (derive.ts)
 * from the pools' typed source data — never by scraping display
 * prose — and rendered identically on /quota, /today, and /attention.
 * An entry exists only while its source condition holds: past
 * deadlines and cleared states produce no entry, so nothing goes
 * stale and nothing renders twice.
 */
export type QuotaActionKind = "expiry" | "walled" | "high-usage";

export interface QuotaAction {
  /** Stable per pool + kind, so surfaces dedupe by identity. */
  id: string;
  poolId: string;
  provider: string;
  plan: string;
  kind: QuotaActionKind;
  /** Actionable one-liner, e.g. "OpenCode Go — Personal ends 2026-11-02". */
  title: string;
  /** Reason + deadline + concrete next step, when the source names one. */
  detail: string;
  /** ISO deadline when the source carries one (expiry date, wall lift, reset). */
  deadline: string | null;
  href: string;
}

/**
 * The quota plane's latest-state contract (Stage 2, #1151): one entry
 * per provider credential the gatherer read this tick, each window
 * carrying the hub's {value, pctOfLimit, resetsAt, measuredAt, source,
 * state} shape. Written by scripts/gather-quota.ts to
 * quota-current.json beside fleet-feed.json; the collector embeds it
 * in the feed as `quotaCurrent` for the laptop aggregator.
 */
export interface QuotaCurrentWindow {
  /** Window key from the provider result (e.g. "weekly", "5h", "credits_balance"). */
  name: string;
  /** Used value in the window's own unit: percent for plan windows, null for label-only rows. */
  value: number | null;
  /** Used percent of the window's limit, or null when the provider reports no percent. */
  pctOfLimit: number | null;
  /** Human label for non-percent values (e.g. a balance "¥44.29"), or null. */
  valueLabel: string | null;
  windowSeconds: number | null;
  resetsAt: string | null;
  measuredAt: string;
  source: string;
  state: "ok" | "error" | "lapsed";
}

export interface QuotaCurrentEntry {
  providerId: string;
  providerName: string;
  /** Hub snapshot/pool service id this provider's records land under. */
  serviceId: string;
  credentialId?: string;
  credentialLabel?: string;
  /** Internal provenance marker: this row came from the configured quota-credential registry. */
  credentialWatch?: boolean;
  /** Present only when the provider exposes an authoritative expiry instant. */
  credentialExpiresAt?: string;
  /** Provenance class for the provider's credential source; never a credential value. */
  credentialSource?: "claude-code" | "opencode" | "environment";
  planLabel?: string;
  /** Provider-side failure classification, when the quota module
   *  carries one (e.g. meta's "no-data"); never a credential value. */
  failureClass?: string;
  /** ISO time of the provider's last successful read, when the quota
   *  module carries one; lets readers age a degraded row honestly. */
  lastSuccessAt?: string;
  state: "ok" | "error" | "lapsed" | "unconfigured";
  measuredAt: string;
  /** #1268: ISO time of the tick that retained this entry from the
   *  previous tick after the provider's run errored. The data is
   *  last-known, never a fresh read: readers classify it stale
   *  regardless of measuredAt freshness (a retained entry is usually
   *  only one tick old, well inside the freshness bound). Absent on
   *  fresh reads. */
  retainedFromFailedTick?: string;
  /** #8725: why the tick that retained this entry failed, when the
   * gatherer classified the failure (Claude leg kinds: rate_limited,
   * credential, other). A rate-limit retention must never be read
   * downstream as a credential or session failure. */
  retentionFailureKind?: string;
  source: string;
  error?: string;
  windows: QuotaCurrentWindow[];
  /** The provider result's raw usage object, kept for fidelity until consumers settle. */
  usage?: unknown;
}

/** One gatherer tick's health record, embedded in quota-current.json and kept standalone. */
export interface QuotaGatherHeartbeat {
  tickAt: string;
  ok: boolean;
  durationMs: number;
  perProvider: Record<
    string,
    { state: "ok" | "error" | "lapsed"; ms: number; rows: number; error?: string; errorKind?: string }
  >;
  /** Set when the tick itself failed before any provider ran (import / credential store). */
  error?: string;
}

export interface QuotaCurrentFile {
  version: 1;
  generatedAt: string;
  source: string;
  heartbeat: QuotaGatherHeartbeat;
  providers: QuotaCurrentEntry[];
  /** Provider-auth keeper projection (#6671): both keepers' alert
   * state, embedded by the gatherer from the renewal state files
   * beside quota-current.json. Additive; absent on older files. */
  providerAuth?: import("./provider-auth-alerts.ts").ProviderAuthAlert[];
  /** Parser diagnostics for malformed entries removed at the ingest boundary. */
  sanitized?: { droppedProviders: number; droppedWindows: number };
}

/**
 * One snapshot-store record (§4). Estimates are stored as a low/high
 * pair with unit "usd-est"; the 1.2× rule applies at render.
 */
export interface SnapshotRecord {
  /** ISO timestamp of the observation (its original date, for backfill). */
  ts: string;
  serviceId: string;
  metricId: string;
  value: number | { low: number; high: number };
  /** "cny" is a first-class currency unit (#1052): a yuan balance is
   * stored in yuan and never converted — no FX rate exists here. */
  unit: "pct" | "usd" | "cny" | "count" | "gb" | "tokens" | "usd-est" | "minutes" | "hours" | "gb-hours";
  limit?: number | null;
  resetsAt?: string | null;
  source: UsageSourceClass;
  observedBy: string;
}

/** The hub's family-2 + PAYG + charges model, served by Source.usage(). */
export interface UsageView {
  services: SaasService[];
  /** Tracker-derived SaaS services without an instrumented quota card. */
  uninstrumentedServices: UninstrumentedSaasService[];
  payg: PaygLine[];
  charges: ChargeRow[];
  /** Set when no charge evidence could be derived — the strip explains itself. */
  chargesNote?: string;
  attention: AttentionFlag[];
  /** Domains summary from the feed's dns section (§1.4: link, don't fork). */
  domains: { totalAnnualUsd: number; nextRenewal: string | null; domainCount: number } | null;
  /** Flat/renewal-only rows for the subscriptions strip (Q5 default). */
  subscriptions: { name: string; plan: string; renewsAt: string | null }[];
  /** Snapshot history per service id, from the §4 store (may be empty). */
  history: Record<string, SnapshotRecord[]>;
}
