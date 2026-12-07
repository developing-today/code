// Environment configuration. Secrets are read by NAME from the environment
// only — never committed, never printed. Everything has a fixture-safe
// default, except the default Source: implicit fixtures require the
// explicit PM_AGG_DEV=1 switch (#1195).
import { join, dirname } from "node:path";
import { requireHome } from "./home.ts";
import { parseStoreBackend, type StoreBackendKind } from "./store-backend.ts";
import { needsUserStatePath } from "./needs-user-state-path.ts";

// A default may be a thunk, so a HOME-derived default is resolved only when its
// setting is not given (#8220): an explicit override never needs HOME.
const s = (v: string | undefined, d: string | (() => string)): string =>
  v && v.trim() !== "" ? v.trim() : typeof d === "function" ? d() : d;

// The default path for `setting` under HOME, resolved lazily. An unset or empty
// HOME is HomeUnresolvedError naming the setting (#5762 contract), not the
// passwd entry. HOME is read from the process, as before; the env passed to
// loadConfig carries only the overrides.
const fromHome =
  (setting: string, ...segments: string[]) =>
  (): string =>
    join(requireHome(setting, process.env), ...segments);
const AGG_STATE = [".local", "state", "pm-aggregator"] as const;

function parseAggregatorPort(value: string | undefined, name = "PM_AGG_PORT", defaultValue = "4870"): number {
  const normalized = s(value, defaultValue);
  const port = Number(normalized);
  if (!/^\d+$/.test(normalized) || !Number.isSafeInteger(port) || port < 1 || port > 65535) {
    throw new Error(`Invalid ${name}=${JSON.stringify(value)}; expected a decimal integer in range 1-65535`);
  }
  return port;
}

function parseAggregatorCount(value: string | undefined, name: string, defaultValue: string): number {
  const normalized = s(value, defaultValue);
  const count = Number(normalized);
  if (!/^\d+$/.test(normalized) || !Number.isSafeInteger(count) || count < 1) {
    throw new Error(`Invalid ${name}=${JSON.stringify(value)}; expected a decimal integer >= 1`);
  }
  return count;
}

function parseAggregatorHosts(value: string | undefined): string[] {
  const hosts = s(value, "127.0.0.1")
    .split(",")
    .map((host) => host.trim())
    .filter(Boolean);
  if (hosts.length === 0) {
    throw new Error(`Invalid PM_AGG_HOSTS=${JSON.stringify(value)}; expected at least one non-empty host`);
  }
  return hosts;
}

