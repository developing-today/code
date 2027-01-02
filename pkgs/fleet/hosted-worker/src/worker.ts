// fleet-hosted — the hosted fleet front door (#12583; design
// doc/2026-11-22T14-28-45Z_design_fleet-tool-workers-edition §3.1).
//
// One Cloudflare Worker whose route modules (stamping, query, queue,
// ingestion, sync) share the auth/tenancy plumbing in src/auth.ts,
// src/jwt.ts and src/tenancy.ts. The skeleton (#12583) landed the
// plumbing with stub doors; the session registry (#12584), the
// stamping create path (#12585), the Metadata query surface
// (#12587), the queue front door (#12589), the ingestion
// receiver + sweeper (#12590), and the sync door (#12591) are
// real over the same plumbing — every component-C door is live.
// QUEUE_D1 wires durable metadata, backfill, session and queue stores
// (#15456, #14866); unbound fixtures are for local development only.

import type { AuthDeps } from "./auth.ts";
import { FixtureBackfillRunStore, type BackfillRunStore } from "./backfill.ts";
import { BindingBridgeSurface } from "./bridge.ts";
import { Blake3Hasher } from "../../../hosted-primitives/src/blake3.ts";
import { bytesToHex } from "../../../hosted-primitives/src/encoding.ts";
import {
  configFromEnv,
  type GitHubAppConfig,
  type GitHubCredentialPoolConfig,
  type HostedConfig,
  type HostedEnv,
} from "./config.ts";
import { AppRotationGitHubWriter, FixtureGitHubWriter } from "./github.ts";
import { LibSQLQueueStore, type SyncSqlDb } from "./libsql-queue-store.ts";
import { openHranaQueueStore } from "./libsql-hrana-queue-store.ts";
import { openD1QueueStore } from "./d1-queue-store.ts";
import { D1AinventorySourcesStore } from "./ainventory-sources.ts";
import { openD1BackfillRunStore, openD1MetadataStore } from "./d1-metadata-stores.ts";
import { openD1SessionRegistry } from "./d1-session-registry.ts";
import { r2KvBlobBucket } from "./kv-blobs.ts";
import { HttpKvPrimary, type KvPrimary } from "./kv-door.ts";
import { FixtureQueueStore, type QueueStore } from "./queue-store.ts";
import { StoreQueueRecordSource } from "./queue-records.ts";
import { dispatch } from "./router.ts";
import { openD1DecisionsStore } from "./d1-decisions-store.ts";
import { MemoryActionsExecStore, type ActionsExecStore } from "./actions-exec-store.ts";
import { openD1ActionsExecStore } from "./d1-actions-exec-store.ts";
import { openD1KvTenancyStore } from "./d1-kv-tenancy.ts";
import type { D1DatabaseLike } from "./d1-queue-store.ts";
import type { KvTenancyAuthority } from "./membership.ts";
import { FixtureDecisionsStore, type DecisionsStore } from "./decisions-door.ts";
import { runHostedFeedBuild } from "./feed-builder.ts";
import { runAtlasScheduler } from "./atlas-scheduler.ts";
import { FixtureFeedStore, KvFeedStore, type FeedStore } from "./feed-door.ts";
import { FixtureSecretsStore, KvSecretsStore, type SecretsStore } from "./secrets-door.ts";
import { httpDecisionEventsPublisher, httpDecisionEventsPushNotifier } from "./decision-events-publish.ts";
import { FixtureSessionRegistry, type SessionRegistry } from "./sessions.ts";
import { FixtureMetadataStore, type MetadataStore } from "./stamping.ts";
import { MembershipBackedTenancyDirectory } from "./tenancy.ts";
import { MemoryMcpAuditStore, openD1McpAuditStore, type McpAuditStore } from "./mcp-audit-store.ts";
import { HttpRehostClient } from "./rehost-client.ts";
import { D1HostsStore } from "./d1-hosts-store.ts";
import { MemoryHostsStore, type HostsStore } from "./hosts.ts";
import { D1FleetParityStore, MemoryFleetParityStore, type FleetParityStore } from "./fleet-parity-store.ts";
import { resolveHostTelemetryStore } from "./host-telemetry-store.ts";

