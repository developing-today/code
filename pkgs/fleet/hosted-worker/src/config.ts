// Environment configuration for fleet-hosted (#12583).
//
// Everything the auth layer needs is configuration, because its two
// upstreams are other components' deliverables: the #9077 relying-party
// provider (issuer / JWKS) and component E's tenancy plane (here, the
// fixture seam in tenancy.ts). Missing configuration never fails open:
// it makes authConfigured false, protected routes refuse with 503, and
// health reports the gap as booleans (never values).
//
// The stamp signing material (#12586) follows the same rule: keys are
// configuration referenced by name, parsed and length-checked here,
// held as bytes, and never logged or reported. Malformed material is a
// configuration failure — that piece parses to null and the stamp path
// fails closed (see stamp-sig.ts), exactly like a malformed tenancy
// fixture. The fleet App material for the hosted GitHub rotation
// (#12585) parses the same way: malformed → null → the fixture writer
// stands in locally and no real GitHub write is attempted with bad
// material.

import type { RpValidationConfig } from "./jwt.ts";
import { base64UrlToBytes } from "../../../hosted-primitives/src/encoding.ts";
import { CompositeTenancyDirectory, parseTenancyFixture, type TenancyDirectory } from "./tenancy.ts";
import type { D1DatabaseLike } from "./d1-queue-store.ts";
import type { FeedKvNamespaceLike } from "./feed-door.ts";
import type { KvNamespaceLike } from "./secrets-door.ts";
import type { R2BucketLike } from "./kv-blobs.ts";

export const HOSTED_VERSION = "0.1.0";
export const SERVICE_NAME = "fleet-hosted";
export const DEFAULT_AUDIENCE = "fleet-hosted";

export interface McpxClientHostConfig {
  allowAsHost: boolean;
  expectedCapabilities: string[];
  disallowExtraCapabilities: boolean;
  autoPools: string[];
}

export type AuthenticateHostClientResult =
  | { ok: true; client_id: string; host_config: McpxClientHostConfig }
  | { ok: false; reason: "unavailable" | "invalid_client" | "host_not_allowed" };

export interface PmManagedAuthorityBinding {
  authenticateHostClient(clientId: unknown, secret: unknown): Promise<AuthenticateHostClientResult>;
}