export interface Config {
  /** #6815: where the four remote-capable stores live. "file" is the
   *  dev/test path and rollback target; "turso" is the deployed
   *  canonical backend. Exactly one is active — never both. */
  storeBackend: StoreBackendKind;
  /** Default Source: "live" when PM_AGG_SOURCE=live; "fixtures" when
   * explicitly requested, or when PM_AGG_DEV=1 allows the implicit
   * (unset/invalid PM_AGG_SOURCE) fixture default. Anything else
   * throws at startup rather than silently serving canned data (#1195). */
  source: "fixtures" | "live";
  port: number;
  /** Bind addresses (PM_AGG_HOSTS, comma-separated). Default loopback. */
  hosts: string[];
  /** Fleet feed file written by scripts/collect-fleet-feed.ts (#890). */
  feedFile: string;
  /** Dashboard comments store (#906 §2) — the aggregator's own writable data. */
  commentsFile: string;
  promptsFile: string;
  /** Prompt attachment blobs (#10036 S7, design #9539 §6): the storage
   *  decision of record puts them in the pm-stack host data dir, next to
   *  the prompts file by default (PM_AGG_PROMPT_ATTACHMENTS_DIR). */
  promptAttachmentsDir: string;
  /** Sync-mode answer wait for prompt submissions (#10033 S3, design
   *  #9539 §3.5): a sync-block request blocks at most this long, and a
   *  sync-ws channel closes with a typed timeout outcome after it.
   *  120s default, configured by PM_AGG_PROMPT_SYNC_TIMEOUT_MS. */
  promptSyncTimeoutMs: number;
  /** #10032 S1: fleet queue that prompt submissions are enqueued to
   *  (PM_AGG_PROMPT_QUEUE). Unset or blank means submissions are only
   *  stored and nothing is enqueued. */
  promptQueue: string | null;
  /** Append-only roadmap annotation store (#1284), separate from comments. */
  roadmapAnnotationsFile: string;
  /** Checkout of developing-today/code on the aggregator host; the
   * repo-file roadmap source (#1738) reads planning/roadmaps/*.md here. */
  codeCheckout: string;
  /** Checkout of dezren39/darwin-nix on the aggregator host; the
   * repo-file roadmap source (#1738) reads ROADMAP.md here. */
  nixCheckout: string;
  /** Dashboard actions store (#1152/#1154/#1156) — triage write path. */
  actionsFile: string;
  /** Per-class trust rulings for the source-conflict inbox (#1282 slice 2). */
  conflictRulingsFile: string;
  /** Saved-views store (#1276) — named per-person filter sets. */
  viewsFile: string;
  /** Cross-stack event log store (#1739) — one chronological stream. */
  eventsFile: string;
  /** Identity-to-role registry (#9604), separate from the session registry. */
  identityRegistryFile: string;
  /** Shared HS256 secret used only to mint short-lived brokered-write tokens. */
  stackTokenSecret: string | null;
  /** Break-glass owner token store (#9608) — written only by the local
   * owner CLI (scripts/issue-break-glass-token.ts); hashes only. */
  breakGlassFile: string;
  /** Outage-queued action writes (#9608, design #1253 section 6):
   * writes queued unverified during an Access/IdP outage, held out
   * of the actions store until a fresh login confirms the claim. */
  outageQueueFile: string;
  /** Source freshness invalidation journal, separate from #1739/#3321. */
  freshnessFile: string;
  /** Loopback-only publisher listener; never included in PM_AGG_HOSTS. */
  freshnessPort: number;
  /** Queue-broker base URL for the read-only fleet-queue collector
   * (#9920). The broker is laptop-local (loopback + tailnet only). */
  queueBrokerUrl: string;
  /** File holding the queue-broker agent token the collector sends
   * as X-Agent-Token on read verbs only (#9920). Never a write or
   * dispatch credential. */
  queueBrokerTokenFile: string;
  activityFile: string;
  /** Append-only outcome-fact ledger (#10910): the outcome consumer
   *  projects the GitHub hot list into it on the activity cadence. */
  outcomeFile: string;
  /** JSONL queue/session binding records (#10910) the outcome consumer
   *  joins hot-list events through; an absent file means no bindings
   *  exist yet, so facts land explicitly unattributed. */
  outcomeBindingsFile: string;
  /** Curated quality relationships for the outcome view (#2072 req 6). */
  outcomeQualityLinksFile: string;
  /** Durable identity-registry store (#906 §3), merged on every read. */
  registryFile: string;
  /** Usage snapshot store (hub §4): a directory of monthly JSONL files. */
  snapshotsDir: string;
  /** Scheduled-digest archive (#1278): one JSON file per digest. */
  digestsDir: string;
  /** Append-only notification state/send/suppression log (#3317). */
  notificationsFile: string;
  /** Needs-Drew question store (#8568): fleet workers blocked on Drew. */
  needsDrewFile: string;
  /** Applier ledger (#14043 S3): one row per answer_id carried to the
   *  queue broker's decide verb, so no answer is applied twice. */
  actionsExecApplyFile: string;
  /** Decision-set store (#8766): batched decisions-page sets. */
  decisionsFile: string;
  /** Decision-set event log (#9335 v2): append-only JSONL of every
   * decision-set interaction (submit/defer/request-info/draft/edit). */
  decisionsEventsFile: string;
  /** Decision-set event outbox (#9335 v2): the same events wrapped as
   * pending sync records for the Turso/Cloudflare leg. */
  decisionsOutboxFile: string;
  /** Stack-health state written by the sentinel intake extension (#8568). */
  stackHealthFile: string;
  /** Host-health snapshot written by pm-stack/host-health-collector.py
   * (#10141): claimant mode + PM unit states the watchdog derives
   * silent-failure tier items from. Read-only for the aggregator. */
  hostHealthFile: string;
  /** #10383: where the bounded dashboard routes keep their last good
   *  response, so the first request after a restart can serve it. */
  lastGoodDir: string;
  /** Versioned item-history JSONL (#3981) the forecast contract
   * (#3984) derives from: one cutoff per line, read via
   * ItemHistoryStore. */
  itemHistoryFile: string;
  /** Append-only SLO sample journal (#9988): one facet sample per minute,
   * read back for the error-budget display on /health. */
  sloJournalFile: string;
  /** The stewardship quota view; the hub's live fallback source when the
   * fleet feed carries no saas/payg sections yet (hub §2.3). */
  quotaViewFile: string;
  /** Fixed research records linked from /quota; siblings of the free-services tracker by default. */
  quotaBaselineFile: string;
  quotaMasterTrackerFile: string;
  /** Tracker of evaluated free services without automated quota cards (#1172). */
  freeServicesTrackerFile: string;
  cloudflareExportFile: string;
  /** The provider quota registry; the hub's second dated-read source
   * (billing incidents) for the same fallback path. */
  quotaRegistryFile: string;
  /** The quota gatherer's latest-state file (#1151), written into the
   * aggregator's own data dir by scripts/gather-quota.ts. */
  quotaCurrentFile: string;
  quotaHeartbeatFile: string;
  /** The deployed OpenCode config (.opencode/opencode.jsonc of the
   * code repo): the section-risk join (#8882) reads its model_routes
   * leaf sets from here. */
  opencodeConfigFile: string;
  coverageSnapshotFile: string;
  /** OpenChamber managed-opencode state file (laptop attention source). */
  openchamberStateFile: string;
  /** The standing OpenCode server's own state file (service-prod.json):
   * url + password for the server the fleet actually runs on. The
   * aggregator reads it as the second laptop attention leg (#1116) —
   * the OpenChamber-managed server it used to read has been gone since
   * 2026-10-29, which left attention single-legged on the collector
   * feed until the 2026-11-10 fixture incident. */
  opencodeServerStateFile: string;
  /** Read-only directory containing mcpx daemon's rotated call ledger. */
  mcpxCallLedgerDir: string;
  /** Read-only fleet CLI invocation JSONL ledger. */
  fleetInvocationLedgerFile: string;
  kaneo: {
    baseUrl: string;
    /** Kaneo's client URL — the Origin its auth accepts (better-auth). */
    origin: string;
    email: string | null;
    password: string | null;
    /** Authoritative project slug -> repo registry (#1201):
     * pm-stack/kaneo-projects.json. Unknown slugs stay unmapped. */
    projectsFile: string;
  };
  grist: {
    baseUrl: string;
    apiKey: string | null;
    docId: string;
  };
  projector: {
    baseUrl: string | null;
    /** Shared projector bearer token used only to ack the GitHub hot-list cursor. */
    apiToken: string | null;
  };
  /** Probe targets for the /health page (#1147): the stack services the
   * aggregator does not otherwise read. Kaneo/Grist/projector targets
   * already live in their own sections above. */
  pad: {
    baseUrl: string;
  };
  readyForAgent: {
    baseUrl: string;
  };
  /** Canonical HTTPS origin for the PWA + push deep links (#3316 §4):
   * Tailscale Serve fronts the aggregator at this origin; the
   * plain-HTTP tailnet listener is not a secure context and can
   * never hold a service worker or a push subscription. */
  publicOrigin: string;
  /** Alert throat (#3676): escalation ack window + engine cadence. */
  alerts: {
    ackWindowMin: number;
    tickMs: number;
  };
  /** Notify relay (#8569 Phase 2 step 1): the Cloudflare edge
   * dead-man's switch the aggregator heartbeats to and mirrors
   * its push subscriptions into. `url` is null until the relay is
   * deployed and PM_AGG_NOTIFY_RELAY_URL is set — the client is a
   * no-op while unset, so this config is safe to ship ahead of
   * the deploy. `stateFile` persists the subscription snapshot
   * seq (the edge keeps only the highest; a lost counter would
   * regress loudly, and the client re-adopts from /status). */
  notifyRelay: {
    url: string | null;
    stateFile: string;
  };
}