// Session registry seam (#12584), behind the SessionRegistry
// interface in src/sessions.ts. With the QUEUE_D1 binding present,
// buildDeps resolves D1SessionRegistry (src/d1-session-registry.ts):
// the fleet_sessions table in that bound database, so records
// outlive the isolate. Without it, the Worker holds this one fixture
// instance at module scope — its state lives for the isolate's
// lifetime, the local / dev semantics.
const sessions = new FixtureSessionRegistry();
const memoryHostsStore = new MemoryHostsStore(true);
const memoryFleetParityStore = new MemoryFleetParityStore();

// Metadata store seam (#12585), behind the MetadataStore interface
// in src/stamping.ts. With the QUEUE_D1 binding present, buildDeps
// resolves D1MetadataStore (src/d1-metadata-stores.ts, #15456); this
// fixture is the unbound fallback.
const metadataStore = new FixtureMetadataStore();

// Backfill run store seam (#14312): the ingestion door's record of
// backfill runs, behind the BackfillRunStore interface in
// src/backfill.ts. With the QUEUE_D1 binding present, buildDeps
// resolves D1BackfillRunStore (#15456); this fixture is the unbound
// fallback.
const backfillRuns = new FixtureBackfillRunStore();

// Queue store seam (#12589): the queue door's backend, behind the
// QueueStore interface in src/queue-store.ts. The production home
// is the existing fleet-queue Turso DB (#6741) — the same backend
// the native broker serves — reached through LibSQLQueueStore (the
// same interface, no second queue, no schema fork); until it lands,
// one fixture store at module scope, with the isolate-lifetime
// semantics of the other seams. The #14866 move adds the D1 home:
// when the QUEUE_D1 binding is present, buildDeps resolves
// D1QueueStore over the same schema instead (see below).
const queueStore = new FixtureQueueStore();

// Secrets store seam (#17180), behind the SecretsStore interface
// in src/secrets-door.ts. With the SECRETS_KV binding present,
// buildDeps resolves KvSecretsStore over that namespace — the
// Cloudflare-side store the sync path keeps current; without it,
// the Worker holds this one fixture instance at module scope,
// with the isolate-lifetime semantics of the other seams.
const secretsStore = new FixtureSecretsStore();

// Decisions store seam (#18224), behind the DecisionsStore
// interface in src/decisions-door.ts. With the QUEUE_D1 binding
// present, buildDeps resolves D1DecisionsStore over that database
// (namespaced decisions_* tables — no new binding); without it,
// the Worker holds this one fixture instance at module scope,
// with the isolate-lifetime semantics of the other seams.
const decisionsStore = new FixtureDecisionsStore();

// Feed store seam (#18229), behind the FeedStore interface in
// src/feed-door.ts. With the FEED_KV binding present, buildDeps
// resolves KvFeedStore over that namespace — the Cloudflare-side
// home of the one published feed projection; without it, the
// Worker holds this one fixture instance at module scope, with
// the isolate-lifetime semantics of the other seams.
const feedStore = new FixtureFeedStore();

// Actions-exec store seam (#18230), behind the ActionsExecStore
// interface in src/actions-exec-store.ts. With the QUEUE_D1
// binding present, buildDeps resolves D1ActionsExecStore over
// that database (the actions_exec_* tables beside the queue's —
// no new binding); without it, the Worker holds this one
// in-memory fixture instance at module scope, with the
// isolate-lifetime semantics of the other seams.
const actionsExecStore = new MemoryActionsExecStore();

// MCP audit & idempotency store seam (#32235, F27): with QUEUE_D1
// bound, buildDeps resolves D1McpAuditStore (fleet_mcp_audit table);
// without it, this in-memory fallback stands in for local/dev use.
const mcpAuditStore = new MemoryMcpAuditStore();

// One D1 authority object per binding identity: buildDeps runs on every
// fetch, while the D1 store caches its lazy schema check per instance.
const kvTenancyStores = new WeakMap<D1DatabaseLike, KvTenancyAuthority>();

function kvTenancyAuthorityFor(db: D1DatabaseLike): KvTenancyAuthority {
  let store = kvTenancyStores.get(db);
  if (!store) {
    store = openD1KvTenancyStore(db);
    kvTenancyStores.set(db, store);
  }
  return store;
}

/** The file → connection opener the libSQL queue door needs: it
 *  turns QUEUE_LIBSQL_FILE into the store's SyncSqlDb (tests and
 *  local dev inject node:sqlite here — the Worker bundle itself
 *  never imports it, so it stays runtime-agnostic). */