export interface HostedEnv {
  /** Deployed commit (#15793): stamped per deploy as the VERSION
   * var by cf-worker-versions-release.yml (`--var VERSION:<sha>` on
   * the versions upload). A plain commit SHA, not a secret; the
   * /version route reports it so the edge probe can name the commit
   * this Worker was deployed from. Absent -> /version answers
   * "unknown", never a guessed value. */
  VERSION?: string;
  /** Atlas loop scheduler kill switch (#37326/#37340): the
   * fleet-hosted cron dispatches due atlas workflows because
   * GitHub schedule events shed repo-wide. Plain var, not a
   * secret; absent or anything but "0" leaves it enabled in the
   * production binding shape. */
  ATLAS_SCHEDULER_ENABLED?: string;
  RP_ISSUER?: string;
  RP_AUDIENCE?: string;
  RP_JWKS_URI?: string;
  /** Decision-events publishing (#18231 item 2): the decision-events
   * Worker's webhook URL (its /events endpoint or base URL — a plain
   * var, not a secret) and the shared webhook secret. The secret is
   * resolved BY NAME (`cloudflare.decision-events.webhook-secret`)
   * and installed as a Worker secret at deploy time; it never lives
   * in this repo and is never logged. Both must be present for the
   * decisions door to publish definitions; absent either, it
   * publishes nothing. The same pair also wires the set.created
   * push notifier (#18231 item 3), which POSTs to the webhook URL
   * as-is. */
  DECISION_EVENTS_WEBHOOK_URL?: string;
  DECISION_EVENTS_WEBHOOK_SECRET?: string;
  TENANCY_FIXTURE_JSON?: string;
  /** Additive tenancy records (#17074): the same fixture shape as
   * TENANCY_FIXTURE_JSON, consulted after it (the primary wins on a
   * key collision). A secret, set per issuance, so a per-caller
   * service token is recorded — and later revoked — without
   * rewriting the primary fixture, whose contents are not readable
   * back from the Worker. Never logged; health reports booleans. */
  TENANCY_EXTRA_JSON?: string;
  /** Second additive tenancy source (#17141): the same fixture
   * shape, consulted after TENANCY_EXTRA_JSON (earlier sources win
   * on a key collision). It exists because the first extra source's
   * full contents are not recoverable — it carries records issued
   * by earlier slices, not all of whose hash records were preserved
   * — so a later issuance must never rewrite it blind. Records
   * issued from #17141 on are recorded here instead, and revoking
   * one touches only this source. A secret, set per issuance;
   * never logged; health reports booleans. */
  TENANCY_EXTRA_2_JSON?: string;
  /** Third additive tenancy source (#18224): the same fixture
   * shape, consulted after TENANCY_EXTRA_2_JSON (earlier sources
   * win on a key collision). It exists for the same reason as the
   * second: the earlier extra sources' full contents are not
   * recoverable, so a new issuance must never rewrite them blind.
   * Records issued from #18224 on are recorded here instead, and
   * revoking one touches only this source. A secret, set per
   * issuance; never logged; health reports booleans. */
  TENANCY_EXTRA_3_JSON?: string;
  /** Fourth additive tenancy source (#18229): the same fixture
   * shape, consulted after TENANCY_EXTRA_3_JSON (earlier sources
   * win on a key collision). It exists for the same reason as
   * the second and third: the earlier extra sources' full
   * contents are not recoverable, so a new issuance must never
   * rewrite them blind. Records issued from #18229 on are
   * recorded here instead, and revoking one touches only this
   * source. A secret, set per issuance; never logged; health
   * reports booleans. */
  TENANCY_EXTRA_4_JSON?: string;
  /** Fifth additive tenancy source (#28775): the same fixture
   * shape, consulted after TENANCY_EXTRA_4_JSON (earlier sources
   * win on a key collision). It exists for the same reason as the
   * second through fourth: the earlier extra sources' full
   * contents are not recoverable, so a new issuance must never
   * rewrite them blind. Records issued from #28775 on are
   * recorded here instead, and revoking one touches only this
   * source. A secret, set per issuance; never logged; health
   * reports booleans. */
  TENANCY_EXTRA_5_JSON?: string;
  /** Sixth additive tenancy source (#14951): the same fixture
   * shape, consulted after TENANCY_EXTRA_5_JSON (earlier sources
   * win on a key collision). Earlier extra sources are not
   * readable back from the Worker and must never be rewritten
   * blind; CF-11 bridge-door service token records live here. */
  TENANCY_EXTRA_6_JSON?: string;
  /** Seventh additive tenancy source (#32235): the same fixture
   * shape, consulted after TENANCY_EXTRA_6_JSON (earlier sources win
   * on a key collision). It exists for the same reason as the second
   * through sixth: the earlier extra sources' full contents are not
   * recoverable, so a new issuance must never rewrite them blind.
   * The mcpx-broker service token record for the typed fleet.* MCP
   * tools door (label `mcpx-broker`, route `mcp-tools`) lives here.
   * A secret, set per issuance; never logged; health reports
   * booleans. */
  TENANCY_EXTRA_7_JSON?: string;
  /** Eighth additive tenancy source (#35795 / P0-1): the same fixture
   * shape, consulted after TENANCY_EXTRA_7_JSON (earlier sources win
   * on a key collision). Earlier extra sources are not readable back
   * from the Worker and must never be rewritten blind; the
   * pm-service-hosts service token record scoped to `hosts` and
   * `fleet` doors lives here. A secret, set per issuance; never
   * logged; health reports booleans. */
  TENANCY_EXTRA_8_JSON?: string;
  /** Stamp signing key (#12586): base64url PKCS#8 Ed25519 private key.
   * A secret, referenced by name only; never logged. */
  STAMP_SIGNING_KEY_PKCS8?: string;
  /** Key id the signing key mints stamps under ([A-Za-z0-9_-]+). */
  STAMP_SIGNING_KEY_ID?: string;
  /** Stamp verifier keys (#12586): JSON object mapping key id to a
   * base64url raw Ed25519 public key. Several ids = the rotation
   * window; both editions' authorities appear here side by side. */
  STAMP_VERIFY_KEYS_JSON?: string;
  /** Fleet App id (#12585): the hosted rotation point's App. */
  GITHUB_APP_ID?: string;
  /** Fleet App private key (#12585): base64url PKCS#8 RSA key. A
   * secret, referenced by name only; never logged. (GitHub issues
   * the key as a PEM download; provisioning converts it to PKCS#8 —
   * the only RSA form WebCrypto imports.) */
  GITHUB_APP_PRIVATE_KEY_PKCS8?: string;
  /** Fleet App installation ids (#12585), comma-separated, in
   * rotation order: rate-limit / permission refusals fail over to
   * the next installation (the native #8887 rule). */
  GITHUB_APP_INSTALLATION_IDS?: string;
  /** Secondary App: devtoday (`developing.today`, #32361). Optional;
   * malformed material drops only this leg and never logs values. */
  GITHUB_APP_DEVTODAY_ID?: string;
  GITHUB_APP_DEVTODAY_PRIVATE_KEY_PKCS8?: string;
  GITHUB_APP_DEVTODAY_INSTALLATION_IDS?: string;
  /** Tertiary App: backup (`developing-today-backup`, #32361). Optional;
   * malformed material drops only this leg and never logs values. */
  GITHUB_APP_BACKUP_ID?: string;
  GITHUB_APP_BACKUP_PRIVATE_KEY_PKCS8?: string;
  GITHUB_APP_BACKUP_INSTALLATION_IDS?: string;
  /** Personal-last fallback token (#13310, #32361). Strictly final fallback
   * after App legs; never logged or exported. */
  GITHUB_PERSONAL_TOKEN?: string;
  /** Optional gh CLI hosts.yml carrying `oauth_token:` (and optional `user:`)
   * for the personal-last fallback leg (#13310, #32361). Never logged. */
  GITHUB_PERSONAL_HOSTS_YML?: string;
  /** Optional comma-separated credential pool order override (default:
   * `fleet,devtoday,backup,personal`). */
  GITHUB_POOL_ORDER?: string;
  /** GitHub webhook secret (#12590): the shared secret GitHub signs
   * deliveries with (X-Hub-Signature-256, HMAC-SHA256). A secret,
   * referenced by name only; never logged. Absent → the webhook
   * receiver fails closed (503), like unconfigured auth. */
  GITHUB_WEBHOOK_SECRET?: string;
  /** Ingestion scope (#12590): the repos the sweeper re-scans,
   * comma-separated owner/name — "in-scope repos" in #9060 §16's
   * terms (all repos the fleet works in). The sweep route may
   * name repos per request instead; this is the standing scope
   * a scope-less sweep call falls back to. */
  INGESTION_REPOS?: string;
  /** Metadata DB id (#12592): the one database a direct-read token
   * may be bound to. A plain identifier, not a secret. */
  METADATA_DB_ID?: string;
  /** Queue DB id (#12592): named in configuration so the direct-read
   * scope can refuse it by name — direct access to the queue DB is
   * forbidden (design §3.3 rule 2). A plain identifier. */
  QUEUE_DB_ID?: string;
  /** Direct-read mint signing key (#12592): base64url PKCS#8 Ed25519
   * private key. A secret, referenced by name only; never logged. */
  DIRECT_READ_SIGNING_KEY_PKCS8?: string;
  /** Key id the direct-read mint signs under ([A-Za-z0-9_-]+). */
  DIRECT_READ_SIGNING_KEY_ID?: string;
  /** Direct-read verifier keys (#12592): JSON object mapping key id
   * to a base64url raw Ed25519 public key. */
  DIRECT_READ_VERIFY_KEYS_JSON?: string;
  /** Direct-read TTL cap in seconds (#12592): a token's requested
   * lifetime may not exceed it. Defaults to 3600 when unset. */
  DIRECT_READ_MAX_TTL_SECONDS?: string;
  /** Queue libSQL file (#12589 follow-on): path of the file-backed
   * local libSQL DB holding the shared fleet-queue schema (#6741).
   * Empty/unset → the fixture store (tests/local-dev default). A
   * remote Turso DB is QUEUE_LIBSQL_URL below, not a second schema. */
  QUEUE_LIBSQL_FILE?: string;
  /** The remote fleet-queue Turso DB (#14592): the queue verbs run
   *  against it through the Hrana opener — the production backend,
   *  the live DB the native broker serves (#6741). A libsql:// or
   *  https:// URL (wrangler [vars]); takes precedence over
   *  QUEUE_LIBSQL_FILE when both are set. */
  QUEUE_LIBSQL_URL?: string;
  /** The Turso auth token for QUEUE_LIBSQL_URL (a secret binding,
   *  never committed). Unset for unauthenticated local endpoints. */
  QUEUE_LIBSQL_AUTH_TOKEN?: string;
  /** The fleet-kv central primary (#13316): the shared Turso DB the
   *  kv door forwards catalogued statements to over Hrana. A
   *  libsql:// or https:// URL (wrangler [vars]); unset → the kv
   *  door fails closed (503). */
  KV_LIBSQL_URL?: string;
  /** The Turso auth token for KV_LIBSQL_URL (a secret binding,
   *  never committed). Held by the Worker only: kv callers present
   *  their own RP/agent JWT or kv-scoped service token, never this
   *  data-plane credential. */
  KV_LIBSQL_AUTH_TOKEN?: string;
  /** Granted fleet-kv group databases (#13316): a JSON object mapping
   *  database name → libsql:// or https:// URL (wrangler [vars]). The
   *  group door forwards a pipeline to a named database only when a
   *  kv_grants row on the shared primary authorizes it. Unset or
   *  malformed → no group databases; the group door fails closed
   *  (503 group_db_unprovisioned). */
  KV_GROUP_LIBSQL_URLS?: string;
  /** Auth tokens for KV_GROUP_LIBSQL_URLS (secret bindings, never
   *  committed): a JSON object mapping database name → Turso auth
   *  token. A database with no entry is reached without a token
   *  (unauthenticated local endpoints). Held by the Worker only. */
  KV_GROUP_LIBSQL_AUTH_TOKENS?: string;
  /** The fleet-queue D1 database, by binding (#14866): the queue
   *  verbs run against it through D1QueueStore when the binding is
   *  present \u2014 the Cloudflare-first data plane. A binding, not a
   *  value: present when the deployed shape carries it
   *  (wrangler.toml declares it); its presence is the selection
   *  signal, and it takes precedence over the Turso/libSQL queue
   *  backends in buildDeps. Absent \u2192 those backends, unchanged. */
  QUEUE_D1?: D1DatabaseLike;
  /** Optional external HTTP telemetry DB (never D1/R2). */
  TELEMETRY_SUPABASE_URL?: string;
  TELEMETRY_SUPABASE_SERVICE_KEY?: string;
  TELEMETRY_TURSO_URL?: string;
  TELEMETRY_TURSO_TOKEN?: string;
  TELEMETRY_NEON_HTTP_URL?: string;
  TELEMETRY_NEON_AUTH?: string;
  /** Dedicated authoritative membership/namespace-owner database
   * (#19904), separate from fleet-config, queue, and KV storage. */
  TENANCY_D1?: D1DatabaseLike;
  /** The authoritative fleet-config D1 containing ainventory_sources. */
  FLEET_CONFIG_D1?: D1DatabaseLike;
  /** Actions-exec door configuration (#18230): all optional, each
   *  absence degrading exactly as documented in
   *  src/actions-exec.ts. The JWKS endpoint override is a plain
   *  var (absent → GitHub's production JWKS). The apply key is a
   *  Worker secret — the value of the by-name secret
   *  pm-aggregator.actions-exec-apply-key, installed at deployment
   *  (wrangler versions secret put); absent → signed decides
   *  refuse as unavailable. The alerts intake pair (plain URL var
   *  + Worker secret holding the by-name
   *  pm-aggregator.alerts-intake-token) wires the extension-alert
   *  raise; absent either → no raise. Values are never logged. */
  ACTIONS_EXEC_JWKS_URL?: string;
  ACTIONS_EXEC_APPLY_KEY?: string;
  ACTIONS_EXEC_ALERTS_URL?: string;
  ACTIONS_EXEC_ALERTS_TOKEN?: string;
  /** The kv blob bucket (#13318): an R2 binding for the blob upload
   * door. Absent → that door fails closed (503). */
  KV_BLOBS?: R2BucketLike;
  /** The kv blob read-capability key (#13318): a secret, set by name
   * at deployment, never in wrangler.toml. Absent → the read routes
   * fail closed (503). */
  KV_BLOB_CAPABILITY_KEY?: string;
  /** The message bridge, by service binding (#14373): the bridge
   * door calls it with the PM credential below. A binding, not a
   * value: present when the deployed shape carries it (wrangler.toml
   * declares it; local dev and tests inject their own or none). */
  BRIDGE?: { fetch(request: Request): Promise<Response> };
  /** The decision-events Worker, by service binding (#18231): the
   * decisions door's publishing leg (definitions + the set.created
   * push) reaches it through this binding when the deployed shape
   * carries it — a Worker's public fetch to another Worker's
   * workers.dev URL in the same account is refused at the edge and
   * never reaches the target Worker, so the public webhook URL
   * alone cannot carry the door's publishes. A binding, not a
   * value: wrangler.toml declares it; local dev and tests inject
   * their own or none (and fall back to public fetch). */
  DECISION_EVENTS?: { fetch(request: Request): Promise<Response> };
  /** PM-service private authority RPC binding (P1-4): authenticates host
   * client credentials (client_id + client_secret) and returns authoritative
   * hostConfig (allowAsHost, expectedCapabilities, disallowExtraCapabilities,
   * autoPools). */
  PM_MANAGED_AUTHORITY?: PmManagedAuthorityBinding;
  /** MCPX Worker service binding (McpxBootstrapEntrypoint). */
  MCPX?: { fetch(request: Request): Promise<Response> };
  /** The secrets door's Cloudflare-side store (#17180): a KV
   * namespace binding holding the by-name secret entries the sync
   * path keeps current from the vaults. A binding, not a value:
   * present when the deployed shape carries it (wrangler.toml
   * declares it in the deployment slice); its presence selects
   * KvSecretsStore in buildDeps, absent it the fixture store
   * stands in (local/dev semantics). Entry values are never
   * logged or reported; health and capabilities name no entry. */
  SECRETS_KV?: KvNamespaceLike;
  /** The feed door's Cloudflare-side store (#18229): a KV
   * namespace binding holding the one published fleet-feed
   * projection the collector keeps current. A binding, not a
   * value: present when the deployed shape carries it
   * (wrangler.toml declares it in the deployment slice); its
   * presence selects KvFeedStore in buildDeps, absent it the
   * fixture store stands in (local/dev semantics). Health and
   * capabilities name no stored content. */
  FEED_KV?: FeedKvNamespaceLike;
  /** The PM stack's bridge credential (#14373): minted on the bridge
   * for service:pm-stack, held as a Worker secret. A secret,
   * referenced by name only; never logged. Absent or short → the
   * bridge door fails closed (503). */
  BRIDGE_PM_TOKEN?: string;
  /** Optional fleet-scoped or inbox-scoped bridge credential for agent
   * hello/inbox/ack/claim parity endpoints. Never logged. */
  BRIDGE_FLEET_TOKEN?: string;
  /** Optional note-identity Bearer token for POST /notes/send & GET /notes/inbox
   * parity endpoints. Never logged. */
  BRIDGE_NOTES_TOKEN?: string;
  /** Base URL for #32234 git.security.cab replica freshness API (IC-1).
   * Defaults to https://git.security.cab when unset. */
  REHOST_BASE_URL?: string;
  /** Optional comma-separated owner/name repo ceiling for typed fleet.*
   * MCP tools (#32235). When set, no caller may access repos outside it. */
  MCP_ALLOWED_REPOS?: string;
  /** Optional JSON map of service token label -> { scopes, repos, capabilities }
   * ceiling for typed fleet.* MCP tools (#32235). */
  MCP_SERVICE_POLICIES_JSON?: string;
}

