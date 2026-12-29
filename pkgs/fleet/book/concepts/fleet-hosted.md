# The hosted edition: fleet-hosted

<!-- id: fleet-hosted since: pre-release -->

`fleet-hosted` is a Cloudflare Worker (`pkgs/fleet/hosted-worker/`,
TypeScript, package name `fleet-hosted`, version `0.1.0`) that is the
hosted peer of the native fleet binary. It is component C of the
hosted-editions epic #9078, designed in #9081 (design record
`doc/2026-11-22T14-28-45Z_design_fleet-tool-workers-edition`, §3.1). One
Worker puts thirteen front doors over one shared auth/tenancy plumbing
layer, plus a session registry: the five doors of the original design
set — **stamping, query, queue, ingestion, sync** — and eight added
since: **bridge** (#14373) and **kv-upload** (#13318, both covered by
their own section in this chapter below), **kv** (#13316, covered by
the kv reference chapter), **secrets** (#17180, covered by its own
section in this chapter below), **decisions** (#18224, covered by
its own section in this chapter below), **feed** (#18229, covered by
its own section in this chapter below), **actions-exec** (#18230,
covered by its own section in this chapter below), and
**mcp-tools** (#32235, covered by its own section in this chapter
below). The door inventory of record is `HOSTED_DOORS` in
`src/capabilities.ts`, mirrored by the `/health` door list. Work enqueued at the hosted queue door is claimed at the native
door and vice versa, because both editions speak the same broker
protocol over (backends intended to be) the same stores.

The edition-parity rule runs through the whole package: the same
checks, the same envelopes and the same id formats in both editions.
Where the hosted edition deliberately diverges, the divergence is
named in the code and in this chapter — the queue door's refusal of
anonymous claims is the one deliberate case.