export type QueueSqlOpener = (file: string) => SyncSqlDb;

/** The URL → store opener for the remote fleet-queue Turso DB
 *  (#14592): turns QUEUE_LIBSQL_URL (+ its token) into the Hrana
 *  queue store. The default is the real fetch transport; tests
 *  inject a scripted peer the same way the file opener injects. */
export type QueueHranaOpener = (url: string, authToken: string | null) => QueueStore;

/** Resolve the queue backend for one configuration: the Hrana
 *  store over the remote Turso DB when QUEUE_LIBSQL_URL is set
 *  (the production backend — it takes precedence), else the libSQL
 *  store over the opener's connection when QUEUE_LIBSQL_FILE is
 *  set and an opener is injected, else the given fallback (the
 *  module fixture by default — tests/local-dev semantics). */
export function queueStoreFor(
  config: Pick<HostedConfig, "queueLibsqlFile" | "queueLibsqlUrl" | "queueLibsqlAuthToken">,
  opener?: QueueSqlOpener,
  fallback?: QueueStore,
  hranaOpener: QueueHranaOpener = openHranaQueueStore,
): QueueStore {
  if (config.queueLibsqlUrl) {
    return hranaOpener(config.queueLibsqlUrl, config.queueLibsqlAuthToken);
  }
  if (config.queueLibsqlFile && opener) {
    return new LibSQLQueueStore(opener(config.queueLibsqlFile));
  }
  return fallback ?? queueStore;
}

// The queue record source (#12589 wires the seam #12585 left):
// stamps that cite a session now read the queue's own claim
// records through StoreQueueRecordSource; a session with no queue
// binding still stamps its queue fields null (not queue-originated).
const queueRecords = new StoreQueueRecordSource(queueStore, sessions);

/** Adapt a service binding to the (url, init) fetch shape the
 * decision-events publisher / push notifier accept (#18231): the
 * binding's fetch takes a Request. The URL's host is immaterial to
 * a binding call — the bound Worker's fetch handler routes on the
 * path — so the configured webhook URL passes through unchanged. */
function bindingFetch(binding: {
  fetch(request: Request): Promise<Response>;
}): (url: string, init?: RequestInit) => Promise<Response> {
  return (url, init) => binding.fetch(new Request(url, init));
}

/** Assemble the door deps for one invocation (fetch),
 * exactly as the Worker wires them in production. The optional
 * opener carries QUEUE_LIBSQL_FILE to a connection (local dev /
 * tests); without it the fixture store stands in. */