/** Stamp signing key material: the parsed key, bytes only. */
export interface StampSigningMaterial {
  keyId: string;
  pkcs8: Uint8Array;
}

export interface StampConfig {
  /** Signing material, or null when no (valid) signing key is set. */
  signing: StampSigningMaterial | null;
  /** Verifier public keys by key id (raw Ed25519 bytes), or null when
   * no (valid) verifier set is configured. */
  verifyKeys: ReadonlyMap<string, Uint8Array> | null;
}

/** Direct-read configuration for the direct-Turso Metadata read path
 * (#12592; design §3.3): the two DB ids the scope distinguishes, the
 * mint's signing material, the verifier keys, and the TTL cap. Null
 * as a whole when any piece is missing or malformed — minting then
 * fails closed and inspection refuses everything. */
export interface DirectReadConfig {
  metadataDbId: string;
  queueDbId: string;
  signing: StampSigningMaterial;
  verifyKeys: ReadonlyMap<string, Uint8Array>;
  maxTtlSeconds: number;
}

/** Fleet App configuration for the hosted rotation point (#12585):
 * the parsed App id, private-key bytes, and installation ids in
 * rotation order. */
export interface GitHubAppConfig {
  appId: string;
  privateKeyPkcs8: Uint8Array;
  installationIds: number[];
}

