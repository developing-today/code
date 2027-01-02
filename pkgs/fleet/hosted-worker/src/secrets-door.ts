// The secrets door (#17180; slice of #17141 item 1, following the
// tenancy-plane pattern of the queue door landed for #17074).
//
// A door of this Worker whose whole job is by-name secret lookups
// from a Cloudflare-side store:
//
//   GET  /v1/secrets/lookup?name=<name>   one entry, by name
//   GET  /v1/secrets/list                 names only
//   POST /v1/secrets/sync                 the sync path's write side
//   POST /v1/secrets/sync-managed         full-set BWS sync (#36355)
//
// The store is the Cloudflare-side copy of the fleet's secret
// entries: the sync path (the vault-side writers of #17141's chain —
// the local broker, the laptop broker, the vault reconcile of
// #17142) keeps it current from the vaults by posting entry sets
// here, and readers resolve names against it without reaching a
// host-side broker. Wiring this door into the native fleet-secrets
// chain (local broker -> Cloudflare door -> laptop broker) is the
// sibling slice #17181; this slice is the door itself.
//
// Posture, inherited from every door of this Worker:
//   - Its own door id (`secrets`): a service token is scoped to
//     this door only by the tenancy plane (src/tenancy.ts records,
//     the additive TENANCY_EXTRA_JSON source of #17074 above all),
//     and the router refuses a token scoped anywhere else before
//     this module runs (authorizeRoute, src/auth.ts) — a
//     queue-scoped token is refused here, and a secrets-scoped
//     token is refused at the queue door, by the same check.
//   - Secrets by name only in every record: handlers never log,
//     and sync answers name the entries they wrote or deleted —
//     never a value. A value crosses the wire exactly once per
//     lookup, in the authenticated answer to the caller who
//     presented a credential scoped to this door, which is the
//     door's purpose in the chain (the native brokers answer the
//     same way to their callers).
//   - Fail closed: no store wired -> 503, a malformed name -> 400,
//     a malformed sync body -> 400, before anything is read or
//     written.
//
// STORAGE: the store below is an interface plus a fixture
// in-memory implementation — the SessionRegistry idiom of
// src/sessions.ts. The Cloudflare-side implementation is
// KvSecretsStore over the SECRETS_KV namespace binding, which the
// Worker resolves whenever the binding is present (src/worker.ts);
// no caller changes.

import type { AuthDeps, CallerContext } from "./auth.ts";
import { fetchJwksDefault, validateRpToken } from "./jwt.ts";
import { readJsonBody } from "./body.ts";
import { FailClosed } from "./errors.ts";
import { deriveScopesFromToolPatterns, freezeOidcClaims } from "../../../hosted-primitives/src/authz.ts";

/** This door's id in service-token route scopes (src/tenancy.ts). */
export const SECRETS_DOOR_ID = "secrets";

/** The route name a lookup answer carries (#17180 acceptance: the
 * answer names the route that served it, so the #17181 chain can
 * report local -> Cloudflare -> laptop from the answers it gets). */
export const SECRETS_ROUTE_NAME = "cloudflare-secrets-door";

/** Secret-name shape: the fleet's names are lowercase words joined
 * by dots, dashes or underscores (e.g. rustdesk.amd-6-password),
 * with env-style uppercase also in use. A name is one such token:
 * it starts alphanumeric and carries no whitespace, path or query
 * punctuation, so a name can never smuggle a second key or a URL
 * segment into the store. */
export const SECRET_NAME_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

/** A stored value's size cap: vault entries are credentials, not
 * documents; the cap keeps a sync mistake from parking a blob in
 * the store. */
export const MAX_SECRET_VALUE_BYTES = 65_536;

/** One sync request's entry cap: a vault reconcile writes the
 * fleet's whole name set in one pass and stays far below this. */
export const MAX_SYNC_ENTRIES = 1_000;

/** Validate a client-sent secret name before the store is
 * consulted — the checkedSessionId posture of src/sessions.ts. */
export function checkedSecretName(raw: unknown): string {
  if (typeof raw !== "string" || !SECRET_NAME_RE.test(raw)) {
    throw new FailClosed(
      400,
      "invalid_secret_name",
      "secret name must be 1-128 characters: alphanumeric, dot, dash or underscore, starting alphanumeric",
    );
  }
  return raw;
}

/** The door's storage contract: by-name entries only. Values are
 * opaque strings to the store; no implementation records them
 * anywhere but the entry itself. */
export interface SecretsStore {
  get(name: string): Promise<string | null>;
  put(name: string, value: string): Promise<void>;
  /** Returns true when an entry was removed. */
  delete(name: string): Promise<boolean>;
  listNames(): Promise<string[]>;
}

export const DYNAMIC_OIDC_GRANTS_KEY = "__fleet_oidc_grants_v1__";

/** Manifest of names the recurring Bitwarden sync manages (#36355).
 * Stored beside the entries, excluded from list/lookup surfaces:
 * managed deletes may only remove names a previous managed sync
 * recorded here, so hosted-native entries (written by deploy
 * workflows, never in Bitwarden) are never blanket-deleted. */
export const MANAGED_MANIFEST_KEY = "__fleet_bws_managed_v1__";

const INTERNAL_KEYS = new Set([DYNAMIC_OIDC_GRANTS_KEY, MANAGED_MANIFEST_KEY]);

/** Names a managed sync must never delete even if a stale manifest
 * lists them: hosted-native credentials other doors/workflows own. */
const MANAGED_DELETE_PROTECTED = new Set([
  MANAGED_MANIFEST_KEY,
  DYNAMIC_OIDC_GRANTS_KEY,
  "cloudflare.id-maven-mirror-token",
  "fleet.hosted-bridge-token",
  "fleet.hosted-hosts-token",
  "fleet.hosted-mcp-service-token",
  "fleet.hosted-secrets-token",
  "mcpx.id-key-vault-kek",
  "turso.fleet-host-telemetry-token",
  "turso.fleet-host-telemetry-url",
]);

/** A managed sync posts the vault's whole syncable set; a tiny set
 * means the producer read the wrong vault, so refuse it whole. */
export const MIN_MANAGED_SYNC_ENTRIES = 50;
/** Delete circuit-breaker: more than this many (or >20% of the
 * previous manifest) in one pass refuses the whole sync. */
export const MAX_MANAGED_SYNC_DELETES = 50;

/** Fixture-backed store (see the seam note above). Values are
 * copied in and out by virtue of string immutability; the map is
 * the isolate's, with the local / dev lifetime of the other
 * fixture seams. */
export class FixtureSecretsStore implements SecretsStore {
  private readonly entries = new Map<string, string>();

  async get(name: string): Promise<string | null> {
    return this.entries.get(name) ?? null;
  }

  async put(name: string, value: string): Promise<void> {
    this.entries.set(name, value);
  }

  async delete(name: string): Promise<boolean> {
    return this.entries.delete(name);
  }

  async listNames(): Promise<string[]> {
    return [...this.entries.keys()].filter((k) => !INTERNAL_KEYS.has(k)).sort();
  }
}