export function buildDeps(env: HostedEnv, opener?: QueueSqlOpener): AuthDeps {
  const baseConfig = configFromEnv(env);
  const kvTenancyAuthority = env.TENANCY_D1 ? kvTenancyAuthorityFor(env.TENANCY_D1) : undefined;
  const config =
    baseConfig.tenancy && kvTenancyAuthority
      ? {
          ...baseConfig,
          tenancy: new MembershipBackedTenancyDirectory(baseConfig.tenancy, kvTenancyAuthority),
        }
      : baseConfig;
  // Queue backend selection (#14866): a bound D1 database wins over
  // the Turso/libSQL backends \u2014 the binding's presence is the
  // operator's explicit Cloudflare-first choice. wrangler.toml binds
  // the deployed Worker to fleet-queue.
  const resolvedQueueStore = env.QUEUE_D1 ? openD1QueueStore(env.QUEUE_D1) : queueStoreFor(config, opener);
  // Session registry selection (#12584): the same bound D1
  // database holds the fleet_sessions table; absent the binding,
  // the module fixture stands in.
  const resolvedSessions: SessionRegistry = env.QUEUE_D1 ? openD1SessionRegistry(env.QUEUE_D1) : sessions;
  // The metadata and backfill run stores follow the same binding
  // (#15456): fleet_metadata and fleet_backfill_runs in that database.
  const resolvedMetadataStore: MetadataStore = env.QUEUE_D1 ? openD1MetadataStore(env.QUEUE_D1) : metadataStore;
  const resolvedBackfillRuns: BackfillRunStore = env.QUEUE_D1 ? openD1BackfillRunStore(env.QUEUE_D1) : backfillRuns;
  const resolvedQueueRecords =
    resolvedQueueStore === queueStore && resolvedSessions === sessions
      ? queueRecords
      : new StoreQueueRecordSource(resolvedQueueStore, resolvedSessions);
  // The hosted rotation point (#12585): with fleet App material
  // configured, GitHub writes go through the App installation-token
  // rotation; without it, the fixture writer stands in (local/dev
  // semantics; production requires real App configuration).
  const githubWriter = config.githubPool
    ? githubWriterForPool(config.githubPool)
    : config.github
      ? githubWriterFor(config.github)
      : new FixtureGitHubWriter();
  // The query door's read path (#12587), the queue door's
  // fallback-claim surface (#12589), the ingestion door's
  // write-back (#12590) and the sync door's project surface
  // (#12591) are the same object: both writer classes also
  // implement GitHubItemSource, GitHubCommentSurface,
  // GitHubBodyEditor and GitHubProjectSurface over the same
  // rotation / recorded state.
  // The bridge door's surface (#14373): the message bridge over its
  // service binding, presenting the PM credential — the same binding
  // and credential the console's edge Worker uses, so the PM service
  // API and the console share one send path. Absent the binding or
  // the credential, the door fails closed (503) per request.
  const bridge = config.bridge && env.BRIDGE ? new BindingBridgeSurface(env.BRIDGE, config.bridge.token) : undefined;
  // Secrets store selection (#17180): the bound KV namespace is
  // the Cloudflare-side store; absent the binding, the module
  // fixture stands in.
  const resolvedSecretsStore: SecretsStore = env.SECRETS_KV ? new KvSecretsStore(env.SECRETS_KV) : secretsStore;
  // Decisions store selection (#18224): the bound D1 database
  // holds the decisions_* tables; absent the binding, the module
  // fixture stands in.
  const resolvedDecisionsStore: DecisionsStore = env.QUEUE_D1 ? openD1DecisionsStore(env.QUEUE_D1) : decisionsStore;
  // Feed store selection (#18229): the bound KV namespace is the
  // Cloudflare-side store; absent the binding, the module
  // fixture stands in.
  const resolvedFeedStore: FeedStore = env.FEED_KV ? new KvFeedStore(env.FEED_KV) : feedStore;
  // Actions-exec store selection (#18230): the bound D1 database
  // holds the actions_exec_* tables; absent the binding, the
  // module fixture stands in.
  const resolvedActionsExecStore: ActionsExecStore = env.QUEUE_D1
    ? openD1ActionsExecStore(env.QUEUE_D1)
    : actionsExecStore;
  const resolvedMcpAuditStore: McpAuditStore = env.QUEUE_D1 ? openD1McpAuditStore(env.QUEUE_D1) : mcpAuditStore;
  const resolvedHostsStore: HostsStore = env.QUEUE_D1 ? new D1HostsStore(env.QUEUE_D1) : memoryHostsStore;
  const resolvedFleetParityStore: FleetParityStore = env.QUEUE_D1
    ? new D1FleetParityStore(env.QUEUE_D1)
    : memoryFleetParityStore;
  const resolvedHostTelemetryStore = resolveHostTelemetryStore(env);
  const rehostClient = new HttpRehostClient(config.rehostBaseUrl);
  const kvPrimary = kvPrimaryFor(config);
  const kvGroupPrimaries = kvGroupPrimariesFor(config);
  return {
    config,
    sessions: resolvedSessions,
    metadataStore: resolvedMetadataStore,
    githubWriter,
    githubItems: githubWriter,
    // #32398: the MCP GitHub surface is wired ONLY when real App
    // configuration is present. Wiring the fixture here let a
    // production deploy without GITHUB_APP_* secrets serve empty
    // lists labeled source:"github_live" (plus synthetic rate-limit
    // values) instead of failing closed; absent the config, the MCP
    // repo tools now answer 503 github_not_configured and enrollment
    // status reports the honest mirror/unavailable degradation. The
    // other doors keep the fixture fallback (local/dev semantics).
    ...(config.githubPool || config.github ? { githubMcp: githubWriter } : {}),
    rehostClient,
    mcpAuditStore: resolvedMcpAuditStore,
    hostsStore: resolvedHostsStore,
    fleetParityStore: resolvedFleetParityStore,
    hostTelemetryStore: resolvedHostTelemetryStore,
    ...(env.PM_MANAGED_AUTHORITY ? { pmManagedAuthority: env.PM_MANAGED_AUTHORITY } : {}),
    queueRecords: resolvedQueueRecords,
    queueStore: resolvedQueueStore,
    githubComments: githubWriter,
    githubEditor: githubWriter,
    githubProjects: githubWriter,
    backfillRunStore: resolvedBackfillRuns,
    ...(bridge ? { bridge } : {}),
    ...(kvPrimary ? { kvPrimary } : {}),
    ...(kvTenancyAuthority ? { kvTenancyAuthority } : {}),
    ...(kvGroupPrimaries.size > 0 ? { kvGroupPrimaries } : {}),
    ...(env.KV_BLOBS ? { kvBlobs: r2KvBlobBucket(env.KV_BLOBS) } : {}),
    ...(env.KV_BLOB_CAPABILITY_KEY ? { kvBlobCapabilityKey: env.KV_BLOB_CAPABILITY_KEY } : {}),
    secretsStore: resolvedSecretsStore,
    decisionsStore: resolvedDecisionsStore,
    feedStore: resolvedFeedStore,
    ...(env.FEED_KV ? { atlasSchedulerKv: env.FEED_KV } : {}),
    ...(env.FLEET_CONFIG_D1 ? { ainventorySources: new D1AinventorySourcesStore(env.FLEET_CONFIG_D1) } : {}),
    actionsExecStore: resolvedActionsExecStore,
    ...(env.ACTIONS_EXEC_JWKS_URL ? { actionsExecJwksUri: env.ACTIONS_EXEC_JWKS_URL } : {}),
    ...(env.ACTIONS_EXEC_APPLY_KEY ? { actionsExecApplyKey: env.ACTIONS_EXEC_APPLY_KEY } : {}),
    ...(env.ACTIONS_EXEC_ALERTS_URL && env.ACTIONS_EXEC_ALERTS_TOKEN
      ? { actionsExecAlerts: { url: env.ACTIONS_EXEC_ALERTS_URL, token: env.ACTIONS_EXEC_ALERTS_TOKEN } }
      : {}),
    // Decision-events publishing (#18231 item 2): wired only when
    // both the decision-events Worker webhook URL (a plain var) and
    // its shared secret (a Worker secret, resolved by name
    // `cloudflare.decision-events.webhook-secret` outside this repo)
    // are configured; absent either, the decisions door publishes
    // nothing, exactly its pre-slice posture. When the
    // DECISION_EVENTS service binding is present (the deployed
    // shape, declared in wrangler.toml), the calls go through it:
    // a Worker's public fetch to another Worker's workers.dev URL
    // in the same account is refused at the edge and never reaches
    // the target Worker, so over the public URL every door-raised
    // set records publish_failed instead.
    ...(env.DECISION_EVENTS_WEBHOOK_URL && env.DECISION_EVENTS_WEBHOOK_SECRET
      ? {
          decisionEvents: httpDecisionEventsPublisher({
            webhookUrl: env.DECISION_EVENTS_WEBHOOK_URL,
            webhookSecret: env.DECISION_EVENTS_WEBHOOK_SECRET,
            ...(env.DECISION_EVENTS ? { fetchFn: bindingFetch(env.DECISION_EVENTS) } : {}),
          }),
          decisionEventsPush: httpDecisionEventsPushNotifier({
            webhookUrl: env.DECISION_EVENTS_WEBHOOK_URL,
            webhookSecret: env.DECISION_EVENTS_WEBHOOK_SECRET,
            ...(env.DECISION_EVENTS ? { fetchFn: bindingFetch(env.DECISION_EVENTS) } : {}),
          }),
        }
      : {}),
  };
}