export type GitHubAppSlug = "fleet" | "devtoday" | "backup";
export type GitHubCredentialSlot = GitHubAppSlug | "personal";

export const DEFAULT_GITHUB_POOL_ORDER: readonly GitHubCredentialSlot[] = ["fleet", "devtoday", "backup", "personal"];

export interface GitHubAppLegConfig extends GitHubAppConfig {
  slug: GitHubAppSlug;
}

export interface GitHubPersonalLegConfig {
  token: string;
  actor: string;
}

export interface GitHubCredentialPoolConfig {
  order: GitHubCredentialSlot[];
  apps: GitHubAppLegConfig[];
  personal: GitHubPersonalLegConfig | null;
}

export interface HostedConfig {
  version: string;
  /** The deployed commit parsed from the VERSION var (#15793), or
   * null when unstamped — /version then answers "unknown". Distinct
   * from `version` above, which is the package's own version. */
  deployedCommit: string | null;
  /** RP validation config, or null when no issuer is configured. */
  rp: RpValidationConfig | null;
  /** Tenancy directory, or null when none is configured/readable. */
  tenancy: TenancyDirectory | null;
  /** True only when every auth input is present and parsed. Note
   * (#14978): authenticate() no longer requires this as a whole —
   * service-token callers need only the tenancy directory; this flag
   * stays the "full auth (RP + tenancy)" summary for reporting. */
  authConfigured: boolean;
  /** True when a tenancy directory is configured: service-token
   * callers can authenticate (#14978 / CF-2b) even before an RP
   * issuer exists. */
  serviceAuthConfigured: boolean;
  /** Stamp signature key material (#12586), independent of auth. */
  stamp: StampConfig;
  /** Fleet App rotation configuration (#12585), or null when no
   * (valid) App material is set — the Worker then wires the fixture
   * GitHub writer (local/dev semantics, src/github.ts). */
  github: GitHubAppConfig | null;
  /** Multi-App + personal-last GitHub credential pool (#32361), or null
   * when no valid credential leg is configured. */
  githubPool: GitHubCredentialPoolConfig | null;
  /** GitHub webhook secret (#12590), or null when unset/empty —
   * the ingestion receiver then fails closed (503). */
  webhookSecret: string | null;
  /** The sweeper's standing repo scope (#12590), parsed from
   * INGESTION_REPOS: owner/name entries only, in listed order.
   * Empty when unconfigured — a scope-less sweep call then
   * fails closed and the sweep route must be given repos. */
  ingestionRepos: string[];
  /** Direct-Turso read-path configuration (#12592), or null when no
   * (valid) DB ids / mint material are set. Independent of auth,
   * like the stamp material. */
  directRead: DirectReadConfig | null;
  /** File-backed queue DB path (#12589 follow-on task 23569), or
   * null when unset — the Worker then wires the fixture store
   * (local/dev semantics). Named in configuration so the choice is
   * explicit; the opener that turns the path into a connection is
   * injected at the worker seam (tests inject node:sqlite — the
   * Worker bundle itself stays runtime-agnostic). */
  queueLibsqlFile: string | null;
  /** The remote fleet-queue Turso DB the queue verbs run against
   *  through the Hrana opener (#14592) — the production backend.
   *  Null → the file backend above, or the fixture. */
  queueLibsqlUrl: string | null;
  /** The auth token for queueLibsqlUrl (secret, never a [vars]
   *  value); null for unauthenticated endpoints. */
  queueLibsqlAuthToken: string | null;
  /** The fleet-kv central primary (#13316), or null when unset —
   *  the kv door then fails closed (503). */
  kvLibsqlUrl: string | null;
  /** The auth token for kvLibsqlUrl (secret); null for an
   *  unauthenticated local endpoint. */
  kvLibsqlAuthToken: string | null;
  /** Granted group databases (#13316) by database name, parsed from
   *  KV_GROUP_LIBSQL_URLS / KV_GROUP_LIBSQL_AUTH_TOKENS; empty when
   *  unset or malformed — the group door then fails closed (503). */
  kvGroupLibsql: Record<string, { url: string; authToken: string | null }>;
  /** The PM bridge credential (#14373), or null when unset or too
   * short to be one — the bridge door then fails closed (503). The
   * value is held only to be presented to the bridge; it is never
   * logged or reported. Independent of auth, like the webhook
   * secret. */
  bridge: { token: string; fleetToken?: string; notesToken?: string } | null;
  /** True when the QUEUE_D1 binding is present (#16096, #15456,
   * #14866): buildDeps then resolves D1MetadataStore (and the D1
   * queue/session/backfill stores) instead of the module-scope
   * fixtures. A boolean, never the binding itself — the health
   * door reports it so the live readback gate can check one
   * public flag instead of reading code. */
  d1Bound: boolean;
  /** True when the FEED_KV binding is present (#18229):
   * buildDeps then resolves KvFeedStore over the fixture. A
   * boolean, never the binding itself — the health door
   * reports it so the live readback gate can check one public
   * flag instead of reading code. */
  feedKvBound: boolean;
  /** Atlas scheduler kill switch state (#37326/#37340): false only
   * when ATLAS_SCHEDULER_ENABLED="0". Reported as a health boolean
   * so a silent scheduler is diagnosable without log access. */
  atlasSchedulerEnabled: boolean;
  /** Base URL for #32234 replica freshness reader (defaults to https://git.security.cab). */
  rehostBaseUrl: string;
  /** Optional owner/name allowlist ceiling for fleet.* MCP tools (null = not restricted globally). */
  mcpAllowedRepos: string[] | null;
  /** Optional per-service-label ceiling map for fleet.* MCP tools (#32235). */
  mcpServicePolicies: ReadonlyMap<string, McpServicePolicy>;
}