function parseAggregatorSource(env: Record<string, string | undefined>): "fixtures" | "live" {
  const raw = env.PM_AGG_SOURCE;
  const value = raw?.trim() ?? "";
  // #1195: an explicit choice is always honored — "live" for the
  // deployment, "fixtures" for deliberate fixture work.
  if (value === "live" || value === "fixtures") return value;
  // Anything else (unset, empty, or a typo) silently serving fixtures
  // would let a non-development deployment look healthy while showing
  // canned data, so fixture mode here requires the explicit dev switch.
  if (env.PM_AGG_DEV === "1") return "fixtures";
  throw new Error(
    `Refusing to serve fixture data outside explicit dev mode: PM_AGG_SOURCE=${JSON.stringify(raw ?? null)}; ` +
      `set PM_AGG_SOURCE=live, or PM_AGG_SOURCE=fixtures with PM_AGG_DEV=1`,
  );
}

export function loadConfig(env: Record<string, string | undefined> = process.env): Config {
  const promptsFile = s(env.PM_AGG_PROMPTS_FILE, join(process.cwd(), "prompts.json"));
  const freeServicesTrackerFile = s(
    env.PM_AGG_FREE_SERVICES_TRACKER,
    fromHome("PM_AGG_FREE_SERVICES_TRACKER", "hatch-personal/workspace/ai-subscriptions/free-services-to-check.md"),
  );
  return {
    storeBackend: parseStoreBackend(env),
    source: parseAggregatorSource(env),
    port: parseAggregatorPort(env.PM_AGG_PORT),
    hosts: parseAggregatorHosts(env.PM_AGG_HOSTS),
    feedFile: s(env.PM_AGG_FEED_FILE, join(process.cwd(), "fleet-feed.json")),
    commentsFile: s(env.PM_AGG_COMMENTS_FILE, join(process.cwd(), "comments.json")),
    promptsFile,
    promptAttachmentsDir: s(env.PM_AGG_PROMPT_ATTACHMENTS_DIR, join(dirname(promptsFile), "prompt-attachments")),
    promptSyncTimeoutMs: parseAggregatorCount(
      env.PM_AGG_PROMPT_SYNC_TIMEOUT_MS,
      "PM_AGG_PROMPT_SYNC_TIMEOUT_MS",
      "120000",
    ),
    promptQueue: env.PM_AGG_PROMPT_QUEUE?.trim() || null,
    roadmapAnnotationsFile: s(env.PM_AGG_ROADMAP_ANNOTATIONS_FILE, join(process.cwd(), "roadmap-annotations.json")),
    codeCheckout: s(env.PM_AGG_CODE_CHECKOUT, fromHome("PM_AGG_CODE_CHECKOUT", "git", "code")),
    nixCheckout: s(env.PM_AGG_NIX_CHECKOUT, fromHome("PM_AGG_NIX_CHECKOUT", "code", "dezren39-nix")),
    actionsFile: s(env.PM_AGG_ACTIONS_FILE, join(process.cwd(), "actions.json")),
    conflictRulingsFile: s(env.PM_AGG_CONFLICT_RULINGS_FILE, join(process.cwd(), "conflict-rulings.json")),
    viewsFile: s(env.PM_AGG_VIEWS_FILE, join(process.cwd(), "views.json")),
    eventsFile: s(env.PM_AGG_EVENTS_FILE, join(process.cwd(), "events.json")),
    identityRegistryFile: s(
      env.PM_AGG_IDENTITY_REGISTRY_FILE,
      fromHome("PM_AGG_IDENTITY_REGISTRY_FILE", ...AGG_STATE, "identity-registry.json"),
    ),
    stackTokenSecret: env.PM_AGG_STACK_TOKEN_SECRET?.trim() || null,
    breakGlassFile: s(
      env.PM_AGG_BREAK_GLASS_FILE,
      fromHome("PM_AGG_BREAK_GLASS_FILE", ...AGG_STATE, "break-glass-tokens.json"),
    ),
    outageQueueFile: s(
      env.PM_AGG_OUTAGE_QUEUE_FILE,
      fromHome("PM_AGG_OUTAGE_QUEUE_FILE", ...AGG_STATE, "outage-queue.json"),
    ),
    freshnessFile: s(env.PM_AGG_FRESHNESS_FILE, fromHome("PM_AGG_FRESHNESS_FILE", ...AGG_STATE, "freshness.json")),
    freshnessPort: parseAggregatorPort(env.PM_AGG_FRESHNESS_PORT, "PM_AGG_FRESHNESS_PORT", "4871"),
    queueBrokerUrl: s(env.PM_AGG_QUEUE_BROKER_URL, "http://100.99.113.103:4801"),
    queueBrokerTokenFile: s(
      env.PM_AGG_QUEUE_BROKER_TOKEN_FILE,
      fromHome("PM_AGG_QUEUE_BROKER_TOKEN_FILE", ".config", "queue-broker", "token"),
    ),
    // Default is the state dir, NOT cwd (#5389): aggregator runtime state
    // lives in ~/.local/state/pm-aggregator (2026-10-27 precedent), and the
    // cwd default let an env-less run write this store into whatever
    // checkout it started from -- in the primary clone that dirtied the
    // tree and blocked pm-git-sync. install.sh renders PM_AGG_ACTIVITY_FILE
    // to this same path for the unit.
    activityFile: s(
      env.PM_AGG_ACTIVITY_FILE,
      fromHome("PM_AGG_ACTIVITY_FILE", ...AGG_STATE, "activity-ingestion.json"),
    ),
    outcomeFile: s(env.PM_AGG_OUTCOME_FILE, fromHome("PM_AGG_OUTCOME_FILE", ...AGG_STATE, "outcome-facts.jsonl")),
    outcomeBindingsFile: s(
      env.PM_AGG_OUTCOME_BINDINGS_FILE,
      fromHome("PM_AGG_OUTCOME_BINDINGS_FILE", ...AGG_STATE, "outcome-bindings.jsonl"),
    ),
    outcomeQualityLinksFile: s(
      env.PM_AGG_OUTCOME_QUALITY_LINKS_FILE,
      fromHome("PM_AGG_OUTCOME_QUALITY_LINKS_FILE", ...AGG_STATE, "outcome-quality-links.jsonl"),
    ),
    registryFile: s(env.PM_AGG_REGISTRY_FILE, join(process.cwd(), "registry.json")),
    snapshotsDir: s(env.PM_AGG_SNAPSHOTS_DIR, join(process.cwd(), "snapshots")),
    digestsDir: s(env.PM_AGG_DIGESTS_DIR, join(process.cwd(), "digests")),
    notificationsFile: s(
      env.PM_AGG_NOTIFICATIONS_FILE,
      fromHome("PM_AGG_NOTIFICATIONS_FILE", ...AGG_STATE, "notifications.jsonl"),
    ),
    needsDrewFile: needsUserStatePath(env, fromHome("PM_AGG_NEEDS_USER_FILE", ...AGG_STATE)),
    actionsExecApplyFile: s(
      env.PM_AGG_ACTIONS_EXEC_APPLY_FILE,
      fromHome("PM_AGG_ACTIONS_EXEC_APPLY_FILE", ...AGG_STATE, "actions-exec-apply.json"),
    ),
    decisionsFile: s(env.PM_AGG_DECISIONS_FILE, fromHome("PM_AGG_DECISIONS_FILE", ...AGG_STATE, "decisions.json")),
    decisionsEventsFile: s(
      env.PM_AGG_DECISION_EVENTS_FILE,
      fromHome("PM_AGG_DECISION_EVENTS_FILE", ...AGG_STATE, "decision-events.jsonl"),
    ),
    decisionsOutboxFile: s(
      env.PM_AGG_DECISION_OUTBOX_FILE,
      fromHome("PM_AGG_DECISION_OUTBOX_FILE", ...AGG_STATE, "decision-events-outbox.jsonl"),
    ),
    stackHealthFile: s(
      env.PM_AGG_STACK_HEALTH_FILE,
      fromHome("PM_AGG_STACK_HEALTH_FILE", ...AGG_STATE, "stack-health.json"),
    ),
    hostHealthFile: s(
      env.PM_AGG_HOST_HEALTH_FILE,
      fromHome("PM_AGG_HOST_HEALTH_FILE", ...AGG_STATE, "host-health.json"),
    ),
    lastGoodDir: s(env.PM_AGG_LAST_GOOD_DIR, fromHome("PM_AGG_LAST_GOOD_DIR", ...AGG_STATE, "last-good-pages")),
    quotaViewFile: s(
      env.PM_AGG_QUOTA_VIEW,
      fromHome(
        "PM_AGG_QUOTA_VIEW",
        "workspace/goals/stewardship-commission-recurring-review-and-dispatch/hidden_files/visibility/quota-view.md",
      ),
    ),
    freeServicesTrackerFile,
    quotaBaselineFile: s(
      env.PM_AGG_QUOTA_BASELINE,
      join(dirname(freeServicesTrackerFile), "evidence-and-interpretation-baseline-2026-10-20.md"),
    ),
    quotaMasterTrackerFile: s(
      env.PM_AGG_QUOTA_MASTER_TRACKER,
      join(dirname(freeServicesTrackerFile), "master-tracker.md"),
    ),
    cloudflareExportFile: s(
      env.PM_AGG_CLOUDFLARE_EXPORT,
      fromHome("PM_AGG_CLOUDFLARE_EXPORT", "atlas/cloudflare-export/latest.json"),
    ),
    quotaRegistryFile: s(
      env.PM_AGG_QUOTA_REGISTRY,
      fromHome(
        "PM_AGG_QUOTA_REGISTRY",
        "workspace/goals/keep-the-four-repos-healthy/hidden_files/provider-quota-registry.md",
      ),
    ),
    quotaCurrentFile: s(env.PM_AGG_QUOTA_CURRENT_FILE, join(process.cwd(), "quota-current.json")),
    quotaHeartbeatFile: s(
      env.PM_AGG_QUOTA_HEARTBEAT_FILE,
      join(
        dirname(s(env.PM_AGG_QUOTA_CURRENT_FILE, join(process.cwd(), "quota-current.json"))),
        "quota-gatherer-heartbeat.json",
      ),
    ),
    opencodeConfigFile: s(
      env.PM_AGG_OPENCODE_CONFIG_FILE,
      fromHome("PM_AGG_OPENCODE_CONFIG_FILE", "git", "code", ".opencode", "opencode.jsonc"),
    ),
    itemHistoryFile: s(
      env.PM_AGG_ITEM_HISTORY_FILE,
      fromHome("PM_AGG_ITEM_HISTORY_FILE", ...AGG_STATE, "item-history.jsonl"),
    ),
    sloJournalFile: s(
      env.PM_AGG_SLO_JOURNAL_FILE,
      fromHome("PM_AGG_SLO_JOURNAL_FILE", ...AGG_STATE, "slo-journal.jsonl"),
    ),
    coverageSnapshotFile: s(env.PM_AGG_COVERAGE_SNAPSHOT_FILE, join(process.cwd(), "coverage-snapshot.json")),
    openchamberStateFile: s(
      env.PM_AGG_OPENCHAMBER_STATE,
      fromHome("PM_AGG_OPENCHAMBER_STATE", ".config", "openchamber", "managed-opencode", "state.json"),
    ),
    opencodeServerStateFile: s(
      env.PM_AGG_OPENCODE_SERVER_STATE,
      fromHome("PM_AGG_OPENCODE_SERVER_STATE", ".local", "state", "opencode", "service-prod.json"),
    ),
    mcpxCallLedgerDir: s(
      env.PM_AGG_MCPX_CALL_LEDGER_DIR,
      fromHome("PM_AGG_MCPX_CALL_LEDGER_DIR", ".local", "state", "mcpx", "call-ledger"),
    ),
    fleetInvocationLedgerFile: s(env.PM_AGG_FLEET_INVOCATION_LEDGER_FILE, () =>
      join(
        env.XDG_STATE_HOME?.trim() || fromHome("PM_AGG_FLEET_INVOCATION_LEDGER_FILE", ".local", "state")(),
        "fleet",
        "invocations.jsonl",
      ),
    ),
    kaneo: {
      baseUrl: s(env.KANEO_URL, "http://127.0.0.1:5173"),
      // Kaneo's auth accepts only its configured client URL as Origin.
      origin: s(env.KANEO_ORIGIN, s(env.KANEO_CLIENT_URL, "https://kaneo.security.cab")),
      email: env.KANEO_ADMIN_EMAIL ?? null,
      password: env.KANEO_ADMIN_PASSWORD ?? null,
      // The registry is authoritative for slug -> repo (#1201); the reader
      // runs with cwd=pm-stack/aggregator, hence the sibling path.
      projectsFile: s(env.PM_KANEO_PROJECTS_FILE, join(process.cwd(), "..", "kaneo-projects.json")),
    },
    grist: {
      baseUrl: s(env.GRIST_URL, "http://127.0.0.1:8484"),
      apiKey: env.GRIST_API_KEY ?? null,
      // The "Program roadmap" document seeded in Phase 2.
      docId: s(env.GRIST_ROADMAP_DOC, "czYHYKgG9SHcm9CPwiKEq1"),
    },
    projector: {
      // Session J's projector serves on 127.0.0.1:7801 by default; set
      // PM_PROJECTOR_URL=off to disable the live registry/item/comment reads.
      baseUrl:
        env.PM_PROJECTOR_URL === "off" || env.PM_PROJECTOR_URL === "none"
          ? null
          : s(env.PM_PROJECTOR_URL, "http://127.0.0.1:7801"),
      apiToken: env.PM_PROJECTOR_API_TOKEN?.trim() || null,
    },
    pad: {
      baseUrl: s(env.PM_AGG_PAD_URL, "http://127.0.0.1:7777"),
    },
    readyForAgent: {
      baseUrl: s(env.PM_AGG_RFA_URL, "http://127.0.0.1:6056"),
    },
    publicOrigin: s(env.PM_AGG_PUBLIC_ORIGIN, "https://amd-6.raptor-pumpkinseed.ts.net").replace(/\/+$/, ""),
    alerts: {
      ackWindowMin: parseAggregatorCount(env.ALERT_ACK_WINDOW_MIN, "ALERT_ACK_WINDOW_MIN", "15"),
      tickMs: 60_000,
    },
    notifyRelay: {
      url: env.PM_AGG_NOTIFY_RELAY_URL?.trim() ? env.PM_AGG_NOTIFY_RELAY_URL.trim().replace(/\/+$/, "") : null,
      stateFile: s(
        env.PM_AGG_NOTIFY_RELAY_STATE_FILE,
        fromHome("PM_AGG_NOTIFY_RELAY_STATE_FILE", ...AGG_STATE, "notify-relay.json"),
      ),
    },
  };
}