// The fleet-kv central primary (#13316): one client per configured
// URL for the isolate's lifetime, so the door's once-per-isolate
// schema migration (src/kv-door.ts) is not repeated per request.
const kvPrimaries = new Map<string, KvPrimary>();

/** The kv door's primary for one configuration, or undefined when no
 *  KV_LIBSQL_URL is set (the door then fails closed with 503). */
export function kvPrimaryFor(config: Pick<HostedConfig, "kvLibsqlUrl" | "kvLibsqlAuthToken">): KvPrimary | undefined {
  if (!config.kvLibsqlUrl) return undefined;
  const key = JSON.stringify([config.kvLibsqlUrl, config.kvLibsqlAuthToken]);
  let primary = kvPrimaries.get(key);
  if (!primary) {
    primary = new HttpKvPrimary(config.kvLibsqlUrl, config.kvLibsqlAuthToken);
    kvPrimaries.set(key, primary);
  }
  return primary;
}

const kvGroupPrimariesCache = new Map<string, KvPrimary>();

/** The kv group door's primaries (#13316): one cached client per
 * configured group database, keyed by database name. Empty when no
 * group database is configured — the group door then fails closed
 * with 503 group_db_unprovisioned. */
export function kvGroupPrimariesFor(config: Pick<HostedConfig, "kvGroupLibsql">): Map<string, KvPrimary> {
  const primaries = new Map<string, KvPrimary>();
  for (const [name, group] of Object.entries(config.kvGroupLibsql)) {
    const key = JSON.stringify([name, group.url, group.authToken]);
    let primary = kvGroupPrimariesCache.get(key);
    if (!primary) {
      primary = new HttpKvPrimary(group.url, group.authToken);
      kvGroupPrimariesCache.set(key, primary);
    }
    primaries.set(name, primary);
  }
  return primaries;
}