export interface McpServicePolicy {
  scopes: string[];
  repos: string[];
  capabilities: string[];
}

/** Stamp key ids name a key inside the stamp_sig value, so they may
 * not contain the format's `.` separator (see stamp-sig.ts). */
export function isValidStampKeyId(value: string): boolean {
  return /^[A-Za-z0-9_-]+$/.test(value);
}

function b64urlToBytesOrNull(text: string): Uint8Array | null {
  try {
    return base64UrlToBytes(text);
  } catch {
    return null;
  }
}

const ED25519_PKCS8_BYTES = 48;
const ED25519_PUBLIC_KEY_BYTES = 32;

function parseStampConfig(env: HostedEnv): StampConfig {
  let signing: StampSigningMaterial | null = null;
  if (env.STAMP_SIGNING_KEY_PKCS8 && env.STAMP_SIGNING_KEY_ID) {
    const pkcs8 = b64urlToBytesOrNull(env.STAMP_SIGNING_KEY_PKCS8);
    if (pkcs8 !== null && pkcs8.length === ED25519_PKCS8_BYTES && isValidStampKeyId(env.STAMP_SIGNING_KEY_ID)) {
      signing = { keyId: env.STAMP_SIGNING_KEY_ID, pkcs8 };
    }
    // Malformed signing material stays null: signing fails closed.
  }

  let verifyKeys: Map<string, Uint8Array> | null = null;
  if (env.STAMP_VERIFY_KEYS_JSON) {
    try {
      const parsed: unknown = JSON.parse(env.STAMP_VERIFY_KEYS_JSON);
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        throw new Error("verify keys must be a JSON object");
      }
      const map = new Map<string, Uint8Array>();
      for (const [keyId, text] of Object.entries(parsed as Record<string, unknown>)) {
        if (!isValidStampKeyId(keyId) || typeof text !== "string") {
          throw new Error("verify key entry is malformed");
        }
        const raw = b64urlToBytesOrNull(text);
        if (raw === null || raw.length !== ED25519_PUBLIC_KEY_BYTES) {
          throw new Error("verify key is not a raw Ed25519 public key");
        }
        map.set(keyId, raw);
      }
      verifyKeys = map.size > 0 ? map : null;
    } catch {
      // A malformed verifier set is a configuration failure: leave it
      // null so verification reports unverifiable, never verified.
      verifyKeys = null;
    }
  }

  return { signing, verifyKeys };
}

