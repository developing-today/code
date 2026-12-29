# atlas-search Worker

The cross-database search surface (developing-today/code#6788):
a Cloudflare Worker that pulls all Atlas databases for search
through the fleet search service; for each query it stores a
**Durable Object**, automatically inserts the query as an
**embedding** (the pinned Snowflake space — see `src/space.ts`),
and caches the result **indefinitely** (no TTL/eviction in v1).

## Shape

- `src/index.ts` — the inbound gate and routing. Normalization
  and keying live in `src/key.ts`; index.ts calls `queryKey`
  directly only for the inspect/purge routes (search keying runs
  in `src/search.ts`).
- `src/cache_do.ts` — the `QueryCache` DO (`QUERY_CACHE` binding, `wrangler.toml` migration `v1` and `cloudflare.config.ts`): one per query key;
  check-and-fill runs inside the DO so a fan-out happens once.
  State machine: absent → embedded → complete; the embedding is
  persisted before the search runs.
- `src/watermark_do.ts` (pure core in `src/watermark.ts`) — the
  `WatermarkCoordinator` DO (#18630, `WATERMARK` binding): one
  instance per deployment that monotonically records the highest
  `versions.corpus_watermark` observed from search responses and
  ignores/logs any regressed value.
- `src/service.ts` — calls to `fleet serve search`
  (`POST /v1/embed`, `POST /v1/search`) via the
  `atlas-search.security.cab` tunnel hostname + Cloudflare
  Access service token. Search requests explicitly state the
  `hosted-per-user` disclosure context (#12622, `CONTEXT` in
  `src/space.ts`, typed as `DisclosureContext`) and this client's
  `personal` tier ceiling. The service enforces this client's
  `personal` tier ceiling, and the Worker enforces it too: every
  search response's `effective_ceiling` is checked against the
  pinned ceiling and a mismatch is refused (502) before anything
  is cached. The Worker holds no Turso credentials
  and keeps no shard list (new `atlas-core-*` databases join the
  fan-out through the service's manifest discovery).
- `src/key.ts` — query normalization and DO keying. The key is
  sha256 over the canonical key material (`KEY_SCHEMA` 4): the
  normalized query plus `"v": 4`, the effective ceiling (#8625),
  the disclosure context (`hosted-per-user`, #12622), the
  canonical corpus scope (#16880), model revision, vector table,
  and k. Requests carrying a cache authorization use
  `TENANT_KEY_SCHEMA` 5 (#10166, binding tenant and policy epoch)
  and Launchpad-scoped requests use `LAUNCHPAD_KEY_SCHEMA` 6
  (#30921, binding the Launchpad user). A cached entry is never
  served across ceilings, corpus scopes, disclosure contexts,
  tenants/epochs, Launchpad users, or embedding spaces; entries
  keyed under schemas v1–v3 are orphaned, never served.
- `src/measurement.ts` — the D1 hot-cache measurement report
  (#13107; design #9134 §7): the §7 counters (hits, skips,
  revalidations per class and tenant; stale_serves, expected
  zero; estimated Turso cost avoided; D1 bytes per tenant vs
  quota) rendered as a report for #9098's economics prototype.
  Pure accumulator + renderer, fed by the read path (follow-on 4).
- `src/admission.ts` — the D1 hot-cache admission policy (#13103,
  #9134 design §3/§5): heat counters, heavy-query immediate
  admission, per-tenant quotas (tier weights 1:4:16, 5% floor),
  entry size cap, negative-result TTL, and the LRU eviction sweep.
  Pure policy, not yet wired into the read path (follow-on 4).
- `src/freshness.ts` — the D1 hot-cache freshness evaluator
  (#13101; design #9134 §1): pure per-class watermark/TTL rules
  with fail-safe degradation, plus the tenant watermark read seam.
  Pure evaluator; composed with the D1 store (#13100) by
  `src/read_path.ts` (#13105), still unwired from `src/search.ts`.
- `src/read_path.ts` — the D1 hot-cache read-path composition
  (#13105, follow-on 4 of 6 under #9134): composes `src/hot_cache.ts`
  and `src/freshness.ts` with fail-safe fallback and skip logging.
  Implemented and unit-tested as a library module; not yet wired
  into the live `src/search.ts` request path.

## Endpoints

- `GET /health` — open liveness (`{status: "ok", service: "atlas-search-worker"}`);
  non-GET requests fall through to `404 not_found`.
- `GET /version` — open; deployed commit (`VERSION` var, #15793) plus
  Cloudflare version id/tag when `CF_VERSION_METADATA` is bound (#18610);
  non-GET requests return `405 method_not_allowed`.
- `POST /v1/search` `{query, k?, session?, no_cache?, realtime?, launchpad_user?}` — gated (`Authorization:
  Bearer <GATE_TOKEN>`). Returns `{cache: "miss"|"hit", key,
  query, result, meta}`. Optional `launchpad_user` (#30921, 1–128 chars
  of `[A-Za-z0-9._:-]`) scopes the search under `LAUNCHPAD_KEY_SCHEMA` 6
  and the `secret-bearing` ceiling; invalid values return `400 bad_request`.
- `GET /v1/cache/inspect?query=..&k=..` — gated; DO metadata
  readback (embedding presence/dims/validity, result presence,
  hit count, timings). The proof/audit surface.
- `POST /v1/cache/purge` `{query, k?}` — gated with the same
  `GATE_TOKEN`; removes exactly that normalized query/config cache
  entry. The query key is a SHA-256 digest, so per-prefix purge
  cannot enumerate matching entries without a separate index and is
  intentionally not provided.
- `POST /mcp` — gated by `AGENT_TOKENS` identities when configured,
  otherwise the same `GATE_TOKEN`; a stateless MCP (Model Context
  Protocol) Streamable HTTP endpoint (#8625)
  exposing one tool, `search`, over the exact same execution
  path as `POST /v1/search` (pinned `hosted-per-user` context,
  per-agent ceiling from `AGENT_POLICY` defaulting to the surface
  pin `personal`, same Durable Object cache namespaced per query
  and ceiling — an MCP search and a REST search for the same query
  share one cache entry only when the ceilings match). Cache purge and
  inspect are deliberately not MCP tools: purge is a write and
  inspect is an operator/audit surface. Callers authenticate by
  `AGENT_TOKENS` identities — each search runs under that agent's
  policy ceiling and is audit-logged with it, and optional per-agent
  `corpora` allowlists (#16880, `src/mcp_policy.ts`) travel with the
  request/cache key and are verified against `effective_corpora` before
  answering or caching. The laptop's mcpx connects
  to this endpoint as its `atlas` server (remote transport,
  bearer auth expanded from the daemon's environment).
- `POST /v1/admin/retained/audit` `{object, version}`,
  `GET /v1/admin/retained/compare?object=&from=&to=`,
  `POST /v1/admin/retained/report`, and
  `POST /v1/admin/retained/promote` `{class}` — gated (`GATE_TOKEN`);
  retained-object audit, comparison, on-demand report, and
  class-promotion routes (#9140 slices 5–7; see
  `Retained objects` below). Return `503 retained_off` when
  `RETAINED` is unbound, `405 method_not_allowed` for wrong HTTP methods
  on those four paths, `404 not_found` for unknown `/v1/admin/retained/*`
  subpaths, and `404`/`409` on audit or retention-report domain errors
  (`family_mismatch`, `unknown_retention_class`, `not_earned`, or
  `RetainedObjectError`).
- Error envelope (`src/index.ts`): HTTP errors return
  `{error: {code, message}}`. Missing/invalid bearer tokens return
  `401 unauthorized`, JSON bodies over 64 KiB on `POST /v1/search`,
  `POST /v1/cache/purge`, `POST /v1/admin/retained/audit`, and
  `POST /v1/admin/retained/promote` return `413 payload_too_large`,
  malformed JSON or invalid fields return `400 bad_request`, non-POST
  `/mcp` returns `405 method_not_allowed` (`Allow: POST`), malformed
  `AGENT_POLICY` fails `/mcp` closed with `500 policy_misconfigured`,
  malformed Durable Object payloads on `/v1/cache/inspect` or
  `/v1/cache/purge` return `502`, and unmatched paths return
  `404 not_found`.

## Deferred cache policy triggers (#6805)

- Add corpus generation to the cache key at the first same-space
  re-ingest that changes more than 5% of chunks, or on a user-visible
  stale-result complaint.
- Add an LRU sweeper when there are 10,000 cached queries or 1 GB of
  aggregate cache storage. Until then, entries have no TTL.

## D1 tenant hot cache (#9134, flag off)

The `HOT_CACHE` D1 binding and the store module in
`src/hot_cache.ts` implement §8 item 1 of the D1 tenant hot cache
design (`doc/2026-11-23T08-06-00Z_design_atlas_d1_tenant_hot_cache/`):
the §5 `hot_cache` schema (migration `migrations/0001_hot_cache.sql`)
plus get/put/touch/evict primitives. The tier is gated by
`HOT_CACHE_ENABLED` (default `"false"`), but the store is not yet
wired into the request path at all: nothing in the Worker calls
it outside tests, so the flag alone does not activate the cache —
with the flag on and the binding present, the Worker still never
touches D1 and the read path is unchanged. Freshness (`src/freshness.ts`, #13101), admission/eviction
(`src/admission.ts`, #13103), measurement (`src/measurement.ts`,
#13107), and the read-path composition (`src/read_path.ts`, #13105)
are implemented and unit-tested as library modules, but remain
unwired from `src/search.ts`. The
`atlas-hot-cache` database is provisioned as
`38a3e95d-163b-49f9-abf4-eeea4cf77cbb`; the same real id is committed
in `wrangler.toml` and `cloudflare.config.ts`.

Invalidation (§8 item 5, #13106) is implemented in
`src/invalidation.ts` over the tenant-state and purge-audit tables
of migration `migrations/0002_hot_cache_invalidation.sql`:
consumption of the per-tenant invalidation events that ride on
ingest completion records (the design's v1 piggyback transport)
drops the tenant's Class C entries and sets forced-revalidation,
and the audited operator purge deletes all of a tenant's classes as
a store operation. Neither is wired into the request path yet:
event consumption is invoked by the ingest-completion consumer and
the purge is operator-only, never called by automated paths;
read-path integration (#13105) is what consults the recorded state.

## Retained objects (#9140, writers off)

`src/retained_object.ts` is build slice 1 of the recommendation, search
history and retention record
(`doc/2026-11-24T15-00-00Z_design_atlas_recommendations_history_retention/`):
the shared envelope, the four retention classes (`hot-short`,
`recommendation`, `search-history`, `snapshot-audit`) and an append-only
store over migration `migrations/0003_retained_objects.sql`, in the same
D1 database as the hot cache. A class may lengthen its window or raise its
keep-newest floor, never go below the design default: the store and the
table's CHECKs both refuse it. Every class starts disabled, so nothing is
written until a family's writer lands and its class is enabled.
Search-history query text is dropped unless the class allows it.

Slice 2 (`src/recommendation_history.ts`): when the recommendation
accumulator has a `RETAINED` D1 binding and the `recommendation` class is
enabled, each new pinned snapshot is kept as one `recommendation` version
whose inputs name the parent snapshot and whose payload (rule id, input
digest, ordered items with scores) the same parent reproduces. Keeping it
is best effort and never fails a start.

Slice 3 (`src/search_history.ts`): `POST /v1/search` takes an optional
`session` (1 to 128 of `A-Za-z0-9._:-`). With a `RETAINED` binding and the
`search-history` class enabled, each answered search in that session is
kept as the next version of `search-session:<session>`: `k`, hit or miss,
and the returned chunk refs. The query text is dropped unless the class
allows it. Keeping it is best effort and never fails a search.

Slice 4 (`src/hot_snapshot.ts`, `migrations/0004_retained_objects_retirement.sql`):
each new pinned snapshot in the accumulator also captures its top
`HOT_WINDOW` (10) items as the next `hot_snapshot` version of
`hot:<tenant>/<subject>` under `hot-short`, when that class is enabled.
After each capture the store retires every version older than the class
window and outside its keep-newest floor. Retiring marks a version cold
(`retired_at_ms`); nothing is deleted.

Slice 5 (`src/audit_report.ts`): the admin before/after report.
`POST /v1/admin/retained/audit {object, version}` pins a stored version
into the `snapshot-audit` set (a copy under `audit:<object>`, refused while
that class is disabled). `GET /v1/admin/retained/compare?object=&from=&to=`
compares two pinned versions and reads only the audit set: changed payload
fields, added, removed and moved items, score changes (only within one rule
id), and added or removed search result refs. Both routes sit behind the
gate token and answer 503 without a `RETAINED` binding.

Slice 6 (`src/retention_report.ts`, `migrations/0005_retention_modes_and_reports.sql`):
retention wiring after the rule engine design (#6041). Every class has a
mode and starts in `dry-run`, where nothing is retired. A report lists, per
class, the live versions past the class window and outside its floor
(action `report-only`, or `cold-tier` once live), the versions the floor
protected, and deltas against the previous report of the same kind; it
names versions by id only. `promoteClass` moves a class to `live-cold` only
after it appears unchanged in the two latest scheduled reports, and
changing a class's window or floor returns it to `dry-run`. Nothing
deletes. `POST /v1/admin/retained/report` runs an on-demand report, which
never counts toward promotion.

Slice 7 (`runScheduledCycle`, the `scheduled` handler and the `[triggers]`
cron in `wrangler.toml`, every six hours at minute 17): each cron event
stores a scheduled report under run id `scheduled-<cron time>`, then
retires what that report lists in `live-cold` classes, at most 200 objects
per cycle (the rest wait for the next). A repeated delivery of the same
cron time finds its report stored and does nothing. Without a `RETAINED`
binding the handler does nothing. `POST /v1/admin/retained/promote {class}`
is the reviewed step that moves a class to `live-cold`; it answers 409
`not_earned` until the class's two latest scheduled reports agree, and 404
for an unknown class.

Query archive (#9099 §4, slice G3; `src/query_archive.ts`,
`migrations/0006_query_archive_class.sql`): migration 0006 adds the
`query-archive` class to the envelope tables — family `search_history`,
no time window (answers are kept, with compaction), starting in
`dry-run` like every class. Every answered search (session or not) is
archived best-effort when the class is enabled, a `RETAINED` binding
exists and an `ARCHIVE_SINK` cold-tier store is provisioned: one
`atlas-query-archive/v1` line in the day's
`atlas-query-archive-YYYY-MM-DD.jsonl.zst` file, plus one index row
whose payload holds only `query_id`, the text/parameters/served-set
hashes, `ts` and the `versions` digest, and whose `inputs_ref` points
at the archived answer. Query text appears in an archived answer only
when the class allows it. `readArchivedAnswer` round-trips an answer
from its index row and verifies the hashes agree.

Cross-time comparison (#9099 §4.3, slice G6; `src/query_compare.ts`):
a series is every archived execution of the same query, keyed by
`(query_text_hash, parameters_hash)`. `compareSeries` walks one series
in time order and, for each change of the served set, reports the rank
diff (entered, left, moved) and which `versions` fields changed
between the two answers — corpus watermark, embedder, search build or
schema — so a changed answer can be attributed. `compareArchive`
reports every series in an archive, and `readSeriesFromSink` loads one
series from the daily archive files. The report is derived from the
archive only (never a second counting path, #6027 invariant 5) and is
deterministic: the same archive always yields the same report.

## Secrets (names only; set with `wrangler secret put`)

`GATE_TOKEN`, `SERVICE_TOKEN` (the service's `cf-worker` client
token), `ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET` (Access
service token for `atlas-search.security.cab`).
Optional MCP secrets: `AGENT_TOKENS` (JSON map of stable agent ids to
MCP bearer tokens) and `AGENT_POLICY` (JSON map of agent ids to
`{ceiling, corpora?}`).

## Run

```sh
npm install
npm test        # vitest + @cloudflare/vitest-pool-workers
```

## Deploy (cf versions flow)

Deploys use the Atlas programme's `cf` Versions flow through
`.github/workflows/atlas-search-worker-deploy.yml`; the shared generic
Worker release workflow is not used. The workflow tests the source,
uploads with the pinned `cf` tool, stages the candidate at 0%, verifies
the exact `/version` commit, and promotes only after that gate.
`cloudflare.config.ts` is the deploy source of truth; `wrangler.toml`
drives local dev and tests, and D1 migrations apply through
`cf d1 migrations` over the same `migrations/` dir. Keep the two in
step.

```sh
# Operator recovery continues to use the same pinned versions tools;
# routine main-branch releases use the automated workflow above.
cf workers versions create --tag git-<sha12> --message "<sha + summary>" \
  --secrets-file <file holding GATE_TOKEN, SERVICE_TOKEN,
                  ACCESS_CLIENT_ID, ACCESS_CLIENT_SECRET>
cf workers versions get <new-version-id>   # check the bindings carried
cf workers deployments create --worker atlas-search \
  --version <new-version-id> --percentage 100
```

Every deploy is recorded in the `atlas_versions` registry (G4,
#18610; design #9099 §6.1) — one row per upload, promotion and
rollback, appended by the deploy step itself, following the
record-before-promotion pattern `pm-service-deploy` uses. After the
upload above, and again after the promotion:

```sh
bun run record-deploy -- --version-id <new-version-id> \
  --commit <sha> --event upload --tag git-<sha12>
bun run record-deploy -- --version-id <new-version-id> \
  --commit <sha> --event promotion
# Rollback (a new deployment at the previous version id):
bun run record-deploy -- --version-id <previous-version-id> \
  --commit <its sha> --event rollback --rollback-of <version rolled back from>
```

The script writes through `cf d1 query` to the atlas-hot-cache
database (addressed by id, from `HOT_CACHE_DATABASE_ID` or the
`cloudflare.config.ts` default); the row it appends is the one
`VersionRegistry.recordWorkerDeploy` builds in
`src/version_registry.ts`.

The main-push workflow is restricted by the `atlas-search-production`
GitHub environment's `main` branch policy. Its environment secrets are
sourced by name from Fleet: `GATE_TOKEN` from
`atlas.search-worker-gate-token`, `SERVICE_TOKEN` from
`atlas.search-cf-worker-token`, and the Access pair from
`cloudflare.access-atlas-search-client-id` and
`cloudflare.access-atlas-search-client-secret`. Each run writes these
values to a mode-0600 temporary JSON file for `cf workers versions
create` and removes it when upload finishes; no value lands in the repo.
Rollback is a new deployment at the previous version id — no upload
needed.

## Service dependency

The miss path needs `POST /v1/embed` on the fleet search service
(added in the same change as this Worker, in both `server.rs`
copies under the #5433 parity guard). Deploying the service side
is a binary refresh of the laptop's `atlas-search.service` — whose
ExecStart is `fleet serve search` (atlasSearchServeViaFleet, #5604),
so the binary refreshed is the fleet binary the unit runs; the
Worker degrades to 502 (nothing cached) while the service is
unreachable.

## Schedule & CI registry alignment

Cross-reference with [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (**Surface 4** and **Surface 7**, #17373, #17379):

- **Worker cron trigger ([`wrangler.toml`](wrangler.toml) `[triggers]`):** `17 */6 * * *` (every 6 hours at minute 17 UTC) invokes `scheduled` -> `runScheduledCycle` in [`src/index.ts`](src/index.ts). Neither [`wrangler.toml`](wrangler.toml) nor [`cloudflare.config.ts`](cloudflare.config.ts) binds `RETAINED` yet (so `scheduled` is a no-op until provisioned), and [`cloudflare.config.ts`](cloudflare.config.ts) does not yet declare the cron trigger or the `WATERMARK` Durable Object binding (`WatermarkCoordinator`, [`wrangler.toml`](wrangler.toml) migration `v2`).
- **Nightly CI (`17 7 * * *` UTC + `workflow_dispatch`):**
  - [`.github/workflows/atlas-search-worker-tests.yml`](../../../.github/workflows/atlas-search-worker-tests.yml) (`15 min` timeout) — runs `npm ci` and `npm test` (vitest) in `pkgs/atlas-search/worker`.
  - [`.github/workflows/atlas-search-pr.yml`](../../../.github/workflows/atlas-search-pr.yml) — runs the Rust test suites (`atlas-search`, `atlas-core`, `atlas-proto`, `atlas-embed`) plus the GitHub-comments checkpoint and gate-A Python checks.
- **Push-triggered CI (not scheduled):** [`.github/workflows/atlas-search-worker-deploy.yml`](../../../.github/workflows/atlas-search-worker-deploy.yml) (main pushes touching `pkgs/atlas-search/worker/**` and release scripts) and [`.github/workflows/atlas-search-python-tests.yml`](../../../.github/workflows/atlas-search-python-tests.yml) (main pushes touching `pkgs/atlas-search/**`).