const GITHUB_WRITER_CACHE_MAX = 16;
const githubWritersByFetch = new WeakMap<typeof globalThis.fetch, Map<string, AppRotationGitHubWriter>>();

function githubWriterFingerprint(config: GitHubAppConfig): string {
  const hasher = new Blake3Hasher();
  hasher.update(new TextEncoder().encode(JSON.stringify([config.appId, config.installationIds])));
  hasher.update(new Uint8Array([0]));
  hasher.update(config.privateKeyPkcs8);
  return bytesToHex(hasher.finalize());
}

function githubWriterPoolFingerprint(pool: GitHubCredentialPoolConfig): string {
  const enc = new TextEncoder();
  const hasher = new Blake3Hasher();
  hasher.update(enc.encode("pool-v1:"));
  hasher.update(enc.encode(JSON.stringify(pool.order)));
  hasher.update(new Uint8Array([0]));
  for (const app of pool.apps) {
    hasher.update(enc.encode(JSON.stringify([app.slug, app.appId, app.installationIds])));
    hasher.update(new Uint8Array([0]));
    hasher.update(app.privateKeyPkcs8);
    hasher.update(new Uint8Array([0]));
  }
  if (pool.personal) {
    hasher.update(enc.encode(`personal:${pool.personal.actor}`));
    hasher.update(new Uint8Array([0]));
    hasher.update(enc.encode(pool.personal.token));
    hasher.update(new Uint8Array([0]));
  }
  return bytesToHex(hasher.finalize());
}

function getOrCreateCachedWriter(key: string, create: () => AppRotationGitHubWriter): AppRotationGitHubWriter {
  const fetchImpl = globalThis.fetch;
  let byConfig = githubWritersByFetch.get(fetchImpl);
  if (!byConfig) {
    byConfig = new Map();
    githubWritersByFetch.set(fetchImpl, byConfig);
  }
  const existing = byConfig.get(key);
  if (existing) return existing;
  if (byConfig.size >= GITHUB_WRITER_CACHE_MAX) {
    const oldest = byConfig.keys().next().value;
    if (oldest !== undefined) byConfig.delete(oldest);
  }
  const writer = create();
  byConfig.set(key, writer);
  return writer;
}

/** The isolate-scoped GitHub App rotation writer (#32235): reuses cached
 *  installation access tokens, cooldowns, WebCrypto key imports, and ETag
 *  caches across requests for the same App configuration and fetch identity.
 *  The outer WeakMap isolates tests that swap globalThis.fetch without leaking
 *  state across cases; the inner key is a BLAKE3 fingerprint so raw private
 *  key bytes are never stored as map keys or logged. */
export function githubWriterFor(config: GitHubAppConfig): AppRotationGitHubWriter {
  return getOrCreateCachedWriter(githubWriterFingerprint(config), () => new AppRotationGitHubWriter(config));
}

/** Isolate-scoped multi-credential GitHub pool writer (#32361): fingerprints
 *  all configured App legs and the optional personal-last leg with BLAKE3 so
 *  no key material or token value is ever stored as a map key or logged. */