function parseGitHubAppLeg(
  appId: string | undefined,
  privateKeyPkcs8: string | undefined,
  installationIdsRaw: string | undefined,
): GitHubAppConfig | null {
  if (!appId || !privateKeyPkcs8 || !installationIdsRaw) {
    return null;
  }
  const trimmedAppId = appId.trim();
  if (!/^[0-9]+$/.test(trimmedAppId)) return null;
  const pkcs8 = b64urlToBytesOrNull(privateKeyPkcs8.trim());
  // A PKCS#8 RSA key is far larger than any Ed25519 material; the
  // floor only rejects obvious garbage — the real check is the
  // WebCrypto import at first use, which fails closed (502).
  if (pkcs8 === null || pkcs8.length < 256) return null;
  const installationIds: number[] = [];
  for (const part of installationIdsRaw.split(",")) {
    const trimmed = part.trim();
    if (!/^[0-9]+$/.test(trimmed)) return null;
    installationIds.push(Number(trimmed));
  }
  if (installationIds.length === 0) return null;
  return { appId: trimmedAppId, privateKeyPkcs8: pkcs8, installationIds };
}

function parseGitHubAppConfig(env: HostedEnv): GitHubAppConfig | null {
  return parseGitHubAppLeg(env.GITHUB_APP_ID, env.GITHUB_APP_PRIVATE_KEY_PKCS8, env.GITHUB_APP_INSTALLATION_IDS);
}

function stripYamlQuotes(value: string): string {
  const trimmed = value.trim();
  if (trimmed.length >= 2) {
    if ((trimmed.startsWith('"') && trimmed.endsWith('"')) || (trimmed.startsWith("'") && trimmed.endsWith("'"))) {
      return trimmed.slice(1, -1).trim();
    }
  }
  return trimmed;
}

/** Extract `oauth_token` (and optional `user`) from a gh CLI hosts.yml
 * payload, matching the native gh.rs rule. Never logs values. */
export function parsePersonalHostsYml(raw: string): GitHubPersonalLegConfig | null {
  const lines = raw.split(/\r?\n/);
  let inGithubCom = false;
  let sawGithubCom = false;
  let token: string | null = null;
  let actor: string | null = null;
  let fallbackToken: string | null = null;
  let fallbackActor: string | null = null;

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const indent = line.length - line.trimStart().length;
    if (indent === 0 && trimmed.endsWith(":")) {
      const host = trimmed.slice(0, -1).trim().toLowerCase();
      inGithubCom = host === "github.com";
      if (inGithubCom) sawGithubCom = true;
      continue;
    }
    const kv = /^([A-Za-z0-9_]+)\s*:\s*(.+)$/.exec(trimmed);
    if (!kv) continue;
    const key = kv[1];
    const val = stripYamlQuotes(kv[2]);
    if (!val) continue;
    if (key === "oauth_token") {
      if (inGithubCom) token = val;
      else if (fallbackToken === null) fallbackToken = val;
    } else if (key === "user") {
      if (inGithubCom) actor = val;
      else if (fallbackActor === null) fallbackActor = val;
    }
  }

  const chosen = sawGithubCom ? token : (token ?? fallbackToken);
  if (!chosen || /\s/.test(chosen) || chosen.length < 8) return null;
  const chosenActor = (sawGithubCom ? actor : (actor ?? fallbackActor)) ?? "personal";
  return { token: chosen, actor: chosenActor };
}

function parsePersonalLeg(env: HostedEnv): GitHubPersonalLegConfig | null {
  const direct = env.GITHUB_PERSONAL_TOKEN?.trim();
  if (direct) {
    if (/\s/.test(direct) || direct.length < 8) return null;
    return { token: direct, actor: "personal" };
  }
  const hostsYml = env.GITHUB_PERSONAL_HOSTS_YML;
  if (hostsYml && hostsYml.trim()) {
    return parsePersonalHostsYml(hostsYml);
  }
  return null;
}

const VALID_POOL_SLOTS = new Set<GitHubCredentialSlot>(DEFAULT_GITHUB_POOL_ORDER);

function parseGitHubPoolOrder(raw: string | undefined): GitHubCredentialSlot[] {
  const out: GitHubCredentialSlot[] = [];
  if (raw?.trim()) {
    for (const part of raw.split(",")) {
      const slot = part.trim().toLowerCase() as GitHubCredentialSlot;
      if (VALID_POOL_SLOTS.has(slot) && !out.includes(slot)) {
        out.push(slot);
      }
    }
  }
  if (out.length === 0) return [...DEFAULT_GITHUB_POOL_ORDER];
  // Append omitted App legs first, keeping personal strictly last unless explicitly ordered.
  for (const slot of DEFAULT_GITHUB_POOL_ORDER) {
    if (!out.includes(slot)) out.push(slot);
  }
  return out;
}

function parseGitHubPoolConfig(env: HostedEnv, fleetLeg: GitHubAppConfig | null): GitHubCredentialPoolConfig | null {
  const apps: GitHubAppLegConfig[] = [];
  if (fleetLeg) apps.push({ slug: "fleet", ...fleetLeg });

  const devtoday = parseGitHubAppLeg(
    env.GITHUB_APP_DEVTODAY_ID,
    env.GITHUB_APP_DEVTODAY_PRIVATE_KEY_PKCS8,
    env.GITHUB_APP_DEVTODAY_INSTALLATION_IDS,
  );
  if (devtoday) apps.push({ slug: "devtoday", ...devtoday });

  const backup = parseGitHubAppLeg(
    env.GITHUB_APP_BACKUP_ID,
    env.GITHUB_APP_BACKUP_PRIVATE_KEY_PKCS8,
    env.GITHUB_APP_BACKUP_INSTALLATION_IDS,
  );
  if (backup) apps.push({ slug: "backup", ...backup });

  const personal = parsePersonalLeg(env);
  if (apps.length === 0 && personal === null) return null;

  return {
    order: parseGitHubPoolOrder(env.GITHUB_POOL_ORDER),
    apps,
    personal,
  };
}

