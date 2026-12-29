# fleet-hosted

The hosted fleet front door: one Cloudflare Worker putting thirteen live
front doors over one shared auth/tenancy plumbing layer — the five
original component-C doors (`stamping`, `query`, `queue`, `ingestion`,
`sync`) plus `actions-exec` (#18230), `bridge` (#14373), `kv` (#13316),
`kv-upload` (#13318), `secrets` (#17180), `decisions` (#18224),
`feed` (#18229), and `mcp-tools` (#32235, #32398) (inventory of record:
`HOSTED_DOORS` in `src/capabilities.ts`).

Design: `doc/2026-11-22T14-28-45Z_design_fleet-tool-workers-edition`
(component C of epic #9078, design issue #9081), §3.1. Started as the
service skeleton from #12583; all thirteen doors are now implemented
(see `## What is a stub` below).

## Read-only live identity and RP verification (#16086)

From this directory, run `node smoke/live-identity.mjs`. Supply a valid
RP JWT only through `FLEET_HOSTED_RP_TOKEN` in the environment; never as
an argument. Optional `--base-url https://worker.example` selects an HTTPS
origin; `--help` prints the complete command contract. Unknown, duplicate
or valueless arguments fail before requests.

The probe checks `/health` and `/capabilities` for hosted identity and
matching package versions, then sends only read-only `POST /v1/queue/health`
requests with invalid, valid (when supplied), and absent credentials.
Expected refusals are precisely `401 invalid_token` and `401 missing_token`;
the valid credential must receive a successful broker envelope. It neither
provisions fixtures nor deploys or mutates queue records. It uses ordinary
Fetch behavior, refuses redirects and never substitutes a browser User-Agent.

Exit **0** means every check passed; **1** means live proof is incomplete
(including missing token, unconfigured RP/tenancy, WAF response, or transport
failure); **2** means usage error. A `503 auth_not_configured` is not evidence
of token rejection. Explicit false auth readiness in health also prevents
success. Package version output is not a Cloudflare deployment UUID: read
that back separately through the authenticated deployment API. Production
verification requires Worker-reachable issuer/JWKS and active subject-to-tenancy
mapping; a loopback-only issuer or local fixture does not establish that.

Offline tests (Node 24, no install/network):
`node --test test/live-identity.test.mjs`.

## What is real in this slice

- **RP-token auth validation** (`src/jwt.ts`, `src/auth.ts`): callers
  present #9077 relying-party tokens as Bearer credentials. Validation
  is the standard relying-party check — JWS signature against the
  provider's JWKS (WebCrypto only, RS256/ES256), then issuer, audience
  and lifetime claims. The provider is configuration (`RP_ISSUER`,
  `RP_AUDIENCE`, `RP_JWKS_URI`), because #9077 itself is still a
  design-stage dependency; tests mint a local provider key.
- **Caller kinds** (design §4.1): people/agent runtimes via RP tokens;
  agent-role credentials (#1253), whose lane/session claims are
  required and become the caller's ceiling; per-caller **service
  tokens** recorded in the tenancy plane, looked up by SHA-256 and
  scoped to named doors.
- **Tenancy mapping** (`src/tenancy.ts`): a validated subject maps to
  a tenancy account keyed by its minted `binding_id` (32 lowercase
  hex, the component E / #2258 contract) — never an email or provider
  subject. Unmapped or inactive accounts fail closed, and a request
  asserting a different tenancy than its credential's
  (`x-binding-id` / `x-tenancy-binding` header) is refused as a
  cross-tenant attempt.
- **Data-plane refusal** (design §3.3 rule 3): a per-user Turso DB
  credential (libsql access-claim shape) presented as service auth is
  refused with `data_plane_credential_refused`. It is a read
  credential for the data plane, never an authentication here.
- **Session registry** (`src/sessions.ts`, `src/routes/sessions.ts`,
  #12584; design §4.2): the server-side replacement for #9075's env +
  worktree pwd-file in worlds with no worktree. The service mints the
  session id (`ses_` + 128 bits of crypto randomness as hex — the
  native #9075 id format, so ids mean the same thing in both
  editions; the client never chooses its id), and records binding_id
  (from the caller's credential, never a client assertion), lane,
  declared model, open/close times, and the lane-start issue set.
  Routes, all behind the shared plumbing: `POST /v1/sessions` (open),
  `POST /v1/sessions/resume` (CLI re-attach), `POST
/v1/sessions/resolve` (the stamp path's question — may this session
  be cited?), `POST /v1/sessions/close`. Unknown ids are refused
  `404 session_unknown` (a session owned by another tenancy answers
  identically — no cross-tenant existence oracle), closed ids `409
session_closed`, malformed ids `400 invalid_session_id`. An agent
  caller opens under its credential's lane; declaring a different one
  is refused (`lane_beyond_credential`).
- **Session resolution** (`src/session-resolution.ts`, #12584; design
  §3.2): the CLI-side carriage — explicit argument > env
  (`FLEET_SESSION_ID`, then `OPENCODE_SESSION_ID`) > per-workspace
  stored state, a step-for-step transcription of the native resolver
  (`pkgs/fleet/crates/fleet/src/session_state.rs`), including its
  failure modes: malformed nonempty values fail closed, a stored id
  that is ended or unverifiable is a named stale error, and a
  supplied identity is persisted for a later bare invocation.
  `test/session-parity.test.ts` runs the case table transcribed from
  the native resolver's own tests against it.
- **Stamping create path** (`src/routes/stamping.ts`,
  `src/metadata.ts`, `src/stamping.ts`, `src/github.ts`, #12585;
  design §3.1, §5): `POST /v1/stamps` is the hosted world's only
  stamping authority. It parses any pm-metadata block in the caller's
  body (#9060 §12 format; a malformed block refuses the create),
  stamps every fleet-owned provenance field from service sources
  only — service clock, queue record, session registry, validated
  token — overwriting caller-supplied provenance values wholesale,
  preserves caller-owned fields (`direct_parent`, `links`, `lineage`)
  exactly (injecting required-field defaults when absent), signs the
  provenance (#12586), creates the GitHub item through the hosted
  rotation point, and inserts the full record (full Metadata JSON +
  extracted keys) into the metadata store in the same request. A
  failed insert leaves the GitHub item intact and is reported in the
  response (`metadata_inserted: false`) for ingestion to heal.
  Unconfigured signing fails closed (503) before any write.
- **GitHub rotation point** (`src/github.ts`, `src/config.ts`, #12585,
  #32361): a 4-credential GitHub pool ordered by `GITHUB_POOL_ORDER`
  (default `["fleet", "devtoday", "backup", "personal"]`), held as
  Worker secrets by name only — the Fleet App leg (`GITHUB_APP_ID`,
  `GITHUB_APP_PRIVATE_KEY_PKCS8`, `GITHUB_APP_INSTALLATION_IDS`),
  the DevToday App leg (`GITHUB_APP_DEVTODAY_ID`,
  `GITHUB_APP_DEVTODAY_PRIVATE_KEY_PKCS8`,
  `GITHUB_APP_DEVTODAY_INSTALLATION_IDS`), the Backup App leg
  (`GITHUB_APP_BACKUP_ID`, `GITHUB_APP_BACKUP_PRIVATE_KEY_PKCS8`,
  `GITHUB_APP_BACKUP_INSTALLATION_IDS`), and the Personal token leg
  (`GITHUB_PERSONAL_TOKEN` or `GITHUB_PERSONAL_HOSTS_YML`).
  App installation tokens are minted from an App JWT (RS256, WebCrypto)
  and cached; rate-limit and permission refusals fail over across
  installations and pool slots, the native #8887 rule. Callers never see a
  GitHub token, and there is no raw passthrough: every hosted GitHub
  write goes through a verb that can stamp.
- **Metadata query surface** (`src/routes/query.ts`, `src/query.ts`,
  `src/query-cli.ts`, #12587; design §7.1, #9060 §13 + §15):
  `GET|POST /v1/query` list/filter issues and PRs by Metadata
  fields — direct parent, session, lane, host, queue id, link
  relation/status pairs — served from the metadata store, scoped to
  the caller's tenancy. GitHub is the fallback for fields the DB
  has not yet ingested (§13): with a repo named, matching items
  that exist only on GitHub join the results (source `github`),
  attributed to a tenancy by their stamped `auth_subject`. Every
  DB result whose current body can be read is divergence-checked
  (§15): a body block that differs from the DB row is reported as a
  finding naming the differing fields, and the served Metadata is
  the body's — bodies win on content; each result also carries the
  #12586 stamp verification of the served provenance. The TS CLI
  query verbs (`src/query-cli.ts`) build the same filter from flags
  and render the same document, JSON first. **The collector's read
  path** is this surface: a service token scoped to the `query`
  door, one filtered read per genealogy slice; high-volume
  consumers use the direct-Turso read path (design §3.3 rule 1)
  instead.
- **Queue front door** (`src/routes/queue.ts`, `src/queue.ts`,
  `src/queue-validate.ts`, `src/queue-store.ts`,
  `src/queue-fallback.ts`, #12589; design §6): the broker protocol
  of the one fleet queue over hosted transports — one POST route
  per verb (`/v1/queue/<verb>`: validate, enqueue, claim, lane,
  bind, heartbeat, checkpoint, park, release, wake, block,
  unblock, dep-recheck, cancel, fail, complete, list, show,
  timeline, health, revive, and the events verbs), each answering
  the broker envelope at HTTP 200 exactly as the native broker
  does. The engine is a port of the native broker's verbs over the
  `QueueStore` interface: same repo-task/v1 packet validation
  (error strings included), same dedupe and work-identity rules,
  same lane ledger, same agent.events timeline, same completion
  gate. Claim atomicity is the store's conditional update — the
  guarantee the native backend gets from its conditional UPDATE
  under libSQL single-writer serialization; the doors are
  stateless peers, so work enqueued at one door is claimed at the
  other. Two deliberate divergences, both the design's: this door
  requires authentication and refuses anonymous claims (the native
  door keeps its local trust model), stamping the caller's
  credential-resolved `binding_id` into every event detail as
  claim provenance; and the fallback-claim protocol — an issue's
  GitHub comments carry the claim when the queue backend is down —
  is performed as a service under `/v1/queue/fallback/*` over the
  GitHub comment surface, with the native CLI's marker format and
  result shapes unchanged. Ported background and stack verbs
  include `dep-recheck`,
  `quarantine-recheck`, `time-recheck`, `signal-count`, the
  `actions-exec-*` seat verbs, and the merge-intent stack family
  (#18276) (see `HOSTED_DOORS` in `src/capabilities.ts`). Not
  ported: the claim-flow composite (a client-side composite of
  claim+lane+bind), the background `sweep` verb, and the
  creation-outbox write and coverage verbs of other stacks.
- **Ingestion door** (`src/routes/ingestion.ts`, `src/ingestion.ts`,
  #12590; design §7.3, #9060 §16): the hosted half of dual ingestion
  — the native ingestion of #9076 remains a peer, and both editions
  run the same check. `POST /v1/ingestion/github` is the GitHub
  webhook receiver: deliveries hold no fleet credential, so the
  route is public and the handler authenticates each delivery by
  its `X-Hub-Signature-256` HMAC (503 unconfigured, 401
  unverified, both before any parsing); events/actions outside
  the §16 set are acknowledged as ignored. `POST
/v1/ingestion/sweep` runs the interval sweeper on demand over a
  named or configured repo scope (the scheduled ingestion sweep
  was retired in C2-S4, #17079; the Worker's `scheduled` handler
  on the `*/5 * * * *` cron trigger in `wrangler.toml` instead
  runs the hosted feed builder `runHostedFeedBuild` in
  `src/feed-builder.ts`, #20764, regenerating the feed projection
  from `QUEUE_D1` into `FEED_KV`). One check code
  path serves both: the item is read fresh through the GitHub
  item source (never the payload's copy), its pm-metadata block
  is parsed (malformed fails closed, 400), the DB record is
  inserted or refreshed keyed on the item under the block's own
  stamped tenancy, and a block-less item gets an ascertained
  block — parent resolved from its `primary-parent/<slug>` label,
  provenance from the item read, signed when the service holds
  stamp material — stored and written back where the fleet has
  write access. Metadata that stays insufficient (no resolvable
  parent, not queue-tracked) is forwarded for full triage as one
  deduped repo-task/v1 triage packet per item. The check is
  idempotent by construction: duplicate deliveries converge on
  one DB row and at most one triage task, and a create whose
  insert failed at the stamping door (#12585's
  `metadata_inserted: false`) is healed by the first check that
  sees the item. The door's operator surface completes the
  #9074 remainder (#14312, `src/backfill.ts`): `POST
/v1/ingestion/backfill` runs the same sweep over a named or
  configured scope and records the run — counts in/out and every
  per-item failure named — in the backfill run store, read back
  via `GET /v1/ingestion/backfill/runs`; re-running over an
  unchanged store records 0 inserted / 0 refreshed. `POST
/v1/ingestion/divergence` is the aggregate counterpart of the
  query door's per-result divergence: over the scope it compares
  every item's body block against the DB and names the
  divergences by class — `missing_row`, `stale_field` (the
  differing top-level fields, or `pm_meta_block` for a removed
  or unparseable block), `orphan_row` — with counts. The report
  is a read; the backfill is the heal.
- **Thin TS CLI** (`src/cli.ts`, package-root `cli.ts`, #12588;
  design §3.2): the hosted caller's command line — the entrypoint
  the verb modules above name. Verbs: `session open|resume|close`
  (carriage per §4.2: explicit > env > per-workspace stored state,
  the stored id's liveness checked against the registry before it
  is cited), `create issue|pr` (the caller's body text and
  caller-owned Metadata fields, assembled by the CLI; the request
  is a fixed allowlist of caller-owned fields and verifiable
  claims — no timestamps, no queue fields, no provenance),
  `query` (src/query-cli.ts's flags, rendered JSON first), `next`
  (work intake as the client-side claim + lane + bind composite
  the queue door leaves to the client) and `claim` (the single
  verb), `backfill [--repo <owner/name>]...` and `backfill runs`
  and `divergence [--repo <owner/name>]...` (src/backfill-cli.ts's
  scope parser over the ingestion door's operator surface,
  #14312), and `sync project|flow` (src/sync-cli.ts's flags). The
  caller presents a #9077 relying-party token it already holds —
  resolved explicit > `FLEET_HOSTED_TOKEN` > the CLI's token file,
  storage local to the caller; acquisition flows (PKCE / device)
  are component H's surface (#9086, design §8 deferral 4).
- **Health + capabilities** (`src/health.ts`, `src/capabilities.ts`):
  public identity surface. `/capabilities` mirrors the native
  `fleet capabilities` JSON shape — same `build` / `capabilities` /
  `compiled_capabilities` / `domains` fields, native registry values —
  with hosted additions (`domains[].hosted` disposition from design
  §2, `filling_issue`, and a `doors` list). A domain reports
  available only when its filling issue landed: currently `queue`
  (#12589), `secrets` (#17180), `gh` (#12585, via the stamping and
  query doors), and `bridge` (#14373) report `available: true` in
  `NATIVE_DOMAINS` (`src/capabilities.ts`).
- **Kv door** (#13316, `src/kv-door.ts`, `src/routes/kv.ts`):
  `POST /v1/kv/v2/pipeline` is the `fleet kv` central plane. A host
  posts the Hrana transaction its client crate builds; the door
  forwards only statements in `src/kv-catalog.json` (generated from
  `pkgs/fleet/crates/fleet-kv/src/catalog.rs`), binds owner, writer
  and private scope to the caller, checks the scope against the
  namespace, gates namespace and grant changes on `kv-admin`, and runs
  the schema migrations itself. Primary: `KV_LIBSQL_URL` +
  `KV_LIBSQL_AUTH_TOKEN`; unset → 503. Granted group databases sit
  behind `POST /v1/kv/groups/<database>/v2/pipeline` with the same
  checks plus a `kv_grants` check on the primary; group primaries:
  `KV_GROUP_LIBSQL_URLS` + `KV_GROUP_LIBSQL_AUTH_TOKENS`; a database
  not wired there → 503 `group_db_unprovisioned`. Runbook:
  `pkgs/fleet/book/operations/kv-central.md`.
  Group grant admission also requires the namespace owner to be the
  authenticated caller. Group grant admission and group-door requests
  require the separate authoritative `TENANCY_D1` binding. `POST
/v1/kv/memberships` appends kv-admin membership add/remove events;
  `POST /v1/kv/namespace-owners` appends namespace-owner assignments
  and revocations. Both require `mutation_id` and `expected_revision`;
  records retain the actor binding, target, operation, revision, and
  UTC time. Without `TENANCY_D1`, mutations, grant admission, and
  membership-dependent group access fail closed with 503. Fixture
  membership never enables production access. The binding is kept
  separate from `QUEUE_D1`, `FLEET_CONFIG_D1`, and the KV primary.
- **Bridge door** (#14373, `src/routes/bridge.ts`, `src/bridge.ts`):
  the PM stack's hosted path to the message bridge, over the
  `BRIDGE` service binding (`service = "message-bridge"` in
  `wrangler.toml`) and `BRIDGE_PM_TOKEN` secret (the same service
  binding and PM credential pattern the console's edge Worker uses).
  `POST /v1/bridge/send` takes `{to, body, kind?}` — one message or
  command to an agent, a group, or all — delivered by the bridge as
  `service:pm-stack`; `GET /v1/bridge/agents` answers the registered
  agents; `GET /v1/bridge/messages` (`?limit=&order=`) answers the
  fleet message log. Binding or credential unconfigured → 503 before
  parsing, like every door's missing dependency.
- **Kv-upload door** (#13318, `src/routes/kv.ts`, `src/kv-blobs.ts`):
  the blob plane beside the kv pipeline door. `PUT /v1/kv/blobs`
  stages the body while length and BLAKE3-256 are recomputed, refuses
  a mismatch (422 `blob_length_mismatch` / `blob_digest_mismatch`),
  and publishes verified bytes to the partition's content key
  (deduplicated, never crossing a (jurisdiction, tier) partition);
  the pusher authenticates with an RP/agent JWT or a service token
  scoped to the `kv-upload` door. `POST /v1/kv/blobs/capability`
  mints a five-minute, one-object read capability; `GET
/v1/kv/blobs/read` is authorized by that capability alone (public
  route, 401 on an unverified or expired capability); `POST
/v1/kv/blobs/purge` removes the bytes of centrally deleted blobs,
  kv-admin only. No KV_BLOBS bucket or no kv primary → 503.
- **Secrets door** (#17180, `src/secrets-door.ts`,
  `src/routes/secrets.ts`): the `secrets` domain's hosted front
  door — `GET /v1/secrets/lookup?name=<name>` answers a by-name
  lookup from the Cloudflare-side store and names its route
  (`cloudflare-secrets-door`) in the answer; `POST /v1/secrets/sync`
  is the sync path's write side, keeping that store current from
  the vaults. Its own door id: a service token scoped to `secrets`
  only, recorded through the tenancy plane's additive source
  (#17074); a token scoped to any other door is refused here, and
  a secrets-scoped token is refused at every other door. Sync
  answers name entries only — never a value. Store: the
  `SECRETS_KV` namespace binding when declared (see wrangler.toml;
  assigned by the deployment slice), else the fixture store
  (local/dev semantics); no store wired → 503. Wiring the native
  fleet-secrets chain through this door is #17181.
- **Decisions door** (#18224, `src/decisions-door.ts`,
  `src/d1-decisions-store.ts`, `src/routes/decisions.ts`): the
  hosted producer path for Decision Sets v2 (#9335) — `POST
/v1/decisions/sets` takes the PM aggregator's submit envelope
  (create idempotent on setId, one `set.created` event per fresh
  set; `--refresh` replaces contents, preserves token/pageUrl,
  carries resolutions by qid), `GET /v1/decisions/sets/<setId>`
  reads a set back, `GET /v1/decisions/feed` answers resolutions
  in the fleet feed's `decisionResolutions[]` shape, and `POST
/v1/decisions/sets/<setId>/retire` closes a set without deleting
  it. The decisions-store Cloudflare migration (2026-12-10) added
  the store-of-record completion: `POST /v1/decisions/import`
  imports one full stored record — verbatim when the door holds
  no such setId (token, createdAt, source and resolutions
  preserved), and as a resolution merge when it does (a
  dual-held set keeps the door's token/createdAt/items; only
  resolutions the door lacks are copied in, and a differing
  door resolution is never overwritten — conflicts are
  reported per question), recording a `set.imported` event
  and publishing definitions like a raise; `GET
/v1/decisions/sets` is the token-free set index (identity plus
  counts); and drafts live in the `decisions_drafts` table
  behind `GET`/`PUT /v1/decisions/sets/<setId>/draft` and the
  `GET /v1/decisions/drafts` index. The set page is served by the door itself: `GET
/decisions/<setId>?t=<token>` and `POST
/decisions/<setId>/answers` are public routes whose authority is
  the set's per-set token; answers land as resolutions, first
  resolution wins. Its own door id: a service token scoped to
  `decisions` only, recorded in the third additive tenancy source
  (`TENANCY_EXTRA_3_JSON`); a token scoped to any other door is
  refused here, and a decisions-scoped token is refused at every
  other door. Store: namespaced `decisions_*` tables in the
  `QUEUE_D1` binding's database when declared, else the fixture
  store (local/dev semantics); no store wired → 503. Event
  publishing (#18231): when `DECISION_EVENTS_WEBHOOK_URL` and the
  `DECISION_EVENTS_WEBHOOK_SECRET` Worker secret are configured,
  set definitions and `set.created` push events are dispatched
  through the `DECISION_EVENTS` service binding (`service =
"decision-events"` in `wrangler.toml`, `src/worker.ts`). The
  seat-side client is `decisions-cli.ts` (submit resolution
  order: this door → local aggregator → laptop; plus the
  door-only `list`, `import --store <path>`, `draft` and
  `draft-put` verbs).
- **Feed door** (#18229, `src/feed-door.ts`, `src/feed-builder.ts`):
  serves the published fleet-feed consumer projection via
  `POST /v1/feed/publish`, `GET /v1/feed`, and `GET /v1/feed/health`,
  stored in the `FEED_KV` namespace binding when declared
  (else the local/dev fixture store). The Worker's `*/5 * * * *` cron
  trigger (#20764) runs the hosted feed builder to regenerate
  `decisionResolutions` and hosted sections from D1 into `FEED_KV`.
  The door also serves `GET /v1/feed/ainventory-sources` (#17051)
  via `src/routes/ainventory.ts` and `src/ainventory-sources.ts`, a
  query-free read-only route over `FLEET_CONFIG_D1` (`ainventory_sources`)
  that returns `{ route: "fleet-config-ainventory-sources", batches }` and
  fails closed with `503 ainventory_source_store_not_configured` or
  `503 ainventory_source_read_failed` when unconfigured or unreadable.
- **MCP tools door** (#32235, #32398, `src/routes/mcp-tools.ts`,
  `src/mcp-tools.ts`, `src/mcp-audit-store.ts`): serves the hosted MCP
  tool catalog and invocation surface via `GET /v1/mcp/tools`
  (authenticated; optional comma-separated `scopes`, `repos`, and
  `capabilities` query filters) and `POST /v1/mcp/tools/call`
  (authenticated; JSON object body, returning `401 missing_token` when
  unauthenticated and `400 invalid_body` on a non-object body). Audit
  entries write through `D1McpAuditStore` backed by `QUEUE_D1` when
  bound, and GitHub-backed tool calls fail closed with
  `503 github_not_configured` when none of the GitHub credential pool
  legs (`GITHUB_APP_*`, `GITHUB_APP_DEVTODAY_*`, `GITHUB_APP_BACKUP_*`,
  `GITHUB_PERSONAL_TOKEN` / `GITHUB_PERSONAL_HOSTS_YML`) are configured.

## What is a stub

No door routes remain stubs. The last one was the sync door —
`POST /v1/sync/project` and `POST /v1/sync/queue-github`, filled
by #12591 — whose routes previously authenticated, then answered
`501 not_implemented`. They are implemented now; the smoke suite
exercises both end to end.

Stamp signing (#12586, `src/stamp-sig.ts`) is implemented and wired
into the stamping and query paths above. The session registry
(#12584) is real, above — it is a §4.2 service surface rather than
one of the thirteen `HOSTED_DOORS` entries in `src/capabilities.ts`,
so it does not appear in the capabilities `doors` list.

## Seams left for later slices

- **Tenancy directory**: component E's tenancy DB does not exist yet,
  so `TenancyDirectory` is an interface with a fixture implementation
  (`TENANCY_FIXTURE_JSON`, tests/local dev only) plus additive
  fixture sources (`TENANCY_EXTRA_JSON` through `TENANCY_EXTRA_7_JSON`
  in `src/config.ts`; KV tenancy authority uses `TENANCY_D1`) whose records — per-caller service tokens issued after
  the primary was set — are consulted after the primary, which wins
  on a key collision (#17074). A new issuance generation opens a new
  source rather than rewriting an older one whose full contents
  cannot be read back (#17141). A DB-backed implementation replaces
  all of them behind the same interface.
- **Route paths** under `/v1/` are the skeleton's; each filling issue
  owns its door's final verb shapes (the queue door's broker-protocol
  transport is #12589's design surface).
- **Session store**: `QUEUE_D1` selects `D1SessionRegistry`
  (`src/d1-session-registry.ts`, wired by `buildDeps` in `src/worker.ts`);
  only unbound local/dev runs fall back to the module-scoped
  `FixtureSessionRegistry`.
- **Metadata and backfill stores**: `QUEUE_D1` selects `D1MetadataStore`
  and `D1BackfillRunStore` (`src/d1-metadata-stores.ts`, #15456).
  Stamp create, query, ingestion and backfill share `fleet_metadata`
  in the bound `fleet-queue` D1 database. Each row stores the full
  `MetadataRecord` JSON (including complete Metadata and extracted
  keys), keyed by `(repo, kind, number)`, with a binding index for
  tenant-scoped reads. Remaining filters run over those rows in memory;
  this is not #9074's aggregator table or its normalized link indexes.
  Schema creation is lazy/idempotent and retries after transient failure.
  Only unbound local/dev runs use the isolate-lifetime fixture.
  See [the restart and deployment verification record](doc/metadata-durability-16096.md).
- **Queue record source**: queue facts (queue id, scheduled start,
  pickup / work-start times) come from the queue record behind the
  `QueueRecordSource` seam (`src/stamping.ts`). Wired by #12589:
  `StoreQueueRecordSource` (`src/queue-records.ts`) reads the queue
  store's claim records — a session is queue-bound when a task's
  progress carries its session id — scoped to the caller's own
  tenancy through the session registry. A session with no queue
  binding still stamps its queue fields null (the design §5 rule
  for work that is not queue-originated).
- **Queue store**: the queue door's backend is the `QueueStore`
  interface (`src/queue-store.ts`) — task/ledger/lease/lane/event
  rows plus the one conditional-update primitive claim atomicity
  rests on. When `QUEUE_D1` is bound (as in `wrangler.toml`,
  `fleet-queue`, #14870), `buildDeps` selects `D1QueueStore`
  (`src/d1-queue-store.ts`); otherwise it falls back to optional
  libSQL (`QUEUE_LIBSQL_URL` / `QUEUE_LIBSQL_FILE`) or the
  module-scoped `FixtureQueueStore` for unbound local/dev runs.
  The dep-recheck probe is the same posture: the
  native broker runs with no GitHub probe configured, and so does
  this door by default (task deps resolve from the store; GitHub
  deps stay blocked until their TTL).
- **GitHub writer**: `GitHubWriter` (`src/github.ts`) is the seam
  between the stamping route and the write itself. The Worker wires
  the App rotation writer when fleet App configuration is present
  and the fixture writer otherwise (local/dev semantics).
- **GitHub item source**: `GitHubItemSource` (`src/github.ts`) is
  the query door's read seam — current bodies for the §13 fallback
  scan and the §15 divergence check. Both writer classes implement
  it (the App rotation class over the same installation tokens; the
  fixture over its recorded items, where mutating a recorded body
  simulates a hand-edit), and the Worker wires the same object as
  writer and source. The query door's fallback scan is bounded
  (10 pages of 100 per repo); ingestion (#12590) is the
  completeness mechanism.

## Environment and bindings (`HostedEnv`)

All Worker vars, secrets, and bindings are declared in `src/config.ts` (`HostedEnv`):

| Group                    | Names                                                                                                                                                                                                                                                                                                                                                                                                                 | Notes                                                                                                                                                                |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Build & auth             | `VERSION`, `RP_ISSUER`, `RP_AUDIENCE`, `RP_JWKS_URI`                                                                                                                                                                                                                                                                                                                                                                  | `VERSION` (#15793) is stamped per deploy by `cf-worker-versions-release.yml` for `/version`; absent reports `"unknown"`.                                             |
| Tenancy                  | `TENANCY_FIXTURE_JSON`, `TENANCY_EXTRA_JSON`, `TENANCY_EXTRA_2_JSON`, `TENANCY_EXTRA_3_JSON`, `TENANCY_EXTRA_4_JSON`, `TENANCY_EXTRA_5_JSON`, `TENANCY_EXTRA_6_JSON`, `TENANCY_EXTRA_7_JSON`, `TENANCY_D1`                                                                                                                                                                                                            | Additive fixture sources are consulted in order; `TENANCY_D1` (#19904) is the authoritative membership/namespace-owner D1 binding.                                   |
| Stamp signing            | `STAMP_SIGNING_KEY_PKCS8`, `STAMP_SIGNING_KEY_ID`, `STAMP_VERIFY_KEYS_JSON`                                                                                                                                                                                                                                                                                                                                           | Ed25519 signing/verification material for provenance stamps (#12586).                                                                                                |
| GitHub pool & ingestion  | `GITHUB_APP_ID`, `GITHUB_APP_PRIVATE_KEY_PKCS8`, `GITHUB_APP_INSTALLATION_IDS`, `GITHUB_APP_DEVTODAY_ID`, `GITHUB_APP_DEVTODAY_PRIVATE_KEY_PKCS8`, `GITHUB_APP_DEVTODAY_INSTALLATION_IDS`, `GITHUB_APP_BACKUP_ID`, `GITHUB_APP_BACKUP_PRIVATE_KEY_PKCS8`, `GITHUB_APP_BACKUP_INSTALLATION_IDS`, `GITHUB_PERSONAL_TOKEN`, `GITHUB_PERSONAL_HOSTS_YML`, `GITHUB_POOL_ORDER`, `GITHUB_WEBHOOK_SECRET`, `INGESTION_REPOS` | 4-credential GitHub rotation pool (#12585, #32361, #13310) plus webhook HMAC secret and standing sweeper repo scope (#12590).                                        |
| Direct-read mint         | `METADATA_DB_ID`, `QUEUE_DB_ID`, `DIRECT_READ_SIGNING_KEY_PKCS8`, `DIRECT_READ_SIGNING_KEY_ID`, `DIRECT_READ_VERIFY_KEYS_JSON`, `DIRECT_READ_MAX_TTL_SECONDS`                                                                                                                                                                                                                                                         | Scoped read-only metadata DB mint (#12592); `DIRECT_READ_MAX_TTL_SECONDS` defaults to `3600` and `QUEUE_DB_ID` is refused by name.                                   |
| Queue & config stores    | `QUEUE_D1`, `QUEUE_LIBSQL_URL`, `QUEUE_LIBSQL_AUTH_TOKEN`, `QUEUE_LIBSQL_FILE`, `FLEET_CONFIG_D1`                                                                                                                                                                                                                                                                                                                     | `QUEUE_D1` (#14866) takes precedence over `QUEUE_LIBSQL_URL` (#14592) and `QUEUE_LIBSQL_FILE`; `FLEET_CONFIG_D1` backs `ainventory_sources`.                         |
| KV & blobs               | `KV_LIBSQL_URL`, `KV_LIBSQL_AUTH_TOKEN`, `KV_GROUP_LIBSQL_URLS`, `KV_GROUP_LIBSQL_AUTH_TOKENS`, `KV_BLOBS`, `KV_BLOB_CAPABILITY_KEY`                                                                                                                                                                                                                                                                                  | Central and group KV Hrana endpoints (#13316) plus R2 blob bucket and read-capability signing secret (#13318).                                                       |
| Actions-exec             | `ACTIONS_EXEC_JWKS_URL`, `ACTIONS_EXEC_APPLY_KEY`, `ACTIONS_EXEC_ALERTS_URL`, `ACTIONS_EXEC_ALERTS_TOKEN`                                                                                                                                                                                                                                                                                                             | Optional OIDC JWKS override, signed-decision apply key, and extension-alert intake pair (#18230).                                                                    |
| Bridge, decisions & feed | `BRIDGE`, `BRIDGE_PM_TOKEN`, `DECISION_EVENTS`, `DECISION_EVENTS_WEBHOOK_URL`, `DECISION_EVENTS_WEBHOOK_SECRET`, `SECRETS_KV`, `FEED_KV`                                                                                                                                                                                                                                                                              | Service bindings, shared secrets, and KV namespaces for bridge (#14373), decisions (#18224, #18231), secrets (#17180), and feed (#18229).                            |
| MCP tools & replica      | `MCP_ALLOWED_REPOS`, `MCP_SERVICE_POLICIES_JSON`, `REHOST_BASE_URL`                                                                                                                                                                                                                                                                                                                                                   | Optional repo and per-service-token ceilings for typed `fleet.*` MCP tools (#32235) and replica freshness API base URL (`https://git.security.cab` default, #32234). |

## Develop

```sh
npm test        # node --test over test/*.test.ts (no network, no wrangler)
npm run smoke   # in-process local run answering the acceptance checks
npm run typecheck
npm run dev     # wrangler dev (set RP_ISSUER / TENANCY_FIXTURE_JSON first)
```

Deployment uses `wrangler.toml` and `.github/workflows/cf-worker-versions-release.yml`.
Changes under `pkgs/fleet/hosted-worker/` on `main` run its typecheck and test
suite, then stage the candidate at 0% while the live version stays at 100%.
The release checks that `/version` reports the exact merge SHA before it
promotes the candidate and records the commit in `pm-stack/platform/workers.json`.
The same workflow remains available for manual rollbacks by version id.
Production D1 wiring is separate from enabling authenticated doors; see the
[#16096 live verification gate](doc/metadata-durability-16096.md) before
enabling authenticated create traffic.

## Schedule Registry

Recurring schedules for `fleet-hosted` are inventoried in
[`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md):

- **Surface 7 (Cloudflare Worker cron):** `fleet-hosted feed builder`
  (`*/5 * * * *` UTC in `wrangler.toml` `[triggers]`; `src/worker.ts`
  `scheduled` regenerates the fleet-feed consumer projection into `FEED_KV` via
  `src/feed-builder.ts`).
- **Surface 4 (GitHub Actions):** `.github/workflows/fleet-hosted-worker-tests.yml`
  (`29 7 * * *` daily UTC).

Update `doc/fleet-schedule-registry.md` whenever `[triggers]` or the nightly
workflow cadence changes.