export function githubWriterForPool(pool: GitHubCredentialPoolConfig): AppRotationGitHubWriter {
  return getOrCreateCachedWriter(githubWriterPoolFingerprint(pool), () => new AppRotationGitHubWriter(pool));
}

/** The cron trigger's controller and execution-context shapes,
 * narrowed locally like the binding surfaces in src/config.ts —
 * this package compiles without the Workers types package, and
 * the scheduled handler needs only these two members. */
export interface ScheduledControllerLike {
  readonly cron: string;
  readonly scheduledTime: number;
}

export interface ExecutionContextLike {
  waitUntil(promise: Promise<unknown>): void;
}

export default {
  async fetch(req: Request, env: HostedEnv): Promise<Response> {
    return dispatch(req, buildDeps(env));
  },

  // The scheduled handler is the hosted feed builder (#20764):
  // on the cron trigger (wrangler.toml, every 5 minutes) it
  // regenerates the fleet feed's consumer projection from the
  // decisions door's D1 store into the feed door's KV store
  // (src/feed-builder.ts), so the feed's hosted-owned sections
  // stay fresh with the laptop aggregator down. It runs only in
  // the production binding shape (QUEUE_D1 + FEED_KV present);
  // any other shape logs a skip — a local/dev isolate must never
  // publish fixture state as the fleet feed. A failed build logs
  // and leaves the stored projection untouched: readers label
  // staleness from generatedAt, never a silent gap.
  //
  // This is not the retired ingestion sweep (C2-S4, #17079;
  // design D8 — inert: INGESTION_REPOS was never populated in
  // production and the sweep route was not adopted on a timer).
  // That sweeper survives as the on-demand door,
  // POST /v1/ingestion/sweep; it stays off the timer.
  async scheduled(_controller: ScheduledControllerLike, env: HostedEnv, ctx: ExecutionContextLike): Promise<void> {
    if (!env.QUEUE_D1 || !env.FEED_KV) {
      console.log("feed-builder: skipped (production bindings QUEUE_D1 + FEED_KV not both present)");
      return;
    }
    const deps = buildDeps(env);
    // Atlas loop scheduler (#37326/#37340): GitHub schedule events
    // shed repo-wide (0 schedule-event runs ever for any atlas
    // loop), so this Cloudflare cron is the loops' primary trigger
    // — it read-back-checks each loop and dispatches workflow_dispatch
    // only when due (src/atlas-scheduler.ts). Wired only with real
    // GitHub App configuration (deps.githubMcp, the #32398 rule):
    // the fixture writer must never "dispatch" in production.
    // ATLAS_SCHEDULER_ENABLED="0" is the kill switch.
    if (env.ATLAS_SCHEDULER_ENABLED !== "0") {
      if (deps.githubMcp) {
        const github = deps.githubMcp;
        const kv = env.FEED_KV;
        ctx.waitUntil(
          runAtlasScheduler(github, kv)
            .then((report) => {
              console.log(
                `atlas-scheduler: checked ${report.loops.length} loops, dispatched ${report.dispatched}, skipped ${report.skipped}, errors ${report.errors}` +
                  report.loops
                    .filter((l) => l.outcome.startsWith("dispatched") || l.outcome === "error")
                    .map((l) => ` ${l.loop}=${l.outcome}${l.lastDispatchRunId ? ` run=${l.lastDispatchRunId}` : ""}`)
                    .join(""),
              );
            })
            .catch((err: unknown) => {
              console.error(
                `atlas-scheduler: tick failed (${err instanceof Error ? err.message : String(err)})`,
              );
            }),
        );
      } else {
        console.log("atlas-scheduler: skipped (no GitHub App configuration; refusing fixture dispatch)");
      }
    }
    ctx.waitUntil(
      runHostedFeedBuild(deps)
        .then((build) => {
          console.log(
            `feed-builder: published projection generated ${build.generatedAt} (${build.decisionResolutions} resolutions: ${build.doorResolutions} door + ${build.carriedResolutions} carried; ${build.answers} answers carried; ${build.doorSets} door sets)`,
          );
        })
        .catch((err: unknown) => {
          console.error(
            `feed-builder: build failed (${err instanceof Error ? err.message : String(err)}); stored projection untouched`,
          );
        }),
    );
  },
};