export function configFromEnv(env: HostedEnv): HostedConfig {
  const rp: RpValidationConfig | null = env.RP_ISSUER
    ? {
        issuer: env.RP_ISSUER,
        audience: env.RP_AUDIENCE ?? DEFAULT_AUDIENCE,
        jwksUri: env.RP_JWKS_URI ?? `${env.RP_ISSUER.replace(/\/$/, "")}/.well-known/jwks.json`,
      }
    : null;

  // Tenancy sources in precedence order: the primary fixture, then
  // the additive extra sources (#17074, #17141). A malformed source
  // is a configuration failure for that source only — it
  // contributes no records; if no source parses, tenancy stays null
  // so auth fails closed and health shows tenancy unconfigured.
  const tenancyDirs: TenancyDirectory[] = [];
  for (const raw of [
    env.TENANCY_FIXTURE_JSON,
    env.TENANCY_EXTRA_JSON,
    env.TENANCY_EXTRA_2_JSON,
    env.TENANCY_EXTRA_3_JSON,
    env.TENANCY_EXTRA_4_JSON,
    env.TENANCY_EXTRA_5_JSON,
    env.TENANCY_EXTRA_6_JSON,
    env.TENANCY_EXTRA_7_JSON,
    env.TENANCY_EXTRA_8_JSON,
  ]) {
    if (!raw) continue;
    try {
      tenancyDirs.push(parseTenancyFixture(raw));
    } catch {
      // See the note above: this source contributes nothing.
    }
  }
  const tenancy: TenancyDirectory | null =
    tenancyDirs.length === 0
      ? null
      : tenancyDirs.length === 1
        ? tenancyDirs[0]
        : new CompositeTenancyDirectory(tenancyDirs);

  const fleetGithub = parseGitHubAppConfig(env);
  const githubPool = parseGitHubPoolConfig(env, fleetGithub);

  return {
    version: HOSTED_VERSION,
    deployedCommit: parseDeployedCommit(env.VERSION),
    rp,
    tenancy,
    authConfigured: rp !== null && tenancy !== null,
    serviceAuthConfigured: tenancy !== null,
    stamp: parseStampConfig(env),
    github: fleetGithub,
    githubPool,
    webhookSecret: env.GITHUB_WEBHOOK_SECRET && env.GITHUB_WEBHOOK_SECRET !== "" ? env.GITHUB_WEBHOOK_SECRET : null,
    ingestionRepos: parseIngestionRepos(env.INGESTION_REPOS),
    directRead: parseDirectReadConfig(env),
    queueLibsqlFile: parseQueueLibsqlFile(env.QUEUE_LIBSQL_FILE),
    queueLibsqlUrl: parseQueueLibsqlUrl(env.QUEUE_LIBSQL_URL),
    queueLibsqlAuthToken: parseQueueLibsqlUrl(env.QUEUE_LIBSQL_AUTH_TOKEN),
    kvLibsqlUrl: parseQueueLibsqlUrl(env.KV_LIBSQL_URL),
    kvLibsqlAuthToken: parseQueueLibsqlUrl(env.KV_LIBSQL_AUTH_TOKEN),
    kvGroupLibsql: parseKvGroupLibsql(env.KV_GROUP_LIBSQL_URLS, env.KV_GROUP_LIBSQL_AUTH_TOKENS),
    bridge: parseBridgeConfig(env),
    d1Bound: env.QUEUE_D1 != null,
    feedKvBound: env.FEED_KV != null,
    atlasSchedulerEnabled: env.ATLAS_SCHEDULER_ENABLED !== "0",
    rehostBaseUrl: parseRehostBaseUrl(env.REHOST_BASE_URL),
    mcpAllowedRepos: parseMcpAllowedRepos(env.MCP_ALLOWED_REPOS),
    mcpServicePolicies: parseMcpServicePolicies(env.MCP_SERVICE_POLICIES_JSON),
  };
}

/** The deployed commit (#15793): the trimmed VERSION var, or null
 * when unset/blank — an unstamped deploy names no commit, and
 * /version answers "unknown" rather than inventing one. */
function parseDeployedCommit(raw: string | undefined): string | null {
  const trimmed = raw?.trim();
  return trimmed ? trimmed : null;
}

/** The queue libSQL file (#12589 follow-on): a trimmed path, or
 * null when unset/blank — the fixture default. Whitespace-only is
 * unconfigured, not a file. */
function parseQueueLibsqlFile(raw: string | undefined): string | null {
  const trimmed = raw?.trim();
  return trimmed ? trimmed : null;
}

/** The remote queue Turso URL and its token (#14592): trimmed, or
 * null when unset/blank — same shape as the file parse above. The
 * URL's scheme is validated where it is opened (the opener maps
 * libsql:// → https and lets URL parsing fail loudly there). */
function parseQueueLibsqlUrl(raw: string | undefined): string | null {
  const trimmed = raw?.trim();
  return trimmed ? trimmed : null;
}

/** The group-database name rule (fleet-kv's grants::valid_name,
 * mirrored in src/kv-door.ts): a letter, then letters, digits or
 * dashes, at most 63 characters. */
const KV_GROUP_DATABASE_NAME = /^[A-Za-z][A-Za-z0-9-]{0,62}$/;

/** Parses the group-database maps (#13316): KV_GROUP_LIBSQL_URLS names
 * each provisioned group database's URL; KV_GROUP_LIBSQL_AUTH_TOKENS
 * carries the matching tokens. Anything malformed — bad JSON, a bad
 * name, a blank URL — drops that entry (or the whole map), so a
 * misconfigured deployment fails closed at the group door instead of
 * forwarding to an unintended database. */
function parseKvGroupLibsql(
  urlsRaw: string | undefined,
  tokensRaw: string | undefined,
): Record<string, { url: string; authToken: string | null }> {
  const parseMap = (raw: string | undefined): Record<string, string> => {
    if (!raw?.trim()) return {};
    try {
      const parsed: unknown = JSON.parse(raw);
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
      return Object.fromEntries(Object.entries(parsed).filter((e): e is [string, string] => typeof e[1] === "string"));
    } catch {
      return {};
    }
  };
  const tokens = parseMap(tokensRaw);
  const groups: Record<string, { url: string; authToken: string | null }> = {};
  for (const [name, url] of Object.entries(parseMap(urlsRaw))) {
    if (!KV_GROUP_DATABASE_NAME.test(name)) continue;
    const trimmedUrl = url.trim();
    if (!trimmedUrl) continue;
    const token = tokens[name]?.trim();
    groups[name] = { url: trimmedUrl, authToken: token ? token : null };
  }
  return groups;
}