/** The KV namespace surface the store needs (the Workers KV
 * binding's shape, narrowed like D1DatabaseLike / R2BucketLike in
 * the sibling modules, so tests inject a plain object). */
export interface KvNamespaceLike {
  get(key: string): Promise<string | null>;
  put(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
  list(options?: { prefix?: string; cursor?: string }): Promise<{
    keys: { name: string }[];
    list_complete: boolean;
    cursor?: string;
  }>;
}

/** In-isolate positive cache for KvSecretsStore (#37270 census C).
 * The store is constructed per request (worker.ts buildDeps), so the
 * cache is module-level to survive across requests in one isolate.
 * KV bills every get() — cacheTtl only changes edge-cache latency,
 * not the billed read count — so skipping the get is the only way
 * to cut reads. Measured 2027-01-02: ~1 secrets KV read per
 * fleet-hosted request (2,143 reads in the 13:00Z hour against
 * 2,191 Worker requests) even after the sync hash-manifest fix;
 * lookups, not sync, are the residual. 60s matches KV's own
 * eventual-consistency window, so a rotation is never staler than
 * KV already allows; put/delete through this isolate update/evict
 * immediately. Negatives are never cached: a just-synced name must
 * resolve on the next lookup. */
export const SECRETS_CACHE_TTL_MS = 60_000;
const SECRETS_CACHE_MAX = 1_024;
const secretsCache = new Map<string, { value: string; expiresAt: number }>();

function cacheSecret(name: string, value: string): void {
  secretsCache.delete(name);
  secretsCache.set(name, { value, expiresAt: Date.now() + SECRETS_CACHE_TTL_MS });
  while (secretsCache.size > SECRETS_CACHE_MAX) {
    const oldest = secretsCache.keys().next().value;
    if (oldest === undefined) break;
    secretsCache.delete(oldest);
  }
}

/** The Cloudflare-side store: one KV entry per secret name in the
 * SECRETS_KV namespace. The namespace is dedicated to this door,
 * so the entry key is the name itself. */
export class KvSecretsStore implements SecretsStore {
  constructor(private readonly kv: KvNamespaceLike) {}

  async get(name: string): Promise<string | null> {
    const hit = secretsCache.get(name);
    if (hit && hit.expiresAt > Date.now()) return hit.value;
    if (hit) secretsCache.delete(name);
    const value = await this.kv.get(name);
    if (value !== null) cacheSecret(name, value);
    return value;
  }

  async put(name: string, value: string): Promise<void> {
    await this.kv.put(name, value);
    cacheSecret(name, value);
  }

  async delete(name: string): Promise<boolean> {
    const cached = secretsCache.delete(name);
    if (!cached) {
      const existing = await this.kv.get(name);
      if (existing === null) return false;
    }
    await this.kv.delete(name);
    return true;
  }