**Status, stated plainly (2026-11-25): deployed and in service —
the queue door live, the other doors failing closed.** The first
production deployment landed with #14870 (the #14866 queue slice) via
Cloudflare versions. The platform registry
(`pm-stack/platform/workers.json`) records `state: "in service"`,
`deploy: "actions"` (workflow `cf-worker-versions-release.yml`) and
the address `https://fleet-hosted.developing-today.workers.dev`, and
the package's own `wrangler.toml` header now records the deployment
and its posture: the queue door runs on the `QUEUE_D1` binding (the
D1 queue store of #14868, over the fleet-queue D1 database), while
the other doors' production wiring (RP issuer, tenancy DB, GitHub
App material) is still owned elsewhere — absent that config they
fail closed. The package documentation's phrase "every door is live"
is true of the code — `/capabilities` reports all thirteen `HOSTED_DOORS` entries
`state: "live"` (including `actions-exec` for the five public runner
`/actions-exec-*` routes, while its seat-side routes ride on the `queue` door)
and an in-process smoke run answers the acceptance
checks end to end — and, since 2026-11-25, true of the service for
the queue door only. This chapter follows the code, the config and
the registry, not the shorter phrase (disagreement D35 in the survey
record for programme #13900).

## The plumbing layer

Every non-public route runs the same pipeline, in this order: route
match (an unmatched path is a 404 that advertises nothing) →
authenticate (401/403/503) → caller-tenancy assertion (a cross-tenant
assertion is a 403) → service-token route scope (403) → handler.

Three caller kinds share one Bearer credential form:

| Caller kind | Credential                                                                                                                          | What caps it                                                                 |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `rp`        | A #9077 relying-party token: a JWS validated against the provider JWKS (WebCrypto, RS256/ES256), then issuer, audience and lifetime | The tenancy mapping for its subject                                          |
| `agent`     | An RP token carrying the #1253 agent role                                                                                           | Its lane and session claims are required, and cap what the caller may assert |
| `service`   | An opaque per-caller service token recorded in the tenancy plane, looked up by SHA-256                                              | The named doors its scope lists                                              |

A validated subject maps to a tenancy account keyed by its minted
`binding_id` — 32 lowercase hex characters, the component E / #2258
contract — never by an email address or a provider subject. An
unmapped or inactive subject fails closed. An `x-binding-id` or
`x-tenancy-binding` header that disagrees with the credential is
refused as a cross-tenant attempt. A per-user Turso database
credential (the libsql access-claim shape) presented as service auth
is refused with its own code, `data_plane_credential_refused` — design
§3.3 rule 3: a data-plane credential is never a service credential.

Configuration is by name only. The environment names are verified in
`src/config.ts` (`HostedEnv`): `VERSION` (stamped per deploy by
`cf-worker-versions-release.yml` and reported by `/version`, #15793),
`RP_ISSUER`, `RP_AUDIENCE` (declared in `[vars]` in `wrangler.toml`
alongside `DECISION_EVENTS_WEBHOOK_URL`, value `fleet-hosted`),
`RP_JWKS_URI`, `DECISION_EVENTS_WEBHOOK_SECRET` (#18231),
`TENANCY_FIXTURE_JSON`, `TENANCY_EXTRA_JSON` (the additive tenancy
source: records issued after the primary fixture — per-caller service
tokens above all — consulted after it, the primary winning on a key
collision, so issuance and revocation never rewrite the primary),
`TENANCY_EXTRA_2_JSON` (the second additive source, #17141: records
issued from the secrets-door deployment on — a new
issuance generation opens a new source rather than rewriting an
older one whose full contents cannot be read back),
`TENANCY_EXTRA_3_JSON` through `TENANCY_EXTRA_7_JSON` (later additive
tenancy sources in `src/config.ts`, consulted in order after `TENANCY_EXTRA_2_JSON`),
`TENANCY_D1` (authoritative D1 binding for KV tenancy/membership checks),
`FLEET_CONFIG_D1` (authoritative fleet-config D1 binding containing `ainventory_sources`),
`STAMP_SIGNING_KEY_PKCS8`,
`STAMP_SIGNING_KEY_ID`, `STAMP_VERIFY_KEYS_JSON`, `GITHUB_APP_ID`,
`GITHUB_APP_PRIVATE_KEY_PKCS8`, `GITHUB_APP_INSTALLATION_IDS`,
the secondary/tertiary/personal GitHub pool legs (`GITHUB_APP_DEVTODAY_ID`,
`GITHUB_APP_DEVTODAY_PRIVATE_KEY_PKCS8`, `GITHUB_APP_DEVTODAY_INSTALLATION_IDS`,
`GITHUB_APP_BACKUP_ID`, `GITHUB_APP_BACKUP_PRIVATE_KEY_PKCS8`,
`GITHUB_APP_BACKUP_INSTALLATION_IDS`, `GITHUB_PERSONAL_TOKEN`,
`GITHUB_PERSONAL_HOSTS_YML`, `GITHUB_POOL_ORDER`; #32361, #13310),
`GITHUB_WEBHOOK_SECRET`, `INGESTION_REPOS`, `METADATA_DB_ID`,
`QUEUE_DB_ID`, `DIRECT_READ_SIGNING_KEY_PKCS8`,
`DIRECT_READ_SIGNING_KEY_ID`, `DIRECT_READ_VERIFY_KEYS_JSON`,
`DIRECT_READ_MAX_TTL_SECONDS` (default 3600), `REHOST_BASE_URL`
(#32234 replica freshness API base URL, default `https://git.security.cab`),
and the `mcp-tools` ceilings `MCP_ALLOWED_REPOS` and
`MCP_SERVICE_POLICIES_JSON` (#32235). Malformed key material
parses to null and the dependent path fails closed; it never falls
open.

## The original five doors

The five doors of the original design set, in the order the design
record names them. The eight later doors are covered below the five:
secrets, decisions, feed, actions-exec, bridge/kv-upload, and mcp-tools
in their own sections in this chapter, and kv by the kv reference chapter.

### Stamping — the hosted world's only stamping authority

`POST /v1/stamps` (#12585) parses the caller's pm-metadata block — a
malformed block refuses the create — stamps every fleet-owned
provenance field from service sources only, signs the provenance
(#12586, Ed25519), creates the GitHub item through the App
installation-token rotation point, and inserts the full record in the
same request. Signing is refused _before_ any GitHub write when the
signing material is unconfigured (503). A create whose database insert
failed is not failed back to the caller: the response reports
`metadata_inserted: false`, and the ingestion check below heals it.

GitHub writes go through the fleet App installation-token rotation
(`AppRotationGitHubWriter`, #12585) when App material is configured:
a rate-limit or permission refusal fails over to the next
installation, the native #8887 rule. Without App material, writes go
through a fixture writer — one of the seams listed below.

### Query

The query door (#12587) answers `GET|POST /v1/query`: it lists and
filters issues and pull requests by Metadata fields from the metadata
store, tenancy-scoped. GitHub is the fallback for fields an item has
not been ingested with yet; the fallback scan is bounded at 10 pages
of 100 per repo. Where the stored record and the item body diverge,
the divergence is reported and the body wins.

### Queue

The queue door (#12589) answers 51 verb routes under
`POST /v1/queue/<verb>` — validate, enqueue, claim, lane, bind,
heartbeat, checkpoint, park, release, wake, block, unblock,
dep-recheck, cancel, fail, complete, list, show, timeline, health,
revive, events-append, events-seen, events-count, events-prune,
events-list, outbox-list, outbox-metrics, meta, staleness,
needs-user, signal-count, lane-share-rows, note-add, note-edit,
note-remove, note-list, link-add, link-remove, link-list, repair,
manual-only-update, reprioritize, quarantine-recheck,
time-recheck, resume-update, resolution-backfill,
and the merge-intent stack family (stack-record,
stack-list, stack-transition, stack-restack, #18276) — plus the eight actions-exec routes covered by their
own section below and four fallback-claim routes under
`POST /v1/queue/fallback/`
(status, claim, heartbeat, release). It answers the broker envelope
at HTTP 200 exactly as the native broker does, and stamps the caller's
credential-resolved `binding_id` into every event detail as claim
provenance. The one deliberate divergence from the native broker: the
hosted door requires authentication and refuses anonymous claims.

### Ingestion — one check, two triggers

The ingestion door (#12590; design §7.3, #9060 §16) is the hosted half
of ingestion; native ingestion (#9076) is the peer, and both run _the
same check_. The check reads the item fresh through the GitHub item
source — never the delivery payload's copy — parses its pm-metadata
block, and inserts or refreshes the database record keyed on the item
under the block's own stamped tenancy. A block-less item gets an
ascertained block (its parent taken from its `primary-parent/<slug>`
label, its provenance signed when the service holds stamp material),
stored and written back where the fleet has write access. Metadata
that stays insufficient is forwarded as one deduped repo-task/v1
triage packet per item.

Two triggers run that one check:

1. **The webhook route.** `POST /v1/ingestion/github` is public at the
   router — GitHub deliveries carry no fleet credential — and the
   handler authenticates each delivery itself, by the
   `X-Hub-Signature-256` HMAC-SHA256 over the raw body, before any
   parsing. An unconfigured webhook secret is a 503 and an unverified
   signature a 401, both before parsing; out-of-scope events are
   acknowledged 200 as ignored.
2. **The sweeper.** `POST /v1/ingestion/sweep` behind the normal
   plumbing re-scans the configured repo scope
   (`INGESTION_REPOS`) to catch listener misses. A `scheduled`
   handler used to run the same sweep on a cron trigger
   (`*/15 * * * *`); it is retired (C2-S4, #17079; design D8 —
   it ran inert, its scope never populated in production), and
   that trigger is gone. The one cron trigger the Worker
   declares now is the feed builder's (`*/5 * * * *`, #20764;
   see The feed door, below) — not a revival of the sweep,
   which stays an on-demand door only.

The check is idempotent by construction: duplicate deliveries
converge on one database row and at most one triage task, and a create
that reported `metadata_inserted: false` at the stamping door is
healed by the first check that sees the item.

Two operator surfaces complete the #9074 remainder (#14312). A
**backfill** (`POST /v1/ingestion/backfill`) is the sweeper's whole-
scope pass with a recorded run: the run record — scope, the check's
counts in/out, and every per-item failure named — is stored as the
sweep completes and read back via `GET /v1/ingestion/backfill/runs`,
so a re-run over an unchanged store is a recorded no-op (0 inserted /
0 refreshed), not a claim. A **divergence report** (`POST
/v1/ingestion/divergence`) is the aggregate counterpart of the query
door's per-result divergence finding: over the scope it compares
every item's body block against the database and names three classes
with counts — `missing_row` (an item with no row), `stale_field` (a
row whose body block differs, naming the top-level fields, or
`pm_meta_block` when the block was removed or no longer parses), and
`orphan_row` (a row whose item is gone from GitHub, visible only
through the store's cross-tenancy repo seam). The report heals
nothing; the backfill is the heal. The CLI reaches both as
`fleet-hosted backfill [--repo <owner/name>]...`, `backfill runs`,
and `divergence [--repo <owner/name>]...`.

### Sync

The sync door (#12591) answers `POST /v1/sync/project` and
`POST /v1/sync/queue-github`: it hosts project-reconcile's write set
and the named queue/GitHub flows, as marker-checked posts and serial
operations. The package README's skeleton-era table still describes
these routes as stubs answering `501 not_implemented`; the code
disagrees — `src/capabilities.ts` marks the door live and
`src/routes/sync.ts` implements it — and this chapter follows the
code (disagreement D31).

## The secrets door

The secrets door (#17180, `src/secrets-door.ts`,
`src/routes/secrets.ts`) is the `secrets` domain's hosted front door,
added after the five doors above. `GET /v1/secrets/lookup?name=<name>`
answers a by-name lookup from the Cloudflare-side store and names its
route (`cloudflare-secrets-door`) in the answer; `POST /v1/secrets/sync`
is the sync path's write side, keeping that store current from the
vaults — sync answers name entries only, never a value. The door has
its own service-token scope: a token scoped to `secrets` only, recorded
through the tenancy plane's additive sources (#17074; the secrets-door
token itself sits in the second additive source, #17141); a token scoped to
any other door is refused here, and a secrets-scoped token is refused
at every other door. The store is the `SECRETS_KV` namespace binding
when declared, else the fixture store (local/dev semantics); with no
store wired the door answers 503. Wiring the native fleet-secrets
chain through this door is #17181.

## The decisions door

The decisions door (#18224, `src/decisions-door.ts`,
`src/d1-decisions-store.ts`, `src/routes/decisions.ts`) is the hosted
producer path for Decision Sets v2 (#9335), added after the secrets
door. Decision-set submits otherwise run only through the laptop PM
aggregator, so a set could not be raised — and no set page link
issued — while the laptop leg was down; this door is that gap's fix,
a first slice of the #14866 programme. `POST /v1/decisions/sets`
accepts the aggregator's own submit envelope and validates it with a
mirror of the aggregator's validator: create is idempotent on setId
(exactly one `set.created` event per fresh set — the one
push-equivalent), and `--refresh` replaces a standing set's contents
while preserving its token and pageUrl and carrying resolutions over
by qid. `GET /v1/decisions/sets/<setId>` reads a set back;
`GET /v1/decisions/feed` answers every stored resolution in the
fleet feed's `decisionResolutions[]` record shape, so the ledger
pipeline can source door sets laptop-free; `POST
/v1/decisions/sets/<setId>/retire` closes a set without deleting it.
The set page itself is served by the door — `GET
/decisions/<setId>?t=<token>` and its answers endpoint are public
routes whose authority is the set's per-set token, the aggregator
page's own trust model; answers recorded there land as resolutions
in the door store, first resolution wins. The door has its own
service-token scope: a token scoped to `decisions` only, recorded in
the third additive tenancy source (#18224); a token scoped to any
other door is refused here, and a decisions-scoped token is refused
at every other door. The store is namespaced `decisions_*` tables in
the `QUEUE_D1` binding's database when declared (the #15456
precedent — no new binding), else the fixture store (local/dev
semantics); with no store wired the door answers 503. The seat-side
client is `decisions-cli.ts` in the package, with resolution order
local aggregator → this door → laptop. The pending-questions job's
submit step is wired through the client as its fallback (the laptop
submit stays primary), and the door publishes door-set definitions
and their `set.created` events to the decision-events pipeline —
both landed as the #18231 follow-ups to #18224. The publishing
leg's webhook URL is a plain var and its shared secret a Worker
secret; the calls ride the `DECISION_EVENTS` service binding,
because a Worker's public fetch to another Worker's workers.dev
URL in the same account never reaches it.

## The feed door

The feed door (#18229, `src/feed-door.ts`, store on the `FEED_KV`
KV namespace binding when declared) serves the one published
fleet-feed consumer projection — `{generatedAt, answers,
decisionResolutions, sections}` — that off-laptop consumers read.
Until 2026-12-08 its only producer was the laptop PM aggregator:
its collector assembled the document from laptop-local sources
and published it beside its local write, so with the laptop leg
down the door went stale or stayed absent. The hosted feed
builder (#20764, `src/feed-builder.ts`, the producer half of the
#14866 Cloudflare-first cutover) is the Cloudflare-side producer
for the projection's hosted-owned sections. On the Worker's one
cron trigger (`*/5 * * * *` — the collector's own cadence, declared
in `wrangler.toml`) its scheduled handler regenerates the
projection from hosted state: `decisionResolutions` is built
fresh from the decisions door's D1 store (the door is the store
of record for door-raised sets, so its record wins a
`setId`:`qid` collision with a carried record), the `decisions`
and `feed-hosted` sections are restamped fresh, and the sections
the builder owns no hosted source for — `answers`,
`decisionDrafts`, the remaining sections — are carried from the
stored projection verbatim, never edited and never invented.
The built projection is validated through the feed door's own
`parseFeedPublish` before anything is written, so the builder
can never park a document the door itself would refuse; with no
decisions store or no feed store wired the build refuses and
the scheduled handler logs and skips — fail closed, never a
partial write.

The feed door also serves the read-only `GET /v1/feed/ainventory-sources`
route (`src/routes/ainventory.ts`, `src/ainventory-sources.ts`, #17051)
backed by the `FLEET_CONFIG_D1` binding (`fleet-config` D1, `ainventory_sources`).
It requires an authenticated caller on the `feed` door, rejects any query
string with `400 unsupported_query`, and returns
`{ route: "fleet-config-ainventory-sources", batches }`. When `FLEET_CONFIG_D1`
is unbound it fails closed with `503 ainventory_source_store_not_configured`,
and on D1 read or schema errors it fails closed with
`503 ainventory_source_read_failed`.

## The actions-exec door

The actions-exec door (#18230, `src/actions-exec.ts`,
`src/actions-exec-store.ts`, `src/d1-actions-exec-store.ts`,
`src/routes/actions-exec.ts`) is the hosted peer of the native
broker's Actions exec engine (#13774): live, short-lived exec
sessions inside GitHub Actions runners, served without the native
broker — the last native-only verb family of the #18230 queue-door
audit. The seat half rides the queue door: `POST
/v1/queue/actions-exec-<verb>` for open, bind, command, stream,
renew, extend-request, extend-decide and close, behind the same
tenancy pipeline as every queue verb (the client mirror
`HOSTED_QUEUE_VERBS` carries the eight names, so a door-first seat
reaches them without the native leg). The agent half is a public
door at the Worker root — `POST /actions-exec-register`, `-poll`,
`-io`, `-result`, `-close` — because that is where the seat's
`broker_url` points the runner: the handler takes the job's GitHub
OIDC JWT from the `X-Agent-Token` header only (a body `_oidc_jwt`
is discarded, never honored), and each verb verifies it against
GitHub's JWKS and binds its repository / workflow / run claims to
the session row before acting, the native broker's contract kept
exactly. Session state lives in the engine's own three tables
(`actions_exec_sessions` / `actions_exec_commands` /
`actions_exec_io`) in the `QUEUE_D1` binding's database — no new
binding — created lazily by the D1 store; absent the binding the
in-memory fixture stands in (local/dev semantics). The tiered
extension policy is the native ladder unchanged (tier 1 auto,
tier 2 deny-window with silence approving at settle, tier 3
manual), and the extension alert body is a verbatim port of the
native builder, raised by the queue route when the deployment
configures the PM alerts intake (URL + the by-name intake token);
unconfigured, no raise — the intake endpoint itself is still
laptop-hosted, and wiring a hosted intake is the recorded
follow-up on #18230. The signed decide form (#14043 S1) verifies
against the apply key installed as a Worker secret (by-name
`pm-aggregator.actions-exec-apply-key`); until it is installed the
signed form refuses as unavailable and seat decides carry the
flow, as they do at the native broker when its resolver is down.

## The bridge and kv-upload doors

The bridge door (#14373, `src/routes/bridge.ts`, engine
`src/bridge.ts`) is the PM stack's hosted path to the message bridge,
over the same service binding and PM credential the console's edge
Worker uses, so the PM service API and the console share one send
path. `POST /v1/bridge/send` takes `{to, body, kind?}` — one message
or command to an agent, a group, or all — delivered by the bridge as
`service:pm-stack`, with no machine relaying it. `GET /v1/bridge/agents`
answers the registered agents, read at the edge, and
`GET /v1/bridge/messages` (`?limit=&order=`) answers the fleet message
log. Every handler refuses 503 before parsing when the binding or the
credential is unconfigured, like every door's missing dependency.

The kv-upload door (#13318, `src/routes/kv.ts`, engine
`src/kv-blobs.ts`) is the blob plane beside the kv pipeline door.
`PUT /v1/kv/blobs` (query naming registry, namespace, scope,
jurisdiction, tier, digest and length; the value's exact bytes as the
body) stages the body while its length and BLAKE3-256 are recomputed,
refuses a mismatch (422 `blob_length_mismatch` /
`blob_digest_mismatch`), and publishes the verified bytes to the
partition's content key — deduplicated, never crossing a
(jurisdiction, tier) partition — before central records the object as
published; only the client's publish-CAS then points a key's value at
the blob. The pusher authenticates with an RP/agent JWT or a service
token scoped to the `kv-upload` door, and may only push into a
namespace scope it could write a row in. `POST /v1/kv/blobs/capability`
mints a five-minute, one-object read capability for a reader that
first proves it may read the row; `GET /v1/kv/blobs/read` is
authorized by that capability alone (the route is public and fails
closed, 401, on a capability that does not verify or has expired);
`POST /v1/kv/blobs/purge` removes the bytes of blobs GC already
deleted centrally, kv-admin only. Unconfigured (no KV_BLOBS bucket or
no kv primary) the door answers 503.

## The mcp-tools door

The `mcp-tools` door (`src/routes/mcp-tools.ts`, `src/mcp-tools.ts`, #32235) exposes typed `fleet.*` MCP tools over HTTP behind the standard authenticated caller gate (`401 missing_token` when unauthenticated):

- `GET /v1/mcp/tools` — resolves the caller's effective scope (with optional comma-separated `scopes`, `repos`, and `capabilities` query filters) and returns `{ok: true, caller: {agent_id, seat, scopes, repos, capabilities}, tools}`.
- `POST /v1/mcp/tools/call` — accepts a JSON object body (`400 invalid_body` otherwise) with an optional `caller` scope object, executes the requested tool, and records audit entries in `D1McpAuditStore` backed by `QUEUE_D1` when bound (`src/worker.ts`).

The MCP GitHub surface (`githubMcp`) is wired only when real `GITHUB_APP_*` configuration is present (#32398): absent that configuration, MCP repository tools fail closed with `503 github_not_configured` rather than serving empty fixture lists.

## Sessions and the CLI

The session registry (#12584) answers
`POST /v1/sessions{,/resume,/resolve,/close}`. Session ids are
server-minted in the native #9075 format: `ses_` plus 128 bits in hex.
The CLI's session resolution order is explicit argument >
`FLEET_SESSION_ID` > `OPENCODE_SESSION_ID` > per-workspace stored
state, with a parity test transcribed from the native resolver's own
tests. Another tenancy's session answers identically to an unknown
one (404 `session_unknown`) — there is no existence oracle — and a
closed session is a 409 `session_closed`.

The package also carries a thin TypeScript CLI (`cli.ts` /
`src/cli.ts`, #12588) whose verb set is a fixed, caller-owned
allowlist, and the three public routes `GET /health`,
`GET /capabilities` and `GET /version`; `/capabilities` mirrors the native
`fleet capabilities` JSON shape, and `/version` is a public meta route
beside them, ahead of the auth plumbing: it answers `{ok, service, version}`
naming the deployed commit (the `VERSION` deploy stamp, or `unknown` when
unstamped), while `/health`'s version stays the static package version
(#15793).

## The direct-read path

The direct-read mint (#12592) issues scoped, expiring, read-only
libsql tokens bound to the metadata database only. The token claims
are `a: "ro"` (libSQL's wire enum for read permission), `id`,
`binding_id` and `exp`, and the package ships a scope inspector beside
the mint. The queue database is
refused: the mint is for the metadata store, not the broker's store.
The wiring today is **library only** — no HTTP route and no CLI verb
expose the mint (grep-verified in the survey).

The consumer half of the path is `src/direct-read-consumer.ts`: a
`MetadataStore` whose reads travel the direct path (Hrana pipeline
calls to the metadata DB's sqld endpoint under one minted token), so
the collector's query engine runs its query load direct instead of
REST-per-query. The store runs the scope inspector before its first
query and connects only on "ok" for its own account; its list/get
SQL binds the token's `binding_id` and every decoded row is
re-checked against it; the cross-tenancy seams (`list` for another
account, `listRepo`) and `insert` refuse with named codes — the
direct path has no write seam at all. The live demonstration
(`test/direct-read-consumer-live.test.ts`) runs the query load
against a seeded sqld and shows each §3.3 refusal in the same run:
write attempt, queue-DB access, cross-tenant access, post-expiry
use, and the token refused as service authentication on the stamp
path. Flipping a production consumer to this store is a separate
supervised step, recorded on #12592.

## Seams: what production has replaced, and what it has not

`src/worker.ts` wires fixture, in-memory, module-scope
implementations of the store interfaces wherever a production
binding has not replaced them. The queue store was the first seam
production replaced; the decisions store (#18224) resolves over the
same `QUEUE_D1` binding:

| Seam in the Worker                                                                                                                                             | Production home                                                                                                                                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `FixtureSessionRegistry`                                                                                                                                       | The fleet-queue D1 database, behind `D1SessionRegistry` (`src/d1-session-registry.ts`) — resolved whenever `QUEUE_D1` is bound; the fixture remains the unbound local/test wiring                                |
| `FixtureMetadataStore`                                                                                                                                         | The fleet-queue D1 database, behind `D1MetadataStore` / `D1BackfillRunStore` (`src/d1-metadata-stores.ts`, #15456) — resolved whenever `QUEUE_D1` is bound; the fixture remains the unbound local/test wiring    |
| `FixtureQueueStore`                                                                                                                                            | The fleet-queue D1 database, behind the D1 queue store (#14868) — replaced in production by the `QUEUE_D1` binding (#14870); the fixture remains the local and test wiring                                       |
| `FixtureDecisionsStore`                                                                                                                                        | The same fleet-queue D1 database, behind the D1 decisions store in namespaced `decisions_*` tables (#18224) — resolved whenever the `QUEUE_D1` binding is present; the fixture remains the local and test wiring |
| The fixture tenancy directory (`TENANCY_FIXTURE_JSON`, plus the additive `TENANCY_EXTRA_JSON` through `TENANCY_EXTRA_7_JSON` sources for later-issued records) | Component E's tenancy database (with `TENANCY_D1` providing authoritative KV tenancy/membership storage)                                                                                                         |

`wrangler.toml` declares the `QUEUE_D1` and `FLEET_CONFIG_D1` D1 bindings,
the `BRIDGE` and `DECISION_EVENTS` service bindings, the `SECRETS_KV`
(#17141) and `FEED_KV` (#18229) KV namespace bindings, and the feed
builder's `*/5 * * * *` cron trigger (#20764); it declares no R2, Durable Objects or queues,
and `INGESTION_REPOS` is commented out, so a scope-less sweep
call fails closed. The first production deployment was
#14870; the remaining doors' production wiring is owned elsewhere.

Verification is in-package, and deployment runs through GitHub
Actions: the `cf-worker-versions-release.yml` workflow publishes the
Worker by Cloudflare versions, the registry's recorded deploy route.
`npm test` runs node --test over 56 test files with no network and
no wrangler, `npm run smoke` runs the acceptance checks end to end
in-process, and `npm run typecheck` covers the types.

## Failure shapes

Every refusal is a `FailClosed` rendered as
`{ "error": <code>, "message": ... }`:

| Shape                     | Meaning                                                                                                                                                   |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 404 `not_found`           | Unmatched path; the Worker advertises nothing                                                                                                             |
| 413 `body_too_large`      | A JSON request body over the 1 MiB cap (`MAX_JSON_BODY_BYTES`) on any ingress door; refused before parsing (#16519)                                       |
| 401 `missing_token`       | No credential on a route that requires one                                                                                                                |
| 403                       | Cross-tenant assertion, or a service token outside its door scope                                                                                         |
| 503                       | One row per unconfigured dependency: auth, stamp signing (refused before any GitHub write), session registry, metadata store, queue store, webhook secret |
| 500 `{error: "internal"}` | An unhandled error                                                                                                                                        |

Door-specific shapes sit on top of the plumbing ones: sessions add
404 `session_unknown`, 409 `session_closed` and 400
`invalid_session_id`, and an agent lane beyond the caller's credential
is refused; stamping reports `metadata_inserted: false` instead of
failing the create; queue verbs answer `{ok:false, exit, error}`
envelopes at HTTP 200 while plumbing refusals stay 400/503, and
fallback-claim answers 200/409/400/502 by failure class. The rule that
runs through every door: unconfigured means fail closed, never fall
open.

## The sibling plane: fleet-conductor-hosted

The fleet package holds a second hosted Worker, in
`pkgs/fleet/conductor-hosted/`: the conductor's control plane on
Cloudflare (#16851, programme #14866), first landed as a scaffold
slice mirroring the pm-dispatch-hosted pattern, then as the driver
slice that makes the hosted plane the default driver. It serves
`GET /health` and `GET /version` unauthenticated, and behind
fleet-hosted-style caller auth (fail-closed; an unprovisioned
deployment answers 503 on the authenticated doors): `GET /driver`
(the `conductor_driver` single-driver lease row from the dedicated
`fleet-conductor` D1 store, with the current holder computed by
the handover rule), `GET /cycles` (recent `conductor_cycles`
rows), `POST /driver/claim` and `POST /driver/release` (the lease
moving only under the rule — no pre-emption of a live lease,
holder-only release), and `POST /cycles` (a completed cycle
recorded only for the driver the lease names). The
`*/15 * * * *` cron is the hosted driver cycle: it claims the
lease as `hosted`, records one cycle row per held tick, and
stands down under another driver's live lease. The control plane
— arbitration, cycle records, cursors — is what moved; session
dispatch judgment remains agent work on its session homes, and
the laptop conductor is a fallback claimant through the same
door. Its own README is the package record; deployment runs
through the CF-1 versions workflow, with caller provisioning by
hash only (the token's plaintext lives in the vault by name).

A third hosted Worker landed in the package on 2026-12-08:
`pkgs/fleet/drive-door/`, the hosted read door to the Google
Drive patch-exchange folders — a standalone Worker in the
fleet-conductor-hosted shape (CF-1 versions deployment,
fleet-hosted-style caller auth, both gates fail-closed) whose
service account reads the four exchange roots so seat egress
never has to. Its own README is the package record; the
package map is in [Repository layout](../development/layout.md).

## Sources

Package `pkgs/fleet/hosted-worker/` (`wrangler.toml`, `src/config.ts`,
`src/router.ts`, `src/routes/`, `src/auth.ts`, `src/jwt.ts`,
`src/tenancy.ts`, `src/capabilities.ts`, `src/worker.ts`); design
#9081; issues #9078, #12583–#12593; platform registry
`pm-stack/platform/workers.json`. Survey: programme #13900, lane
FLEET-GAPS-SURVEY, 2026-11-23 (disagreements D31 and D35).

## Schedule-registry cross-reference

Authoritative cron trigger states and scheduled test workflows for `fleet-hosted` and `fleet-conductor-hosted` are maintained in `doc/fleet-schedule-registry.md` (update that registry in the same pass whenever a `wrangler.toml` `[triggers]` cron or workflow schedule changes):

- **Surface 7 (Cloudflare Worker cron triggers):** `fleet-hosted ingestion sweeper` (`*/15 * * * *`, RETIRED), `fleet-hosted feed builder` (`*/5 * * * *`, declared, `#20764`), and `fleet-conductor-hosted driver cycle` (`*/15 * * * *`, declared, `#16851`).
- **Surface 4 (GitHub Actions schedules):** `fleet-hosted-worker-tests.yml` (`29 7 * * *` daily UTC + `workflow_dispatch`).