/** The PM bridge credential (#14373): present only when the secret
 * is set and long enough to be a bridge credential (the bridge's own
 * minimum is 32 characters); anything shorter is treated as unset,
 * so a truncated paste fails closed instead of sending garbage. */
function parseBridgeConfig(env: HostedEnv): { token: string; fleetToken?: string; notesToken?: string } | null {
  const token = env.BRIDGE_PM_TOKEN?.trim();
  if (!token || token.length < 32) return null;
  const fleetToken = env.BRIDGE_FLEET_TOKEN?.trim();
  const notesToken = env.BRIDGE_NOTES_TOKEN?.trim();
  return {
    token,
    ...(fleetToken && fleetToken.length >= 32 ? { fleetToken } : {}),
    ...(notesToken && notesToken.length >= 32 ? { notesToken } : {}),
  };
}

/** The sweeper's repo scope: comma-separated owner/name entries.
 * A malformed entry is dropped, not fatal — the residue is a
 * smaller scope, and an all-malformed value parses to the empty
 * (unconfigured) scope, whose sweep fails closed like every
 * unconfigured dependency. */
function parseIngestionRepos(raw: string | undefined): string[] {
  if (!raw) return [];
  const out: string[] = [];
  for (const part of raw.split(",")) {
    const trimmed = part.trim();
    if (/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(trimmed) && !out.includes(trimmed)) {
      out.push(trimmed);
    }
  }
  return out;
}

/** Default cap on a direct-read token's lifetime (design §3.3:
 * tokens are expiring; the cap keeps "expiring" short). */
export const DEFAULT_DIRECT_READ_MAX_TTL_SECONDS = 3600;

/** Parse the direct-read configuration (#12592). Every piece is
 * required and any malformed piece nulls the whole: a half-configured
 * mint that guessed a DB id or a key would be a fail-open scope. The
 * metadata and queue DB ids must be distinct — a scope that cannot
 * tell its one allowed DB from the forbidden one is no scope. */
function parseDirectReadConfig(env: HostedEnv): DirectReadConfig | null {
  const metadataDbId = env.METADATA_DB_ID?.trim();
  const queueDbId = env.QUEUE_DB_ID?.trim();
  if (!metadataDbId || !queueDbId || metadataDbId === queueDbId) return null;
  if (!env.DIRECT_READ_SIGNING_KEY_PKCS8 || !env.DIRECT_READ_SIGNING_KEY_ID) return null;
  if (!isValidStampKeyId(env.DIRECT_READ_SIGNING_KEY_ID)) return null;
  const pkcs8 = b64urlToBytesOrNull(env.DIRECT_READ_SIGNING_KEY_PKCS8);
  if (pkcs8 === null || pkcs8.length !== ED25519_PKCS8_BYTES) return null;
  if (!env.DIRECT_READ_VERIFY_KEYS_JSON) return null;
  let verifyKeys: Map<string, Uint8Array>;
  try {
    const parsed: unknown = JSON.parse(env.DIRECT_READ_VERIFY_KEYS_JSON);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
    verifyKeys = new Map();
    for (const [keyId, text] of Object.entries(parsed as Record<string, unknown>)) {
      if (!isValidStampKeyId(keyId) || typeof text !== "string") return null;
      const raw = b64urlToBytesOrNull(text);
      if (raw === null || raw.length !== ED25519_PUBLIC_KEY_BYTES) return null;
      verifyKeys.set(keyId, raw);
    }
  } catch {
    return null;
  }
  if (verifyKeys.size === 0) return null;
  let maxTtlSeconds = DEFAULT_DIRECT_READ_MAX_TTL_SECONDS;
  if (env.DIRECT_READ_MAX_TTL_SECONDS !== undefined) {
    if (!/^[0-9]+$/.test(env.DIRECT_READ_MAX_TTL_SECONDS)) return null;
    maxTtlSeconds = Number(env.DIRECT_READ_MAX_TTL_SECONDS);
    if (!Number.isSafeInteger(maxTtlSeconds) || maxTtlSeconds <= 0) return null;
  }
  return {
    metadataDbId,
    queueDbId,
    signing: { keyId: env.DIRECT_READ_SIGNING_KEY_ID, pkcs8 },
    verifyKeys,
    maxTtlSeconds,
  };
}

const DEFAULT_REHOST_URL = "https://git.security.cab";

function parseRehostBaseUrl(raw: string | undefined): string {
  const trimmed = raw?.trim();
  if (!trimmed) return DEFAULT_REHOST_URL;
  try {
    const u = new URL(trimmed);
    if (u.protocol !== "https:" && u.protocol !== "http:") return DEFAULT_REHOST_URL;
    return `${u.origin}${u.pathname.replace(/\/+$/, "")}`;
  } catch {
    return DEFAULT_REHOST_URL;
  }
}

function parseMcpAllowedRepos(raw: string | undefined): string[] | null {
  if (raw === undefined) return null;
  const trimmed = raw.trim();
  if (!trimmed) return [];
  const out: string[] = [];
  for (const part of trimmed.split(",")) {
    const repo = part.trim();
    if (/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo) && !out.includes(repo)) {
      out.push(repo);
    }
  }
  return out;
}

function stringArray(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null;
  const out: string[] = [];
  for (const item of value) {
    if (typeof item !== "string" || item.trim() === "") return null;
    if (!out.includes(item.trim())) out.push(item.trim());
  }
  return out;
}

function parseMcpServicePolicies(raw: string | undefined): Map<string, McpServicePolicy> {
  const map = new Map<string, McpServicePolicy>();
  if (!raw?.trim()) return map;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return map;
    for (const [label, entry] of Object.entries(parsed as Record<string, unknown>)) {
      if (!label.trim() || typeof entry !== "object" || entry === null || Array.isArray(entry)) continue;
      const obj = entry as Record<string, unknown>;
      const scopes = stringArray(obj["scopes"]);
      const repos = stringArray(obj["repos"]);
      const capabilities = stringArray(obj["capabilities"]);
      if (!scopes || !repos || !capabilities) continue;
      map.set(label.trim(), { scopes, repos, capabilities });
    }
  } catch {
    return new Map();
  }
  return map;
}
