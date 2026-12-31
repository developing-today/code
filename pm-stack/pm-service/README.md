# PM service, Workers edition (component A)

The hosted edition of the PM service: the laptop aggregator's
capabilities re-implemented in TypeScript as one hosted service on
Cloudflare Workers, consuming the **same data model** as the laptop
edition (#9060), so both editions read the same world.

Design: `doc/2026-11-23T03-22-03Z_design_pm-service-workers-edition/`
(component A of epic #9078, under #9079). Implementation slices are
§8 of that design; this package grows one slice at a time.

## Slice 1 — PM tenant store: schema + migrations (#12825)

`src/tenant-store/` is the store the rest of the service builds on:

- `migrations/0001_pm_tenant_store.sql` — the DDL of record. One
  schema in the tenant's Turso DB (component E tenant plane, #9083
  §2.2) holding the whole PM store: board registry rows (#9060 §1
  `BoardDef`, stored as data), collector snapshots, the merged item
  pool, hierarchy/link records (#9060 §11), Metadata copies (#9060
  §12), roadmap rows, milestones + release-milestone close-out
  snapshots (#9060 §4), reconcile findings, and the writer-of-record
  lease row (design §5).
- Additional tenant-store migrations in `src/tenant-store/migrations/`:
  `0002_pm_search_index.sql` (`pm_items_fts` FTS5 title/ref index),
  `0003_pm_quota_snapshots.sql` (`pm_quota_snapshots`),
  `0004_pm_events_snapshots.sql` (`pm_events_snapshots`), and
  `0005_pm_heavy_surface_projections.sql` (indexed projection tables and
  watermarks for sessions, discuss, and conflicts).
- `migrate.ts` — the migration runner: applies pending migrations in
  version order, each in a transaction, and records them in
  `pm_schema_migrations` (the schema-version record). Runtime-agnostic
  over a minimal `SqlDb` surface.
- `load.ts` — loads the `NNNN_name.sql` files as migrations.
- `schema.ts` — the wire shapes the store holds (`BoardDef`,
  `LinkRecord`, `PmMetadataBlock`, `WriterLease`) and their
  validators; the conformance contract against #9060 and the laptop
  collector's output types.
- `sqlite.ts` — a bun:sqlite `SqlDb` adapter for tests/local tooling
  (a tenant DB is SQLite-shaped wherever it lives; Turso/libSQL
  speaks the same dialect).

Invariants carried by the schema and pinned by the test suite:

- **Tenant plane only.** These migrations are never applied to the
  central tenancy DB — no PM content is central (E §2.3).
- **No tokens or keys in any table.** The suite fails if any column
  name in the schema names a token, secret, password, credential, or
  key value.
- **Shapes match #9060 exactly.** Registry / pool / link-record /
  Metadata fixtures in the suite are the collector's landed output
  shapes (`pm-stack/aggregator/src/model.ts`, `board-registry.ts`).

Run the suite:

```sh
bun test        # from this directory
bun run typecheck
```

## Slice 2 — Hosted collector (#12826)

`src/collector/` is the registry-driven multi-board ingest of
design §3, designed to run on Workers Cron Triggers (note:
`pm-stack/pm-service/wrangler.toml` currently declares no `[triggers]`
cron while production collector/refresh adapters remain pending per
`pm-stack/platform/workers.json`, `#14969`, `#14970`):

- `pool.ts` — the same GraphQL pool query the laptop collector runs
  (fields, views, `parent`, `blockedBy`/`blocking`, labels,
  milestones, `subIssuesSummary`) and the parser that maps it to the
  `ProjectPoolItem` / `ProjectAudit` shapes slice 1's schema is
  pinned against. A port, not an import — this package deploys as
  one Worker bundle; the dual-edition conformance suite (design §8
  slice 8) pins the two implementations to identical output.
- `fetch.ts` — one board's paginated snapshot fetch. The board's
  stored ETag rides the first page as `If-None-Match`; a 304 ends
  the run with no page fetches and no writes. GitHub rate-budget
  headers are captured per response.
- `ingest-do.ts` — `IngestDO`, one per board: serializes the board's
  runs and holds its ingest cursors (ETag / last-snapshot watermark)
  and rate-budget state. Derived and rebuildable (design §7
  invariant 6) — losing it costs one full re-fetch, never data.
- `store.ts` — the tenant-DB writes: registry reads, snapshot
  landing (header + pool replacement per board, so a failed board
  keeps its previous pool), Metadata-copy upserts (§12), and
  ingest findings.
- `collector.ts` — `runHostedCollector`: per board, mint a per-org
  App installation token through the injected tenancy seam, fetch,
  and collect; then resolve epic/spawn ancestry over the **merged**
  pool (cross-board chains resolve) and land each board's snapshot.
  Fail-soft per board throughout: a failure records an
  `ingest-failure` finding and never empties another board's pool;
  a board whose rate budget is spent defers with an
  `ingest-deferred` finding.
- `src/worker.ts` (`handlePmServiceScheduled`) — code-only scheduled
  entry point gated by two mutually exclusive optional `PmServiceEnv`
  bindings: `HOSTED_COLLECTOR` (pre-built `CollectorDeps`) or
  `HOSTED_COLLECTOR_CONFIG` (`HostedCollectorConfiguration`, resolved
  through central tenancy and the jurisdiction-selected atomic D1
  binding via `createHostedCollectorComposition`, and required when
  authoritative events capture is enabled). Setting both throws
  `"hosted collector composition is ambiguous"`, and omitting both
  fails closed with `"hosted collector is not configured"`.

Invariants pinned by `test/collector.test.ts`:

- **No token persists.** Tokens are minted per run, used for one
  board's fetch, and dropped; the suite scans every tenant-DB
  table, the DO state, and the run report for the token value.
- **Incremental second runs.** With a stored ETag, a 304 board does
  exactly one conditional request and writes nothing.
- **Writer provenance.** Landed snapshots record `writer='hosted'`
  and the board's writer-lease epoch (design §5/§7).

## Slice 3 — Hosted read API parity (#12828)

`src/read-api/` serves the #9060 §6 shapes from the tenant DB —
the hosted half of design §4's parity list. Read-only throughout:
the store layer issues SELECTs only, and no token is read, minted,
or persisted on this path (E §2.3).

- `genealogy.ts` — the genealogy read model (#9060 §6), ported from
  the laptop aggregator's #9070 implementation: `ancestors[]`
  (parent / historical-parent / primary-parent / spawned-by /
  roadmap / priority), the release derivation, the sentence
  renderer, and the roadmap-row enrichment. A port, not a redesign;
  chain breaks render honestly ("with no epic yet"), never as
  fabricated links.
- `releases.ts` — milestone close-out accounting (#9060 §4), ported
  from the laptop's #9067 implementation: program milestones get
  retroactive counts; release milestones get the close-out record
  (counts split closed / carried-over, the release date, the
  description line). Plus the assembler that serves a stored
  `pm_release_snapshots` row in the same shape.
- `store.ts` — the tenant-DB reads: board summaries (registry +
  latest snapshot audit per board), the merged pool (current
  `pm_items` rows), roadmap rows (stored genealogy overlay wins
  per-field where set; unset fields derive over the pool), and
  release snapshots (stored records first, computed retroactive
  accounting for the rest).
- `api.ts` — the read-API endpoints and their fetch handler:
  `/api/projects.json` (`projects[]` + per-board audit + the merged
  pool), `/api/item/<id>.json` (item + `ancestors[]` + `release` +
  the genealogy sentence; unknown ref → structured 404),
  `/api/roadmap.json` (rows with `priority`/`afterRefs`/
  `releaseRef`), `/api/releases.json` (milestone snapshots).
  Later slices add the M5/CF-5 surfaces (`/api/overview.json`,
  `/api/queue.json`, `/api/program.json`, `/api/quota.json`,
  `/api/events.json`) and the CF-7/M7 indexed heavy-surface readers
  (`/api/sessions.json`, `/api/discuss/<ref>.json`,
  `/api/conflicts.json`). `async-api.ts` mirrors these routes for the
  Worker and adds the hosted-only `/api/search.json` FTS5 endpoint.

Invariants pinned by `test/read-api.test.ts`:

- **The §8 worked example renders end-to-end.** The crate-split
  chain (step #4403 → epic #3447 → design #3195 → roadmap item
  #2056) serves its full ancestor chain, its release, and the
  genealogy sentence through `/api/item/<id>.json`.
- **Honest absence.** A board with no snapshot serves null audit; an
  item with no chain serves empty ancestors and the chain-break
  sentence; an unknown ref 404s. Nothing is fabricated.

### CF-7 indexed negative item reads (#14947)

The hosted async `/api/item/<ref>.json` first probes `pm_items_ref_idx`
with `SELECT 1 ... WHERE ref = ? LIMIT 1`. Missing refs return the same
structured 404 without loading any pool payload rows. Known refs still
load the pool for genealogy parity: this is not the completed indexed
item surface and adds one indexed probe to successful requests.

Projection source: snapshot-landed `pm_items`; migration 0001 creates
its ref index. Rebuild the index with `REINDEX pm_items_ref_idx` (no new
writer or schema). `test/read-api-async.test.ts` records the comparison:
on fixture pools of 0, 1 and 5 rows, negative reads previously materialised
0, 1 and 5 payload rows respectively; now they materialise zero, and
`EXPLAIN QUERY PLAN` must select the covering ref index. Sync/async body
parity remains the response oracle. This is fixture row-count evidence,
not a live hosted latency measurement; production data/binding remain
outstanding.

### CF-7 / M7 indexed heavy-surface readers (#14947, #14107)

The remaining heavy-surface read endpoints are implemented as bounded,
read-only indexed queries:

- `GET /api/search.json` (`src/read-api/search.ts`, hosted-only in
  `async-api.ts`): FTS5 `bm25` search against `pm_items_fts` (migration
  `0002_pm_search_index.sql`), deduplicated by `ref` with
  `SEARCH_DEFAULT_LIMIT = 50` and `SEARCH_MAX_LIMIT = 200`. Covers item
  titles and refs only (no issue bodies).
- `GET /api/sessions.json` (`src/read-api/heavy-projections.ts`,
  migration `0005_pm_heavy_surface_projections.sql`, served by both
  `api.ts` and `async-api.ts`): bounded indexed `SELECT` + `COUNT(*)`
  over the sessions projection (`state`, `ref`, `session_id`, `limit`
  default `50` / max `200`, `offset`); returns `503` until its
  watermark row is written by `rebuildSessionsProjectionAsync`.
- `GET /api/discuss/<ref>.json` (`src/read-api/heavy-projections.ts`,
  served by both `api.ts` and `async-api.ts`): bounded indexed entries
  for `<ref>` (`limit`, `offset`); returns `400` on malformed
  percent-encoding or missing ref and `503` until rebuilt by
  `rebuildDiscussProjectionAsync`.
- `GET /api/conflicts.json` (`src/read-api/heavy-projections.ts`,
  served by both `api.ts` and `async-api.ts`): strictly read-only
  (`CONFLICTS_RESOLUTION_POLICY = "blocked on #1282 trust rulings"`),
  accepting `status` (`open` or `resolved`), `ref`, `limit`, and
  `offset`; returns `400` on invalid `status` and `503` until rebuilt
  by `rebuildConflictsProjectionAsync`.

## H4 slice — surface C agent request acceptance (#14262)

`src/agent-front-door.ts` layers the component H design §§4.2/4.5
policy on the shared H1 JWT verifier. `resolveAgentFrontDoor(token,
tenantId, deps)` accepts only an agent-only token, with a single
audience and `scope === binding_id === requested tenant` (never `*`).
Its signed lifetime is at most 900 seconds. It returns only the
`agent` role, even when the owning account has broader live roles.

The injected `loadCredential(jti)` must read **live central tenancy
metadata on every invocation**, never a cached token or secret. The
metadata must match the resolved owner account/binding, tenant and
audience; its lifetime is at most 30 days and contains the token's
lifetime. Missing, revoked or inconsistent rows deny immediately.
`resolveAccountId` and `loadRoles` remain H1's trusted live-tenancy
adapters; the latter must reject inactive accounts/bindings and load
tenant-scoped grants. The audience is trusted deployment configuration,
not caller input. Every accepted request awaits an attribution audit
(`jti`, owner account/binding, tenant); an audit failure denies.
Actions still need their own operation/outcome audit at the API layer.

This is an unwired acceptance seam, **not a production surface**.
Provisional provider contract: `jti` names the revocable credential
metadata handle, `scope` is the tenant binding, `roles` is `["agent"]`.
No token/secret values are stored by this module.

Focused oracle tests live in `test/front-door.test.ts` alongside H1:

```sh
cd pm-stack/pm-service && bun test test/front-door.test.ts
```

## H4 slice 2 — issuance, metadata store, exchange, surface C HTTP (#14262)

`src/agent-credentials.ts`, `src/agent-credential-store.ts`, and
`src/surface-c-api.ts` complete the H4 server-side path on top of the
acceptance seam above:

- **Issuance** (`issueAgentCredential`): minted from the H2 owner
  session (the front-door-resolved principal). Only `owner` /
  `orchestrator` sessions mint; the tenant is the session's own
  binding, exactly one tenant, never `'*'`; TTL is at most 30 days,
  rotation by re-issuance. The secret is generated at issuance,
  returned exactly once, and never stored.
- **Metadata store**: the central tenancy plane (E's `credential`
  home), NOT a tenant-DB migration — the tenant plane holds no
  credential rows. A row is metadata (`jti`, owner
  `account_id`/`binding_id`, `tenant_id`, audience, lifetime,
  revocation stamp) plus a SHA-256 digest of the secret so the
  exchange can verify a presented secret; presenting the digest
  itself does not authenticate. In-memory and `SqlDb` adapters are
  provided; every read is live, so revocation by `jti` lands within
  one request.
- **Exchange** (`exchangeClientCredentials`): the surface C
  client-credentials flow. A live, unrevoked, unexpired credential
  plus its secret exchanges for an audience-bound token with a
  15-minute TTL and no refresh token; signing is injected (the
  provider owns the keys). All failures are one `invalid_client`.
- **HTTP** (`createSurfaceCHandler`): `POST /api/agent-credentials`
  (owner session; the 201 is the only response that ever shows a
  secret), `DELETE /api/agent-credentials/<jti>` (owner-scoped
  revocation), `POST /oauth/token` (the exchange), and
  `GET /api/agent/whoami` — a protected resource accepted only
  through `resolveAgentFrontDoor`, returning the agent principal
  plus its audit attribution (`jti` + owning account/binding).

Remaining before H4 closes: the browser issuance UI (the API above
is its backend) and wiring this handler into the deployed Worker
entry with the real H2 session resolver and provider signer.

Oracle tests live in `test/agent-credentials.test.ts`:

```sh
cd pm-stack/pm-service && bun test test/agent-credentials.test.ts test/front-door.test.ts
```

Dispatch this command remotely using Fleet; no production credentials
are needed (tests sign ephemeral fixture tokens).

## H4 slice 3 — browser issuance UI (#18169)

`src/agent-credentials-ui.ts` serves `GET /agent-credentials`,
the browser front end for the Surface C API above, mounted in
`src/worker.ts` after the H3 browser-session gate (401
unauthenticated when `BROWSER_OAUTH` is configured) and before
the tenant-store check — it is a session page, not a tenant-DB
surface, so it renders while the tenant store is unconfigured.

- **Mint form** (tenant id, audience, optional TTL): a same-origin
  `fetch` POSTs JSON to `POST /api/agent-credentials`; the H3
  session cookie rides the call and the API re-resolves the owner
  session live. The returned secret is displayed exactly once
  with a copy-it-now warning; the page stores nothing (no
  localStorage, no cookie) and is served `cache-control:
no-store`.
- **Revoke form**: `DELETE /api/agent-credentials/<jti>` against
  the same live session.
- Until `SURFACE_C` is configured the API calls fail honestly
  (503 / 401) and the page surfaces that error verbatim — it
  never pretends to mint. The production token signer (#9077)
  remains H4's long pole, unchanged by this slice.

Oracle tests live in `test/agent-credentials-ui.test.ts`:

```sh
cd pm-stack/pm-service && bun test test/agent-credentials-ui.test.ts
```

## CF-5c — async serving substrate + Worker entry (#14969)

The read API was born over the synchronous `SqlDb` surface, whose
only adapter is bun:sqlite — fine for tests and local tooling, but
a Worker cannot run it, and the tenant plane (Turso/libSQL over
HTTP) is async. This slice adds the async twin without touching
the synchronous path's behaviour:

- `src/tenant-store/libsql-http.ts` — `AsyncSqlDb` (the one method
  the read path needs) and `libsqlHttpDb`, its adapter over the
  libSQL server protocol (Hrana v3 over HTTP, plain fetch). The
  tenant DB URL/token live only in the adapter's closure, supplied
  from Worker secrets; nothing on the read path reads, logs, or
  persists a token (E §2.3).
- `src/read-api/async-store.ts` — the four read loads awaited.
  Every SQL string and row→shape mapping is imported from
  `store.ts` / `collector/store.ts` (whose mappings were extracted
  for exactly this sharing), so the served shapes cannot drift.
- `src/read-api/async-api.ts` — the same four routes over the
  async store; `test/read-api-async.test.ts` pins every route's
  status and body byte-identical to the synchronous handler's.
- `src/worker.ts` + `wrangler.toml` — the Worker entry. `/health`
  reports `{ ok, service, version, deployedAt, ageSeconds }` with
  the VERSION and DEPLOYED_AT vars the
  deploy workflow stamps per deploy. Authenticated API reads require a
  live `TENANCY_DB` mapping from `binding_id` to an active `tenant_db`
  row; only the matching `PM_TENANT_US_D1`, `PM_TENANT_EU_D1`, or
  `PM_TENANT_FEDRAMP_D1` binding is selected. Missing mappings and
  stores fail closed; a configured single-store fallback is never used.
- `src/collector/store.ts` — `landSnapshotAsync` lands the header,
  board delete, item inserts and valid Metadata copies as one D1
  `batch`; the statements come from the same builders as the
  synchronous landing. The D1 binding must therefore expose `batch`
  (the `D1AtomicDatabaseLike` capability); read paths keep the
  read-only binding.
- Production Code+PKCE composition is built from `PM_AUTH_DB`,
  `TENANCY_DB`, and the configured OAuth provider vars/secrets. The
  D1 store holds pending PKCE state, opaque browser sessions, and an
  append-only session audit; provider token values are not persisted.
  The Wrangler configuration declares public database IDs, the OAuth
  client ID, endpoints and a deployment-specific tenant pin. Supply
  the client secret separately.
- `.github/workflows/pm-service-deploy.yml` — the design §4
  versions standard: test, `wrangler versions upload` stamped
  with the full commit SHA and timestamp, health gate after
  promotion (`scripts/check-health.mjs`), and rollback by promoting
  the prior version if the exact-SHA or age check fails. Cloudflare
  does not provide Version URLs for Workers with Durable Objects.

```sh
cd pm-stack/pm-service && bun test && bun run typecheck
```

### Browser identity activation and rollback (#14866, #9077)

1. Check the production Worker revision and retain the previous Cloudflare
   version ID. Confirm Access protects the console host and the edge forwards
   `/login`, `/oauth/callback` and `/logout` to PM_SERVICE. Direct
   workers.dev access remains health-only. Register the exact HTTPS callback
   URI on the selected OAuth client. Supply its own client secret to the
   Worker. Never reuse a secret when changing providers.
2. Verify `PM_BROWSER_BINDING_ID`, `PM_BROWSER_JURISDICTION` and
   `PM_BROWSER_DATABASE_ID` against both the active user_hosted D1 record
   in central tenancy and that region’s configured D1 binding. This Worker
   serves one PM database. Another tenant needs its own deployment or
   explicitly partitioned storage before gaining access.
3. For Google, perform an upstream sign-in while independently authenticated
   to the target tenancy account through an existing linked door. Verify
   both identities. In the serialized tenancy control plane follow
   [linkDoor](../../pkgs/id/hosted-worker/src/identity-link.ts) with the
   authenticated session and fresh Google proof. Commit the link and
   identity_link_event together atomically. Require a matching actor
   binding, active account, provider subject and audit event on readback.
   Keep the original door. A missing session, ambiguous ownership, a
   historical link to another account or an unavailable transactional
   adapter stops activation. Never match emails, copy a laptop provider
   row without proof, or infer identity from the single owner record.
4. For devtoday, register the client and exact callback in the provider
   registry. Set that client's `binding_ids` map from the verified
   provider account ID to the matching active tenancy binding. Verify
   the existing devtoday link matches the signed subject. The ID token
   must include the binding, roles, jti and nonce. Google authenticates
   a subject only. In both modes the Worker resolves actual permissions
   from live D1 grants on every request.
5. Test a fresh authenticated login, a private PM read and logout. Check
   session audit event counts without logging credentials. Confirm that
   a different account gets no data, reusing state fails and denied
   callbacks stop at 403. Monitor callback failures, 503s, access
   denials and unexpected session volume alongside the SHA health gate.
   The signed fixture and SQLite-backed tests cover revocation and a
   concurrent callback without modifying any live grants.
6. On regression, promote the captured version with the deploy workflow's
   `rollback_version` input, verify production health and the Access gate,
   and retain both databases and prior provider credentials. Revoke any
   incorrect link using the audited unlink ceremony with a surviving
   active door. Preserve the audit trail. Clients with pre-upgrade
   sessions must sign in again.

## CF-5d — M5 read waves over tenant-DB projections (#14970)

First wave of the CF-5 programme's M5 surfaces. Per-surface record:

- **Overview — moved.** `GET /api/overview.json`: pool-wide totals
  (boards / items / open / closed / merged / drafts) and breakdowns
  by state, status, area, horizon, kind, and content kind, plus the
  board summaries it derives from.
- **Queue — moved.** `GET /api/queue.json`: the open pool grouped
  by project Status, split into `blocked` (held by a still-open
  pool item) and `readyRefs` (no live blocker) — the hosted half of
  the console's Now/queue family.
- **Program — projection implemented.** `GET /api/program.json` and
  `GET /program` share `programFromPool`: Epic groups (including all
  cross-board header/child rows), missing headers, and unassigned items.
  HTML shows per-board snapshot stamps and absence, distinct from render
  time. This is the Project-pool view, **not** the laptop's full editorial
  program or health summaries; those inputs are not in this projection.
- **Quota — read contract and dashboard landed.** `GET /api/quota.json`
  and `/quota` read the latest `pm_quota_snapshots` row. The JSON carries
  `latestSnapshotAt` and `snapshotId`; the page shows the source, snapshot
  time, and stored quota payload. Until the quota projection writer lands
  its first row, the JSON returns 503 and the page says the projection is
  not loaded; neither reports invented zero usage. This slice adds no
  writer or dashboard cutover.
- **Events — captured-page reader implemented (not full service parity).**
  `GET /api/events.json` and the read-only `/events` HTML page read the latest
  `pm_events_snapshots` row by source
  timestamp, receipt timestamp, then snapshot ID (descending). The API returns
  `{generatedAt, source, freshness: {latestSnapshotAt, snapshotId}, page}`;
  `page` preserves the copied source events, health, activity coverage/gaps
  and pagination unchanged. Source cursors are evidence only, not hosted
  continuation tokens. All query parameters return 400 rather than silently
  ignoring filtering/pagination; API POST remains 404 (HTML POST is 405).
  Missing projection returns API 503 with null freshness; the HTML page answers
  200 with explicit unloaded/null freshness instead of an empty history. The HTML
  escapes metadata and the complete captured page, labels source evidence as not
  hosted guarantees, and offers no pagination controls. Malformed JSON or a
  missing/non-array `events` field fails loudly (individual event/health fields
  are opaque source data). This HTML slice adds zero writes (#14865); rollback
  removes its dashboard route/rendering, with no schema or route flip performed.
  The code-only writer adapter `landEventsSnapshot` / `landEventsSnapshotAsync`
  now inserts one copied page atomically; it requires explicit-offset timestamps
  and normalizes source and receipt times to UTC ISO-8601 with fixed
  millisecond precision. The fixture oracle compares the JSON round-trip to the
  source page, including health, pagination, and activity coverage/gaps.
  `captureAuthoritativeEventsPage` is an explicit fetch-and-land adapter for
  the aggregator's `/api/events.json` page: it validates the page-level source
  snapshot timestamp, preserves the full JSON page verbatim, and sends it
  through the async atomic writer. Receipt time is sampled only after the
  source page has been read and validated; snapshot IDs combine that timestamp
  with a UUID so same-millisecond captures do not collide. It has no runtime
  caller or production schedule; `PM_AGGREGATOR_EVENTS_URL` names the source and an optional
  `PM_AGGREGATOR_EVENTS_TOKEN` secret binding is used only in the request
  header, never stored or returned. Endpoint credentials and deployment wiring
  remain outside this code-only slice. It adds one insert per explicit
  invocation and no writes to the existing collector/read path (#14865);
  production binding and live cutover remain gated by #14969.
- **Stayed (later waves):** board and roadmap already serve as the
  §6 routes above; quota/events writers, full events query parity, today, digest, reports,
  /aa, and /chat remain on their current stacks. Their data is not
  in the tenant projections yet, so their waves land their
  projection first — nothing here fabricates them.

The overview, queue and program JSON routes are pure derivations in
`src/read-api/waves.ts` over the projections the existing routes already
read (merged pool + board summaries), served by both handlers (`api.ts` /
`async-api.ts`); the async parity suite pins them byte-identical. The
program HTML route uses those same loaders and pure derivations.

- **Freshness visible:** every wave response carries `freshness` —
  the per-board latest snapshot stamps and the newest as
  `latestSnapshotAt` (null when no snapshot has landed).
- **Write-amplification check (#14865 gate):** zero new writes.
  This wave adds no projection, table, or write path; it issues
  only the SELECTs the existing routes already issue, so the
  collector's snapshot landing remains the sole writer.
- **Live cutover** still depends on #14969's tenant-plane binding and
  deployment evidence. The #14866 ruling (comment 7189808145) authorizes
  D1 for board data; it is not an owner-approval gate. This code-only
  wave does not configure that binding, deploy, or flip any route. Until
  a tenant store is configured the Worker returns the designed 503.

## Slice 4 — dashboard surfaces (#12829)

`src/dashboard/dashboard.ts` serves the design §4 V1 parity list as
server-rendered HTML, read through the same async loads the JSON API
uses, so a page and its JSON twin cannot disagree. The Worker routes
dashboard paths first and falls through to the API for the rest.

| Path          | Page                                                                                |
| ------------- | ----------------------------------------------------------------------------------- |
| `/`           | every board in the registry, its latest snapshot and status counts                  |
| `/board/<id>` | one board's items from its latest snapshot                                          |
| `/item/<ref>` | item detail: genealogy header (root first), sentence, release, after, fields        |
| `/roadmap`    | overall priorities (rows grouped by priority) and the per-project roadmap (by area) |
| `/program`    | Epic groups, missing headers and unassigned pool rows, with snapshot freshness      |
| `/releases`   | milestone close-out cards with carried-over epics                                   |
| `/attention`  | open reconcile findings plus the coverage checks over each board's snapshot         |
| `/quota`      | latest quota projection with source and snapshot freshness; honest absence          |
| `/events`     | latest captured events snapshot page with source freshness; honest absence          |

GETs only (anything else is a 405), SELECTs only, no token on the
path. Absence renders as absence: a board with no snapshot says so,
an unknown board or item is a 404 page, and quota shows no numbers it
cannot back (#14065). The `/quota` page remains available when no
snapshot has landed and says that explicitly. Pages return the same 503
as the API until the tenant store secrets are set.

Not in this slice, each tracked separately: quota/usage data in the
tenant store, the Kaneo/Pad/Grist embeds, dispatch intake, the console
gate, push notifications and the AA extras.

## Reconcile engine, verify-only (#19427)

`src/reconcile/engine.ts` is the engine-first half of the hosted
`ReconcileDO` (design §5, #12831). `reconcileBoard` takes one board
snapshot: the pool rows, plus the parsed Metadata block from each
item's body. It returns the findings and the mutation plan the
reconcile would apply. It applies nothing (`applied` is always 0),
reads no lease, and writes no row. `findingRow` gives the
`pm_reconcile_findings` row a finding would be recorded as.

The checks are ported from the laptop aggregator's implementations
of the same rules:

- **Primary parent (#9060 §3):** at most one `primary-parent/` label,
  naming a known epic. It must agree with the native parent or name
  one of its ancestors. Violations are reported and never resolved.
- **Metadata mirroring (#9060 §12):**
  - A missing or invalid block gets a planned write. Its parent is the
    native parent, or a single resolvable `primary-parent/` or `epic/`
    label.
  - An unresolvable or ambiguous parent is a needs-triage finding.
  - A valid block that disagrees with the native parent is a finding.
- **Additive labels (#9060 §10; design §7 invariant 5):**
  - A block-named epic parent that the native slot does not carry is
    mirrored to `primary-parent/<slug>`, by adding it.
  - Mirroring that would need a removal is a finding.
  - The plan has no remove operation.
- **Closure gates (#9060 §7):** a closed epic whose subtree still holds
  open work is reported, with each blocker named under its gate
  condition.

Every planned mutation carries the writer, epoch and check it came
from (design §7 invariant 2). Lease wiring and epoch re-checks are the
sibling slice #19428.

The conformance fixtures are `test/fixtures/reconcile-conformance.json`:
board snapshots with the findings and plan the spec requires.
`test/reconcile-engine.test.ts` runs every case. Over all of them it
also checks that:

- nothing is applied;
- no label is removed;
- every mutation carries its provenance;
- every generated block passes `validateMetadataBlock`;
- input order does not change the report.

```sh
cd pm-stack/pm-service && bun test test/reconcile-engine.test.ts
```

## MCPX client management & Cloudflare Access fallback

- **Optional MCPX client management** (`src/mcpx-client-ui.ts`,
  `src/mcpx-client-admin.ts`, `src/mcpx-bootstrap-mint.ts`,
  `src/mcpx-client-configuration.ts`): serves `GET /settings/mcpx-clients`,
  `/api/mcpx/clients*`, and `POST /api/mcpx/bootstrap/mint` (backed by the
  `MCPX` service binding to `mcpx`'s `McpxBootstrapEntrypoint` and
  `PM_AUTH_DB`). Fails closed with `404` unless `PM_MCPX_MANAGEMENT = "enabled"`,
  `PM_MCPX_OWNER_ACCOUNT`, `PM_MCPX_OWNER_BINDING`, `PM_MCPX_OWNER_SUB`,
  `PM_AUTH_DB`, and `PM_OAUTH_ISSUER = "https://accounts.google.com"` are
  all configured.
- **Agent-login management, all tenants** (`src/agent-credential-d1.ts`,
  `src/agent-credentials.ts`, `src/surface-c-api.ts`): with
  `PM_MCPX_MANAGEMENT = "enabled"` and `TENANCY_DB` bound, an
  owner/orchestrator session manages agent logins for every tenant
  from `GET /settings/mcpx-clients` (and `GET /agent-credentials`):
  `GET /api/agent-credentials` lists metadata across tenants
  (never digests), `POST` mints for any active tenant recorded
  under that tenant's owner, `DELETE /api/agent-credentials/<jti>`
  revokes, and `GET /api/agent-credentials/audit` shows lifecycle
  attribution. Each login still scopes to exactly one tenant;
  secrets are shown once and only digests stored. Management needs
  no token signer, so it works before the surface C exchange is
  composed; `POST /oauth/token` and `GET /api/agent/whoami` answer
  an honest `503` until then. The PM Android app is a Trusted Web
  Activity over this console, so it gains the same management with
  no app release.
- **Optional Cloudflare Access JWT fallback** (`src/cloudflare-access.ts`):
  verifies RS256-signed `cf-access-jwt-assertion` (or `CF_Authorization`
  cookie) against the team domain JWKS, checking issuer, audience,
  `exp`/`nbf`/`iat` (60s skew), `email_verified`, and lowercase owner email
  allowlist before resolving the pinned owner principal against live
  `TENANCY_DB` tables. Never trusts ambient identity headers; fails closed
  unless `ACCESS_TEAM_DOMAIN`, `ACCESS_AUD`, `ACCESS_OWNER_EMAILS`, and the
  `PM_MCPX_OWNER_*` vars are all set (`wrangler.toml` pins
  `ACCESS_TEAM_DOMAIN` and `ACCESS_AUD` for `pm.security.cab`;
  `pm-service-deploy.yml` supplies `ACCESS_OWNER_EMAILS` at deploy time).

## Scheduling, deployment & CI posture

- **Worker bindings & scheduling (`pm-stack/pm-service/wrangler.toml`):**
  Binds `BOARD_DO` (`BoardDO`), three D1 databases (`TENANCY_DB` /
  `id-hosted-tenancy`, `PM_AUTH_DB` / `pm-auth`, `PM_TENANT_US_D1` /
  `pm-service`), and the `MCPX` service binding (`service = "mcpx"`,
  `entrypoint = "McpxBootstrapEntrypoint"`). Also declares public OAuth
  metadata, tenant-pin vars (`PM_BROWSER_*`), and Cloudflare Access
  metadata (`ACCESS_TEAM_DOMAIN`, `ACCESS_AUD`). No `[triggers]` cron is
  declared in `wrangler.toml` yet; `pm-stack/platform/workers.json` tracks
  production adapters for the scheduled collector and quota/event refresh
  under `#14969` and `#14970`.
- **Release workflow (`.github/workflows/pm-service-deploy.yml`):**
  Runs on pushes to `main` touching `pm-stack/pm-service/**`,
  `pm-stack/platform/workers.json`, or
  `.github/workflows/pm-service-deploy.yml`, and on `workflow_dispatch`
  (with optional `rollback_version`), running `bun test` and
  `bun run typecheck` before deploying and health-gating `/health`.
- **Nightly test workflow (`.github/workflows/pm-stack-tests.yml`):**
  Runs nightly at `17 7 * * *` UTC and on `workflow_dispatch` (registered
  in `doc/fleet-schedule-registry.md` Surface 4).