  async listNames(): Promise<string[]> {
    const names: string[] = [];
    let cursor: string | undefined;
    for (;;) {
      const page = await this.kv.list(cursor ? { cursor } : {});
      for (const key of page.keys) {
        if (!INTERNAL_KEYS.has(key.name)) names.push(key.name);
      }
      if (page.list_complete || !page.cursor) break;
      cursor = page.cursor;
    }
    return names.sort();
  }
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function requireStore(deps: AuthDeps): SecretsStore {
  if (!deps.secretsStore) {
    throw new FailClosed(
      503,
      "secrets_store_not_configured",
      "this deployment has no secrets store wired; failing closed",
    );
  }
  return deps.secretsStore;
}

/** GET /v1/secrets/lookup?name=<name> — the by-name lookup. The
 * answer names the route that served it (#17180 acceptance 1); an
 * unknown name answers found:false, never an error, so a chain
 * caller falls through to its next route on the same signal the
 * native brokers give. The value is present only when found. */
export async function handleSecretsLookup(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const name = checkedSecretName(new URL(req.url).searchParams.get("name"));
  const value = await store.get(name);
  if (value === null) {
    return json({ name, found: false, route: SECRETS_ROUTE_NAME });
  }
  return json({ name, found: true, route: SECRETS_ROUTE_NAME, value });
}

/** GET /v1/secrets/list — metadata-only listing of stored secret
 * names. Returns names and count only; never reads or returns any
 * secret value. */
export async function handleSecretsList(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const names = await store.listNames();
  return new Response(JSON.stringify({ route: SECRETS_ROUTE_NAME, names, count: names.length }), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

const ACTIONS_OIDC_ISSUER = "https://token.actions.githubusercontent.com";
const ACTIONS_OIDC_AUDIENCE = "fleet-secrets-turso-admin";
export const MCPX_OIDC_AUDIENCE = "https://mcpx.security.cab";
const ACTIONS_REPOSITORY = "developing-today/code";

/** Door names for the credentials the Actions grants below hand out:
 * the Cloudflare account token the deploy workflows run wrangler
 * with, the Bitwarden Secrets machine token, and the 1Password
 * service-account token. */
const CF_DEPLOY_TOKEN = "cloudflare.api-token-account-wide";
const BWS_ACCESS_TOKEN_NAME = "bitwarden-secrets-manager-access-token.bws";
const OP_ACCESS_TOKEN_NAME = "onepassword.service-account-token";
const FLEET_HOSTED_MCP_TOKEN_NAME = "fleet.hosted-mcp-service-token";
const FLEET_HOSTED_SECRETS_TOKEN_NAME = "fleet.hosted-secrets-token";
export const FLEET_HOSTED_HOSTS_TOKEN_NAME = "fleet.hosted-hosts-token";
export const TURSO_PLATFORM_MUSE_TOKEN_NAME = "turso.platform-api-token-muse-cli";
export const TURSO_TELEMETRY_URL_NAME = "turso.fleet-host-telemetry-url";
export const TURSO_TELEMETRY_TOKEN_NAME = "turso.fleet-host-telemetry-token";
const ID_NAV_SERVICE_TOKEN_NAME = "mcpx.id-nav-service-token";
const GH_CLI_HOSTS_YML_NAME = "github-cli.hosts-yml";
/** The shared Android signing entries the ID Launchpad release signs
 * with (pkgs/id/android/launchpad/RELEASE.md). The keystore travels
 * base64-encoded, exactly as the vault stores it. */
const ANDROID_SIGNING_NAMES = [
  "android-signing.key-alias",
  "android-signing.keystore-base64",
  "android-signing.keystore-password",
  "android-signing.key-password",
];
/** Ed25519 signing material for Roc provenance graph attachments (P3-5). */
export const ROC_PROVENANCE_SIGNING_NAMES = [
  "roc.provenance-ed25519-private-pem",
  "roc.provenance-ed25519-public-pem",
] as const;

/** One Actions grant: a workflow in this repository, running on
 * refs/heads/main under one of the listed events, may read the
 * named secrets. The table is the whole policy (#28783, generalizing
 * the original single pm-turso-admin grant): a job that matches no
 * grant, or asks for a name outside its grant, fails closed.
 *
 * Every grant pins the ref to refs/heads/main — push, schedule and
 * workflow_dispatch runs on main satisfy it; pull-request refs
 * (refs/pull/*) never do. For a job in a reusable workflow, the
 * OIDC workflow_ref names the CALLER workflow, so deploy wrappers
 * are granted under their own file names. Grants follow secret
 * consumption, not mere references: fleet-hosted-worker-tests.yml
 * mentions the release workflow but consumes no Cloudflare token
 * and is deliberately not granted. Add a grant by adding one entry
 * here, in a PR, so every grant stays reviewable in code. */
interface ActionsGrant {
  workflow: string;
  events: string[];
  names: string[];
}

const ACTIONS_GRANTS: ActionsGrant[] = [
  { workflow: "pm-turso-admin.yml", events: ["workflow_dispatch"], names: [TURSO_PLATFORM_MUSE_TOKEN_NAME] },
  { workflow: "atlas-search-worker-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "bedside-and-away-release.yml", events: ["workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "cf-container-hello-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  {
    workflow: "cf-worker-versions-release.yml",
    events: ["workflow_dispatch"],
    names: [
      CF_DEPLOY_TOKEN,
      FLEET_HOSTED_HOSTS_TOKEN_NAME,
      TURSO_PLATFORM_MUSE_TOKEN_NAME,
      TURSO_TELEMETRY_URL_NAME,
      TURSO_TELEMETRY_TOKEN_NAME,
    ],
  },
  { workflow: "cold-store-rehydrator-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "d1-gateway-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "decision-events-worker-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "decision-events-worker-release.yml", events: ["workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "developing-today-backup-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "drift-census.yml", events: ["workflow_dispatch", "schedule"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "drive-door-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "fleet-conductor-hosted-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "fleet-git-rehost-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  {
    workflow: "fleet-hosted-deploy.yml",
    events: ["push", "workflow_dispatch"],
    names: [
      CF_DEPLOY_TOKEN,
      FLEET_HOSTED_HOSTS_TOKEN_NAME,
      TURSO_PLATFORM_MUSE_TOKEN_NAME,
      TURSO_TELEMETRY_URL_NAME,
      TURSO_TELEMETRY_TOKEN_NAME,
    ],
  },
  { workflow: "fleet-hosted-kv-nonprod.yml", events: ["workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  {
    workflow: "github-backup-hosted-freshness.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [CF_DEPLOY_TOKEN],
  },
  { workflow: "github-ci-worker-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  {
    workflow: "id-explorer-deploy.yml",
    events: ["push", "workflow_dispatch"],
    // The Android signing entries let the workflow's publish job sign
    // and release the Launchpad APK in Actions instead of waiting on
    // the laptop signing host. Fetched per run over OIDC, held only
    // in runner memory/temp, never staged as GitHub secrets. The
    // release event is deliberately absent: its ref is the version
    // tag, which the main-ref pin below refuses, so a manually
    // created numbered release still falls back to the laptop signer.
    names: [CF_DEPLOY_TOKEN, ...ANDROID_SIGNING_NAMES, ...ROC_PROVENANCE_SIGNING_NAMES],
  },
  { workflow: "id-hosted-worker-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "lab-ops-hub-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "message-bridge-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "pm-console-edge-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "pm-dispatch-hosted-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  { workflow: "pm-notify-deploy.yml", events: ["push", "workflow_dispatch"], names: [CF_DEPLOY_TOKEN] },
  {
    workflow: "pm-service-deploy.yml",
    events: ["push", "workflow_dispatch"],
    names: [CF_DEPLOY_TOKEN, FLEET_HOSTED_SECRETS_TOKEN_NAME, FLEET_HOSTED_HOSTS_TOKEN_NAME],
  },
  {
    // Cloudflare DNS IaC: PR plan gets no credentials; push-to-main
    // apply and daily drift read the account token + R2 state keys.
    workflow: "tofu-cloudflare.yml",
    events: ["push", "schedule", "workflow_dispatch"],
    names: [
      CF_DEPLOY_TOKEN,
      BWS_ACCESS_TOKEN_NAME,
      "cloudflare.api-token-account-wide",
      "cloudflare.account-id",
      "cloudflare.r2-access-key-id",
      "cloudflare.r2-secret-access-key",
    ],
  },
  { workflow: "bws-freshness.yml", events: ["workflow_dispatch", "schedule"], names: [BWS_ACCESS_TOKEN_NAME] },
  {
    // #37138 classify scheduling lane: hosted Atlas classification
    // batch. Reads the per-shard Turso tokens (the monolith
    // turso.atlas-rw-token is retired) and the Workers AI-capable
    // Cloudflare token over OIDC (cloudflare.api-token-ai-inference
    // is revoked/absent, verified by the summaries lane 2027-01-02).
    workflow: "atlas-enrichment.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [
      "turso.atlas-core-internal-fleet-repos-01-token",
      "turso.atlas-core-internal-fleet-repos-02-token",
      "turso.atlas-core-internal-fleet-repos-03-token",
      "cloudflare.api-token-web-search",
      "cloudflare.ai-router-token-enrichment",
    ],
  },
  {
    // #35226/#37138: hosted Atlas ingestion publish (shard-landing
    // writer + GitHub estate leg). Reads only the Atlas Turso write
    // token over OIDC; GitHub reads use the Actions token.
    workflow: "atlas-ingestion.yml",
    events: ["workflow_dispatch", "schedule"],
    names: ["turso.platform-api-token-atlas-search"],
  },
  {
    // #37138 lane 5/8 / #37288: hosted Snowflake 768d backfill
    // (local ONNX in-process, $0, no model token). Reads only the
    // Atlas Turso platform token over OIDC -- same grant shape as
    // atlas-ingestion.yml; per-shard write tokens are minted from it.
    workflow: "atlas-embeddings.yml",
    events: ["workflow_dispatch", "schedule"],
    names: ["turso.platform-api-token-atlas-search"],
  },
  {
    // #37138 summaries lane: hosted Atlas record summaries. Reads
    // the internal-content Turso token and the Workers AI-capable
    // Cloudflare token over OIDC (both verified live 2027-01-02;
    // cloudflare.api-token-ai-inference is revoked/absent).
    workflow: "atlas-summaries.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [
      "turso.atlas-core-internal-content-token",
      "cloudflare.api-token-web-search",
      "cloudflare.ai-router-token-enrichment",
    ],
  },
  {
    // #37138 tagging-loop scheduling lane: hosted Atlas topic/tag
    // stamps. Reads the internal-content Turso token, the Workers
    // AI-capable Cloudflare token (direct Clef-flash via cf CLI),
    // and the AI-router token when vaulted (batch submit/retrieve
    // pooling; absent = direct transport, workflow tolerates null).
    workflow: "atlas-tagging.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [
      "turso.atlas-core-internal-content-token",
      "cloudflare.api-token-web-search",
      "cloudflare.ai-router-token-enrichment",
    ],
  },
  {
    // #37138 dedup lane: hosted Atlas dedup loop. Deterministic,
    // no model; reads only the internal-content Turso token over
    // OIDC (verified live 2027-01-02 via the summaries lane).
    workflow: "atlas-dedup.yml",
    events: ["workflow_dispatch", "schedule"],
    names: ["turso.atlas-core-internal-content-token"],
  },
  {
    // #37138 entity lane: hosted Atlas entity extraction/linking.
    // Deterministic ($0, no model token); reads only the
    // internal-content Turso token over OIDC (verified live
    // 2027-01-02 via the summaries lane grant).
    workflow: "atlas-entity-linking.yml",
    events: ["workflow_dispatch", "schedule"],
    names: ["turso.atlas-core-internal-content-token"],
  },
  {
    // #36355: the recurring Bitwarden -> door sync. Reads the BWS
    // machine token and the door service token over OIDC; the sync
    // itself posts to /v1/secrets/sync-managed with the door token.
    workflow: "secrets-door-sync.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [BWS_ACCESS_TOKEN_NAME, FLEET_HOSTED_SECRETS_TOKEN_NAME],
  },
  {
    // #36411: the recurring Bitwarden <-> 1Password reconcile,
    // hosted so no seat or laptop leg is load-bearing. Reads the
    // BWS machine token and the 1Password service-account token
    // over OIDC; the pass itself is op_bws_reconcile.py --apply.
    workflow: "op-bws-reconcile.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [BWS_ACCESS_TOKEN_NAME, OP_ACCESS_TOKEN_NAME],
  },
  {
    workflow: "fleet-delivery.yml",
    events: ["push", "workflow_dispatch", "schedule"],
    names: [BWS_ACCESS_TOKEN_NAME, OP_ACCESS_TOKEN_NAME],
  },
  {
    workflow: "fleet-self-release.yml",
    events: ["workflow_dispatch"],
    names: [BWS_ACCESS_TOKEN_NAME, OP_ACCESS_TOKEN_NAME],
  },
  {
    workflow: "fleet-two-secret-proof.yml",
    events: ["workflow_dispatch"],
    names: [BWS_ACCESS_TOKEN_NAME, OP_ACCESS_TOKEN_NAME],
  },
  {
    workflow: "vendor-sync.yml",
    events: ["workflow_dispatch", "schedule"],
    names: [GH_CLI_HOSTS_YML_NAME],
  },
  {
    workflow: "mcpx-auto-release.yml",
    events: ["push", "workflow_dispatch"],
    names: [
      FLEET_HOSTED_MCP_TOKEN_NAME,
      ID_NAV_SERVICE_TOKEN_NAME,
      FLEET_HOSTED_SECRETS_TOKEN_NAME,
      CF_DEPLOY_TOKEN,
      "atlas.search-worker-gate-token",
      "atlas.search-openchamber-client-token",
      "turso.platform-api-token-atlas-search",
      "turso.fleet-queue-rw-token",
      "turso.atlas-rw-token",
      "mcpx.id-key-vault-kek",
      "cloudflare.ai-router-token",
    ],
  },
  {
    workflow: "id-nav-auto-release.yml",
    events: ["push", "workflow_dispatch"],
    // CF_DEPLOY_TOKEN is here for the release's R2 bucket-ensure step
    // only: the GitHub-staged CLOUDFLARE_API_TOKEN is Workers-scoped
    // and cannot see R2, so the bucket list/create runs on the door
    // token (#34996). Deploys keep the staged token.
    names: [ID_NAV_SERVICE_TOKEN_NAME, CF_DEPLOY_TOKEN],
  },
];

/** GET /v1/secrets/actions/lookup — a GitHub Actions job may read
 * the secrets its grant names. Verify GitHub's signature, then bind
 * the job to a grant in ACTIONS_GRANTS (repository, workflow, ref
 * and event must all match), and serve only that grant's names.
 * One name answers in the original single-entry shape; several
 * names answer with an entries list. */
export interface DynamicOidcGrant {
  id: string;
  repo: string;
  workflow: string;
  ref: string;
  events: string[];
  mode: "read" | "write" | "mcp";
  names: string[];
  tools?: string[];
  scopes?: string[];
  description?: string;
  updated_at: string;
}

const GRANT_ID_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/i;
const GRANT_REPO_RE = /^[A-Za-z0-9._-]+\/(?:\*|[A-Za-z0-9._-]+)$/;
const GRANT_WORKFLOW_RE = /^(?:\*|[A-Za-z0-9._-]{1,128}\.ya?ml)$/;
const GRANT_REF_RE = /^refs\/heads\/(?:\*|[A-Za-z0-9._/-]{1,128})$/;
const GRANT_EVENT_RE = /^[a-z_]{1,40}$/;
const GRANT_SCOPE_RE = /^[a-z0-9][a-z0-9:._*-]{0,63}$/i;
const MAX_DYNAMIC_GRANTS = 128;

export function parseDynamicOidcGrant(raw: unknown): DynamicOidcGrant {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new FailClosed(400, "invalid_oidc_grant", "OIDC grant must be a JSON object");
  }
  const obj = raw as Record<string, unknown>;
  const id = typeof obj.id === "string" ? obj.id.trim() : "";
  if (!GRANT_ID_RE.test(id)) {
    throw new FailClosed(400, "invalid_oidc_grant", "grant id must match [a-z0-9][a-z0-9._-]{0,63}");
  }
  const repo = typeof obj.repo === "string" ? obj.repo.trim() : "";
  if (!GRANT_REPO_RE.test(repo) || repo.includes("..")) {
    throw new FailClosed(400, "invalid_oidc_grant", "repo must be owner/repo or owner/*");
  }
  const workflow = typeof obj.workflow === "string" ? obj.workflow.trim() : "";
  if (!GRANT_WORKFLOW_RE.test(workflow) || workflow.includes("..")) {
    throw new FailClosed(400, "invalid_oidc_grant", "workflow must be a .yml/.yaml filename or *");
  }
  const ref = typeof obj.ref === "string" && obj.ref.trim() ? obj.ref.trim() : "refs/heads/main";
  if (!GRANT_REF_RE.test(ref) || ref.includes("..")) {
    throw new FailClosed(400, "invalid_oidc_grant", "ref must be refs/heads/<branch> or refs/heads/*");
  }
  if (!Array.isArray(obj.events) || obj.events.length === 0 || obj.events.length > 16) {
    throw new FailClosed(400, "invalid_oidc_grant", "events must be a non-empty array of GitHub event names");
  }
  const events = [
    ...new Set(
      obj.events.map((e) => {
        if (typeof e !== "string" || !GRANT_EVENT_RE.test(e.trim())) {
          throw new FailClosed(400, "invalid_oidc_grant", `invalid event name: ${String(e)}`);
        }
        return e.trim();
      }),
    ),
  ];
  const mode = obj.mode === "write" ? "write" : obj.mode === "read" ? "read" : obj.mode === "mcp" ? "mcp" : null;
  if (!mode) {
    throw new FailClosed(400, "invalid_oidc_grant", "mode must be 'read', 'write', or 'mcp'");
  }
  let tools: string[] | undefined;
  if (obj.tools !== undefined) {
    if (!Array.isArray(obj.tools) || obj.tools.length > 64) {
      throw new FailClosed(400, "invalid_oidc_grant", "tools must be an array of at most 64 tool names");
    }
    tools = [
      ...new Set(
        obj.tools.map((t) => {
          if (typeof t !== "string" || !/^[a-z0-9][a-z0-9._:*-]{0,95}$/i.test(t.trim())) {
            throw new FailClosed(400, "invalid_oidc_grant", `invalid tool name: ${String(t)}`);
          }
          return t.trim();
        }),
      ),
    ];
  }
  let scopes: string[] | undefined;
  if (obj.scopes !== undefined) {
    if (!Array.isArray(obj.scopes) || obj.scopes.length > 32) {
      throw new FailClosed(400, "invalid_oidc_grant", "scopes must be an array of at most 32 scope names");
    }
    scopes = [
      ...new Set(
        obj.scopes.map((s) => {
          if (typeof s !== "string" || !GRANT_SCOPE_RE.test(s.trim())) {
            throw new FailClosed(400, "invalid_oidc_grant", `invalid scope name: ${String(s)}`);
          }
          return s.trim();
        }),
      ),
    ];
  }
  const hasMcpGrant = mode === "mcp" || Boolean(tools && tools.length > 0) || Boolean(scopes && scopes.length > 0);
  const rawNames = obj.names === undefined && hasMcpGrant ? [] : obj.names;
  if (!Array.isArray(rawNames) || rawNames.length > 64) {
    throw new FailClosed(400, "invalid_oidc_grant", "names must be an array of at most 64 secret names");
  }
  if (!hasMcpGrant && rawNames.length === 0) {
    throw new FailClosed(400, "invalid_oidc_grant", "names must be non-empty for read/write secret grants");
  }
  if (mode === "mcp" && !(tools && tools.length > 0) && !(scopes && scopes.length > 0)) {
    throw new FailClosed(400, "invalid_oidc_grant", "mcp grants require at least one tool or scope");
  }
  const names = [...new Set(rawNames.map((n) => checkedSecretName(typeof n === "string" ? n : null)))];
  const description =
    typeof obj.description === "string" && obj.description.trim() ? obj.description.trim().slice(0, 240) : undefined;
  return {
    id,
    repo,
    workflow,
    ref,
    events,
    mode,
    names,
    ...(tools ? { tools } : {}),
    ...(scopes ? { scopes } : {}),
    ...(description ? { description } : {}),
    updated_at: new Date().toISOString(),
  };
}

export async function loadDynamicOidcGrants(store: SecretsStore | undefined): Promise<DynamicOidcGrant[]> {
  if (!store) return [];
  const raw = await store.get(DYNAMIC_OIDC_GRANTS_KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? (parsed as DynamicOidcGrant[]) : [];
  } catch {
    return [];
  }
}

export function matchesDynamicOidcGrant(
  grant: DynamicOidcGrant,
  claims: Record<string, unknown>,
  mode: "read" | "write",
): boolean {
  if (grant.mode !== mode) return false;
  const repo = typeof claims.repository === "string" ? claims.repository : "";
  if (!repo) return false;
  if (grant.repo.endsWith("/*")) {
    const orgPrefix = grant.repo.slice(0, -1);
    if (!repo.startsWith(orgPrefix)) return false;
  } else if (repo !== grant.repo) {
    return false;
  }
  const ref = typeof claims.ref === "string" ? claims.ref : "";
  if (grant.ref === "refs/heads/*") {
    if (!ref.startsWith("refs/heads/")) return false;
  } else if (ref !== grant.ref) {
    return false;
  }
  const wfRef = typeof claims.workflow_ref === "string" ? claims.workflow_ref : "";
  if (grant.workflow === "*") {
    if (!wfRef.startsWith(`${repo}/.github/workflows/`)) return false;
  } else {
    const expectedPrefix = `${repo}/.github/workflows/${grant.workflow}@`;
    if (!wfRef.startsWith(expectedPrefix)) return false;
  }
  const eventName = typeof claims.event_name === "string" ? claims.event_name : "";
  return grant.events.includes(eventName);
}

export async function upsertDynamicOidcGrant(store: SecretsStore, raw: unknown): Promise<DynamicOidcGrant> {
  const grant = parseDynamicOidcGrant(raw);
  const existing = await loadDynamicOidcGrants(store);
  const next = existing.filter((g) => g.id !== grant.id);
  if (next.length >= MAX_DYNAMIC_GRANTS) {
    throw new FailClosed(400, "oidc_grant_limit", `cannot exceed ${MAX_DYNAMIC_GRANTS} dynamic OIDC grants`);
  }
  next.push(grant);
  next.sort((a, b) => a.id.localeCompare(b.id));
  await store.put(DYNAMIC_OIDC_GRANTS_KEY, JSON.stringify(next));
  return grant;
}

export async function deleteDynamicOidcGrant(store: SecretsStore, id: string): Promise<boolean> {
  const trimmed = id.trim();
  if (!GRANT_ID_RE.test(trimmed)) {
    throw new FailClosed(400, "invalid_oidc_grant", "invalid grant id");
  }
  const existing = await loadDynamicOidcGrants(store);
  const next = existing.filter((g) => g.id !== trimmed);
  if (next.length === existing.length) return false;
  await store.put(DYNAMIC_OIDC_GRANTS_KEY, JSON.stringify(next));
  return true;
}

export function listAllOidcGrantsPayload(dynamic: DynamicOidcGrant[]) {
  return {
    route: SECRETS_ROUTE_NAME,
    static_read: ACTIONS_GRANTS.map((g) => ({
      repo: ACTIONS_REPOSITORY,
      workflow: g.workflow,
      ref: "refs/heads/main",
      events: [...g.events],
      names: [...g.names],
    })),
    static_write: ACTIONS_WRITE_GRANTS.map((g) => ({
      repo: ACTIONS_REPOSITORY,
      workflow: g.workflow,
      ref: "refs/heads/main",
      events: [...g.events],
      names: [...g.names],
    })),
    dynamic,
  };
}

export async function handleOidcGrantsList(_req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const dynamic = await loadDynamicOidcGrants(store);
  return new Response(JSON.stringify(listAllOidcGrantsPayload(dynamic)), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

export async function handleOidcGrantsUpsert(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const grant = await upsertDynamicOidcGrant(store, await readJsonBody(req));
  return new Response(JSON.stringify({ route: SECRETS_ROUTE_NAME, grant }), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

export async function handleOidcGrantsDelete(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const id = new URL(req.url).searchParams.get("id") ?? "";
  const deleted = await deleteDynamicOidcGrant(store, id);
  return new Response(JSON.stringify({ route: SECRETS_ROUTE_NAME, id, deleted }), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

export async function handleActionsSecretsLookup(req: Request, deps: AuthDeps): Promise<Response> {
  const token = req.headers.get("authorization")?.match(/^Bearer ([^\s]+)$/i)?.[1];
  if (!token) throw new FailClosed(401, "missing_token", "a GitHub Actions OIDC bearer token is required");
  const claims = await validateRpToken(
    token,
    {
      issuer: ACTIONS_OIDC_ISSUER,
      audience: ACTIONS_OIDC_AUDIENCE,
      jwksUri: "https://token.actions.githubusercontent.com/.well-known/jwks",
    },
    deps.jwksFetcher ?? fetchJwksDefault,
    deps.now?.(),
  );
  const p = claims.raw;
  const staticGrant = ACTIONS_GRANTS.find(
    (g) =>
      p.repository === ACTIONS_REPOSITORY &&
      p.workflow_ref === `${ACTIONS_REPOSITORY}/.github/workflows/${g.workflow}@refs/heads/main` &&
      p.ref === "refs/heads/main" &&
      typeof p.event_name === "string" &&
      g.events.includes(p.event_name),
  );
  const dynamicGrants = deps.secretsStore ? await loadDynamicOidcGrants(deps.secretsStore) : [];
  const matchingDynamic = dynamicGrants.filter((g) => matchesDynamicOidcGrant(g, p, "read"));
  const allowedNames = new Set<string>([
    ...(staticGrant ? staticGrant.names : []),
    ...matchingDynamic.flatMap((g) => g.names),
  ]);
  if (!staticGrant && matchingDynamic.length === 0) {
    throw new FailClosed(403, "actions_identity_denied", "the GitHub Actions job is outside the secrets door policy");
  }
  const url = new URL(req.url);
  const requestedNames: string[] = [];
  for (const [k, v] of url.searchParams.entries()) {
    if (k === "name") {
      const trimmed = v.trim();
      if (trimmed) requestedNames.push(trimmed);
    } else if (k === "names") {
      for (const part of v.split(",")) {
        const trimmed = part.trim();
        if (trimmed) requestedNames.push(trimmed);
      }
    } else {
      throw new FailClosed(
        403,
        "secret_name_denied",
        "this GitHub Actions identity may read only its granted secret names",
      );
    }
  }
  const names = [...new Set(requestedNames)];
  if (names.length === 0 || names.some((n) => !allowedNames.has(n))) {
    throw new FailClosed(
      403,
      "secret_name_denied",
      "this GitHub Actions identity may read only its granted secret names",
    );
  }
  const store = requireStore(deps);
  const entries: { name: string; found: boolean; value?: string }[] = [];
  for (const name of names) {
    const value = await store.get(name);
    entries.push(value === null ? { name, found: false } : { name, found: true, value });
  }
  const body =
    entries.length === 1 ? { ...entries[0], route: SECRETS_ROUTE_NAME } : { route: SECRETS_ROUTE_NAME, entries };
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

interface SyncEntry {
  name: string;
  value: string;
}

interface SyncRequest {
  entries: SyncEntry[];
  deletes: string[];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Parse one sync body: { entries?: [{name, value}], delete?:
 * [name] }. Everything is validated before anything is written —
 * a malformed entry refuses the whole request, so the store never
 * carries a half-applied pass. */
export function parseSyncRequest(body: unknown): SyncRequest {
  if (!isRecord(body)) {
    throw new FailClosed(400, "secrets_sync_malformed", "sync body must be a JSON object");
  }
  const entries: SyncEntry[] = [];
  if (body.entries !== undefined) {
    if (!Array.isArray(body.entries)) {
      throw new FailClosed(400, "secrets_sync_malformed", "entries must be an array");
    }
    for (const raw of body.entries) {
      if (!isRecord(raw)) {
        throw new FailClosed(400, "secrets_sync_malformed", "each entry must be an object");
      }
      const name = checkedSecretName(raw.name);
      if (typeof raw.value !== "string" || raw.value.length === 0) {
        throw new FailClosed(400, "secrets_sync_malformed", `entry ${name} carries no value`);
      }
      if (new TextEncoder().encode(raw.value).byteLength > MAX_SECRET_VALUE_BYTES) {
        throw new FailClosed(400, "secrets_sync_malformed", `entry ${name} exceeds the value size cap`);
      }
      entries.push({ name, value: raw.value });
    }
  }
  const deletes: string[] = [];
  if (body.delete !== undefined) {
    if (!Array.isArray(body.delete)) {
      throw new FailClosed(400, "secrets_sync_malformed", "delete must be an array of names");
    }
    for (const raw of body.delete) {
      deletes.push(checkedSecretName(raw));
    }
  }
  if (entries.length + deletes.length === 0) {
    throw new FailClosed(400, "secrets_sync_malformed", "sync body names no entries and no deletions");
  }
  if (entries.length + deletes.length > MAX_SYNC_ENTRIES) {
    throw new FailClosed(400, "secrets_sync_malformed", `sync body exceeds the ${MAX_SYNC_ENTRIES}-entry cap`);
  }
  return { entries, deletes };
}

/** POST /v1/secrets/sync — the sync path's write side: the
 * vault-side writers keep the Cloudflare-side store current by
 * posting the entries they hold. The answer names what changed —
 * names only, never a value (#17180 acceptance 3's evidence
 * surface: the sync caller records this answer on the issue). */
export async function handleSecretsSync(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const request = parseSyncRequest(await readJsonBody(req));
  const written: string[] = [];
  for (const entry of request.entries) {
    await store.put(entry.name, entry.value);
    written.push(entry.name);
  }
  const deleted: string[] = [];
  for (const name of request.deletes) {
    if (await store.delete(name)) deleted.push(name);
  }
  return json({ route: SECRETS_ROUTE_NAME, written, deleted });
}

/** POST /v1/secrets/sync-managed — the recurring full-set sync
 * (#36355) that keeps this door current from Bitwarden without any
 * laptop in the loop. The producer posts the vault's whole
 * syncable set; the door upserts changed values only, deletes
 * solely names the previous managed manifest recorded and the new
 * set no longer carries (hosted-native entries are untouchable),
 * and records the new manifest. Circuit-breakers refuse a tiny
 * set or a mass delete whole, before anything is written. The
 * answer is names/counts only. */
export async function handleSecretsSyncManaged(req: Request, _ctx: CallerContext, deps: AuthDeps): Promise<Response> {
  const store = requireStore(deps);
  const request = parseSyncRequest(await readJsonBody(req));
  if (request.deletes.length > 0) {
    throw new FailClosed(
      400,
      "secrets_sync_malformed",
      "managed sync derives deletions from its manifest; delete is not accepted",
    );
  }
  if (request.entries.length < MIN_MANAGED_SYNC_ENTRIES) {
    throw new FailClosed(
      409,
      "managed_sync_too_small",
      `managed sync carries ${request.entries.length} entries, below the ${MIN_MANAGED_SYNC_ENTRIES} floor; refusing`,
    );
  }
  const current = new Set<string>();
  for (const entry of request.entries) {
    if (INTERNAL_KEYS.has(entry.name)) {
      throw new FailClosed(400, "secrets_sync_malformed", `entry ${entry.name} is a reserved door key`);
    }
    if (current.has(entry.name)) {
      throw new FailClosed(400, "secrets_sync_malformed", `duplicate entry ${entry.name}`);
    }
    current.add(entry.name);
  }
  let previous: string[] = [];
  // Manifest v2 carries a SHA-256 per managed name (#37270): the
  // recurring full-set sync used to KV-get every entry to spot
  // changes (~180k KV reads/7d on fleet-hosted-secrets). A hash
  // match against the manifest is the unchanged proof; only names
  // the manifest cannot vouch for (new, changed, or a legacy v1
  // names-only manifest) fall back to a per-entry get. Managed
  // names are owned by this sync — a value rewritten through
  // another route under a managed name is restored only when its
  // vault value next changes.
  let previousHashes: Record<string, string> = {};
  const rawManifest = await store.get(MANAGED_MANIFEST_KEY);
  if (rawManifest) {
    try {
      const parsed: unknown = JSON.parse(rawManifest);
      if (Array.isArray(parsed)) {
        previous = parsed.filter((n): n is string => typeof n === "string" && SECRET_NAME_RE.test(n));
      } else if (parsed && typeof parsed === "object") {
        const names = (parsed as { names?: unknown }).names;
        if (Array.isArray(names)) {
          previous = names.filter((n): n is string => typeof n === "string" && SECRET_NAME_RE.test(n));
        }
        const hashes = (parsed as { hashes?: unknown }).hashes;
        if (hashes && typeof hashes === "object") {
          for (const [name, hash] of Object.entries(hashes as Record<string, unknown>)) {
            if (SECRET_NAME_RE.test(name) && typeof hash === "string") previousHashes[name] = hash;
          }
        }
      }
    } catch {
      previous = [];
      previousHashes = {};
    }
  }
  const deletes = previous.filter((n) => !current.has(n) && !MANAGED_DELETE_PROTECTED.has(n));
  if (
    deletes.length > MAX_MANAGED_SYNC_DELETES ||
    (previous.length > 0 && deletes.length > Math.ceil(previous.length / 5))
  ) {
    throw new FailClosed(
      409,
      "managed_sync_delete_cap",
      `managed sync would delete ${deletes.length} of ${previous.length} managed names; refusing`,
    );
  }
  const written: string[] = [];
  let unchanged = 0;
  const hashes: Record<string, string> = {};
  for (const entry of request.entries) {
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(entry.value));
    const hash = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
    hashes[entry.name] = hash;
    if (previousHashes[entry.name] === hash) {
      unchanged += 1;
      continue;
    }
    const existing = await store.get(entry.name);
    if (existing === entry.value) {
      unchanged += 1;
    } else {
      await store.put(entry.name, entry.value);
      written.push(entry.name);
    }
  }
  const deleted: string[] = [];
  for (const name of deletes) {
    if (await store.delete(name)) deleted.push(name);
  }
  const manifest = JSON.stringify({ v: 2, names: [...current].sort(), hashes });
  if (manifest !== rawManifest) await store.put(MANAGED_MANIFEST_KEY, manifest);
  return json({
    route: SECRETS_ROUTE_NAME,
    written,
    unchanged,
    deleted,
    managed: current.size,
  });
}

/** Explicit write grants for POST /v1/secrets/actions/sync.
 * Separate from read-only ACTIONS_GRANTS; pinned to refs/heads/main.
 * Deletions are refused through this route. */
const ACTIONS_WRITE_GRANTS: ActionsGrant[] = [
  {
    workflow: "pm-service-deploy.yml",
    events: ["push", "workflow_dispatch"],
    names: [
      "pm-service.access-aud",
      "pm-service.access-owner-emails",
      "pm-service.mcpx-management",
      "pm-service.mcpx-owner-account",
      "pm-service.mcpx-owner-binding",
      "pm-service.mcpx-owner-sub",
    ],
  },
  {
    workflow: "fleet-hosted-deploy.yml",
    events: ["push", "workflow_dispatch"],
    names: [FLEET_HOSTED_HOSTS_TOKEN_NAME, TURSO_TELEMETRY_URL_NAME, TURSO_TELEMETRY_TOKEN_NAME],
  },
  {
    workflow: "cf-worker-versions-release.yml",
    events: ["workflow_dispatch"],
    names: [FLEET_HOSTED_HOSTS_TOKEN_NAME, TURSO_TELEMETRY_URL_NAME, TURSO_TELEMETRY_TOKEN_NAME],
  },
  {
    workflow: "id-explorer-deploy.yml",
    events: ["push", "workflow_dispatch"],
    names: [...ROC_PROVENANCE_SIGNING_NAMES],
  },
];

/** POST /v1/secrets/actions/sync — a GitHub Actions job on
 * refs/heads/main matching ACTIONS_WRITE_GRANTS may write only its
 * granted secret names. Returns names only, never values. */
export async function handleActionsSecretsSync(req: Request, deps: AuthDeps): Promise<Response> {
  const token = req.headers.get("authorization")?.match(/^Bearer ([^\s]+)$/i)?.[1];
  if (!token) throw new FailClosed(401, "missing_token", "a GitHub Actions OIDC bearer token is required");
  const claims = await validateRpToken(
    token,
    {
      issuer: ACTIONS_OIDC_ISSUER,
      audience: ACTIONS_OIDC_AUDIENCE,
      jwksUri: "https://token.actions.githubusercontent.com/.well-known/jwks",
    },
    deps.jwksFetcher ?? fetchJwksDefault,
    deps.now?.(),
  );
  const p = claims.raw;
  const staticGrant = ACTIONS_WRITE_GRANTS.find(
    (g) =>
      p.repository === ACTIONS_REPOSITORY &&
      p.workflow_ref === `${ACTIONS_REPOSITORY}/.github/workflows/${g.workflow}@refs/heads/main` &&
      p.ref === "refs/heads/main" &&
      typeof p.event_name === "string" &&
      g.events.includes(p.event_name),
  );
  const dynamicGrants = deps.secretsStore ? await loadDynamicOidcGrants(deps.secretsStore) : [];
  const matchingDynamic = dynamicGrants.filter((g) => matchesDynamicOidcGrant(g, p, "write"));
  const allowedNames = new Set<string>([
    ...(staticGrant ? staticGrant.names : []),
    ...matchingDynamic.flatMap((g) => g.names),
  ]);
  if (!staticGrant && matchingDynamic.length === 0) {
    throw new FailClosed(
      403,
      "actions_identity_denied",
      "the GitHub Actions job is outside the secrets door write policy",
    );
  }
  const request = parseSyncRequest(await readJsonBody(req));
  if (request.deletes.length > 0) {
    throw new FailClosed(403, "secret_delete_denied", "GitHub Actions OIDC may not delete secrets");
  }
  if (request.entries.some((e) => !allowedNames.has(e.name))) {
    throw new FailClosed(
      403,
      "secret_name_denied",
      "this GitHub Actions identity may write only its granted secret names",
    );
  }
  const store = requireStore(deps);
  const written: string[] = [];
  for (const entry of request.entries) {
    await store.put(entry.name, entry.value);
    written.push(entry.name);
  }
  return new Response(JSON.stringify({ route: SECRETS_ROUTE_NAME, written, deleted: [] }), {
    status: 200,
    headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
  });
}

function matchesGrantIdentity(grant: DynamicOidcGrant, claims: Record<string, unknown>): boolean {
  const repo = typeof claims.repository === "string" ? claims.repository : "";
  if (!repo) return false;
  if (grant.repo.endsWith("/*")) {
    const orgPrefix = grant.repo.slice(0, -1);
    if (!repo.startsWith(orgPrefix)) return false;
  } else if (repo !== grant.repo) {
    return false;
  }
  const ref = typeof claims.ref === "string" ? claims.ref : "";
  if (grant.ref === "refs/heads/*") {
    if (!ref.startsWith("refs/heads/")) return false;
  } else if (ref !== grant.ref) {
    return false;
  }
  const wfRef = typeof claims.workflow_ref === "string" ? claims.workflow_ref : "";
  if (grant.workflow === "*") {
    if (!wfRef.startsWith(`${repo}/.github/workflows/`)) return false;
  } else {
    const expectedPrefix = `${repo}/.github/workflows/${grant.workflow}@`;
    if (!wfRef.startsWith(expectedPrefix)) return false;
  }
  const eventName = typeof claims.event_name === "string" ? claims.event_name : "";
  return grant.events.includes(eventName);
}

/**
 * Match a dynamic OIDC grant for MCP/Git token exchange.
 * Any grant with explicit `tools` or `scopes` (regardless of `mode`) can authorize
 * matching MCP/Git operations.
 */
export function matchesDynamicOidcGrantForMcp(grant: DynamicOidcGrant, claims: Record<string, unknown>): boolean {
  const hasTools = Boolean(grant.tools && grant.tools.length > 0);
  const hasScopes = Boolean(grant.scopes && grant.scopes.length > 0);
  if (!hasTools && !hasScopes) return false;
  return matchesGrantIdentity(grant, claims);
}

/**
 * Derive canonical MCPX scopes from granted tool names/patterns when a grant omits
 * explicit `scopes`. Delegates to the shared canonical AuthZ contract so all 29
 * MCPX scopes (including all 15 `fleet:*` scopes) stay in parity.
 */
export function deriveScopesFromTools(tools: readonly string[]): string[] {
  return deriveScopesFromToolPatterns(tools);
}

function capabilityMatchesPattern(pattern: string, target: string): boolean {
  if (pattern === "*" || pattern === target) return true;
  if (pattern.endsWith(".*")) return target.startsWith(pattern.slice(0, -1));
  if (pattern.endsWith(":*")) return target.startsWith(pattern.slice(0, -1));
  return false;
}

/**
 * POST /v1/oidc/verify — service-authenticated endpoint used by `mcpx` to verify a
 * GitHub Actions OIDC JWT and resolve the exact granted MCP scopes/tools/repo.
 * Accepts audience `https://mcpx.security.cab` (preferred) or `fleet-secrets-turso-admin`.
 */
export async function handleOidcVerifyForMcp(req: Request, _caller: CallerContext, deps: AuthDeps): Promise<Response> {
  const parsed = await readJsonBody(req);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  const body = parsed as Record<string, unknown>;
  const oidcJwt = typeof body.oidc_jwt === "string" ? body.oidc_jwt.trim() : "";
  if (!oidcJwt) {
    throw new FailClosed(401, "missing_token", "oidc_jwt is required");
  }

  const jwksFetcher = deps.jwksFetcher ?? fetchJwksDefault;
  const nowMs = deps.now?.();
  let claims;
  try {
    claims = await validateRpToken(
      oidcJwt,
      {
        issuer: ACTIONS_OIDC_ISSUER,
        audience: MCPX_OIDC_AUDIENCE,
        jwksUri: "https://token.actions.githubusercontent.com/.well-known/jwks",
      },
      jwksFetcher,
      nowMs,
    );
  } catch (err) {
    if (err instanceof FailClosed && (err.status === 401 || err.status === 403)) {
      // Allow fallback to the existing fleet-secrets-turso-admin audience.
      claims = await validateRpToken(
        oidcJwt,
        {
          issuer: ACTIONS_OIDC_ISSUER,
          audience: ACTIONS_OIDC_AUDIENCE,
          jwksUri: "https://token.actions.githubusercontent.com/.well-known/jwks",
        },
        jwksFetcher,
        nowMs,
      );
    } else {
      throw err;
    }
  }

  const p = claims.raw;
  const dynamicGrants = deps.secretsStore ? await loadDynamicOidcGrants(deps.secretsStore) : [];
  const matching = dynamicGrants.filter((g) => matchesDynamicOidcGrantForMcp(g, p));
  if (matching.length === 0) {
    throw new FailClosed(
      403,
      "oidc_grant_not_found",
      "no dynamic OIDC grant authorizes MCP/Git access for this workflow",
    );
  }

  const grantedTools = new Set<string>();
  const grantedScopes = new Set<string>();
  for (const g of matching) {
    for (const t of g.tools ?? []) grantedTools.add(t);
    for (const s of g.scopes ?? []) grantedScopes.add(s);
    if ((!g.scopes || g.scopes.length === 0) && g.tools && g.tools.length > 0) {
      for (const s of deriveScopesFromTools(g.tools)) grantedScopes.add(s);
    }
  }

  let effectiveScopes = [...grantedScopes];
  let effectiveTools = [...grantedTools];

  if (Array.isArray(body.requested_scopes) && body.requested_scopes.length > 0) {
    const reqScopes = body.requested_scopes
      .filter((s): s is string => typeof s === "string" && s.trim().length > 0)
      .map((s) => s.trim());
    effectiveScopes = reqScopes.filter((s) => grantedScopes.has(s) || grantedScopes.has("*"));
    if (effectiveScopes.length === 0) {
      throw new FailClosed(403, "oidc_scope_denied", "none of the requested scopes are granted to this workflow");
    }
  }
  if (Array.isArray(body.requested_tools) && body.requested_tools.length > 0) {
    const reqTools = body.requested_tools
      .filter((t): t is string => typeof t === "string" && t.trim().length > 0)
      .map((t) => t.trim());
    effectiveTools = reqTools.filter((t) => [...grantedTools].some((pat) => capabilityMatchesPattern(pat, t)));
    if (effectiveTools.length === 0) {
      throw new FailClosed(403, "oidc_tool_denied", "none of the requested tools are granted to this workflow");
    }
  }

  const repository = typeof p.repository === "string" ? p.repository : "";
  const fullClaims = freezeOidcClaims(p) ?? {};
  return new Response(
    JSON.stringify({
      ok: true,
      issuer: typeof p.iss === "string" && p.iss.trim() ? p.iss : ACTIONS_OIDC_ISSUER,
      sub: typeof p.sub === "string" ? p.sub : "",
      repository,
      workflow_ref: typeof p.workflow_ref === "string" ? p.workflow_ref : "",
      ref: typeof p.ref === "string" ? p.ref : "",
      event_name: typeof p.event_name === "string" ? p.event_name : "",
      run_id: typeof p.run_id === "string" ? p.run_id : "",
      actor: typeof p.actor === "string" ? p.actor : "",
      oidc_claims: fullClaims,
      grant_ids: matching.map((g) => g.id),
      scopes: effectiveScopes,
      tools: effectiveTools,
      repos: repository ? [repository] : [],
    }),
    {
      status: 200,
      headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
    },
  );
}
