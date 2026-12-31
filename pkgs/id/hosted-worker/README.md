# id-hosted-worker — hosted data-plane scaffold (#5199)

World identity bridge (#21827): [`src/worker.ts`](src/worker.ts) routes
`GET /ws/world`, `POST|DELETE /id/session/{id}`, and
`GET /id/session/{id}/stream` only after bearer authentication and active
central binding/account checks. It strips caller-supplied identity/context
headers and jurisdiction/binding query overrides, then forwards a 30-second
signed caller context through the optional `WORLD_SESSION_SERVICE` binding.
Missing service or context configuration fails closed. The local-only
`wrangler.toml` does not provision a production service binding or secret;
declarative production deployment uses `wrangler.deploy.toml` and
`.github/workflows/id-hosted-worker-deploy.yml` (#27686), which provision
`TENANCY_DB` (applying `tenancy/migrations/0001`–`0005`), US/EU R2 buckets
(`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`),
`REGISTRY_CACHE_TTL_MS = "30000"` (#29625, #30040, #30203: allowing
bodyless requests and replayable bodies up to 1 MiB
(`REGISTRY_REPLAY_BODY_MAX`) to route on a 30 s cached registry row with
`x-hosted-registry-cached: 1`, while `UserDO` verifies the forwarded
`x-hosted-registry-stamp` at least every 10 s on reads and 1 s on writes
(`REGISTRY_WRITE_VERIFY_MAX_AGE_MS`), tenant Workers gate on
`x-hosted-registry-verified: 1` or query `TenantOpsDO`
`GET /v1/tenant/registry-stamp`, and `POST /v1/registry/drop` clears the
cache on rebind), and both
cron triggers (`23 */6 * * *` for the six-hourly publication GC sweep
plus holder/meter steps, and `41 * * * *` for hourly holder backfill and
metering rollup, #29651) while omitting account-entitled bindings
(`TENANT_WORKERS`, `BLOBS_FEDRAMP`, `WORLD_BLOBS_FEDRAMP`).

The Rust session adapter must verify `x-id-world-caller-context` before
populating the shared caller-jurisdiction guard. This package change provides
the authenticated Worker side only; it does not enable a world session or
complete #21827. See the [boundary and verification contract](../../../doc/2026-12-11T12-43-00Z_component_world_caller_context/2026-12-11T12-43-00Z_component_world_caller_context.md).

First local-only vertical slice of the hosted data plane (slice 3 of
#2852, child of #3811, grounded in #2258 §5 and the #2046 ruling):

- `src/worker.ts` — the front door. Authenticates the caller
  (#15479, `src/front-door-auth.ts`): the `Authorization: Bearer`
  credential resolves server-side, through the caller directory
  (`FRONT_DOOR_CALLERS`), to the one binding and jurisdiction it may
  act for, and routing uses only that resolved record.
  Client-supplied `X-Binding-Id` / `X-Jurisdiction` grant nothing on
  their own and are refused when they disagree with the resolved
  record; no configured directory fails closed for every request.
  The binding ceremony itself lives in
  `pkgs/id/src/hosted_binding.rs`. Before caller auth it serves
  unauthenticated read-only diagnostics on
  `GET|HEAD /v1/capabilities` (`src/capabilities.ts`, #28660) alongside
  the dedicated internal rebind, tenancy, and migration-operator
  branches. After auth and registry checks, `/v1/publications/*` routes
  through the `PUBLIC_PLANE` Durable Object namespace binding to the
  jurisdiction's `PublicPlaneDO` (`src/public-plane-do.ts`, #12807;
  failing closed when unbound or when `PUBLICATION_CAPABILITY_KEY` is
  unset, with optional `PUBLICATION_CDN_KEY` for CDN paths); otherwise
  the front door strips client-supplied internal
  headers (and the credential itself) and forwards to the per-tenant
  Durable Object.
- For `/ws/graph/data` and `/ws/graph/control` (`src/graph-session.ts`,
  #34282, #34301), inspect `bindings.graph_session_service` and
  `auth.graph_caller_context` in `GET /v1/capabilities` alongside
  `auth.front_door_callers` and `bindings.tenancy_db`. These redacted
  flags check configuration only. A graph upgrade requires an active
  tenant (`403 graph_tenant_unavailable` otherwise), a callable
  `GRAPH_SESSION_SERVICE` binding, and dedicated graph context settings
  (`GRAPH_CALLER_CONTEXT_SECRET` of at least 32 UTF-8 bytes,
  `GRAPH_CALLER_CONTEXT_ISSUER`, and `GRAPH_CALLER_CONTEXT_AUDIENCE`).
  Use a distinct signing key and audience for graph sessions. Sharing
  the issuer is allowed. If either key bytes or audience match the
  corresponding world setting, both upgrades return 503 and the
  diagnostic reports `graph_caller_context_misconfigured`. The check
  also applies during partial provisioning. Graph-only deployments do
  not need world settings. The diagnostic never contacts the service.
  Live readiness still requires independent
  checks of tenancy, membership, pairing and revocation on both upgrades.
- `src/routing.ts` — the only module that touches the raw `USERS`
  namespace. Objects are named by the stable `binding_id` minted at
  binding time (32 lowercase hex chars) — never email, never a provider
  subject. Both the ID and the stub come from the same
  `env.USERS.jurisdiction(jurisdiction)` restricted namespace. There is
  no unrestricted fallback: an unavailable restriction fails closed.
- `src/user-do.ts` — `UserDO`: versioned SQLite schema (`SCHEMA_VERSION = 3`,
  core KV/blob/meter tables, 18 `bridge_*` tables (including `bridge_range_total`), and `sync_coord` /
  `sync_coord_heads` from `src/sync-coord.ts`, #30582) bootstrapped
  idempotently in `blockConcurrencyWhile` before serving; the first
  routed request binds the object immutably to its
  (binding_id, jurisdiction); a common guard runs before every read or
  write and fails closed on unrouted requests, identity mismatch, or a
  runtime-reported jurisdiction mismatch. Routes (37 paths,
  41 method routes total: 23 client/bridge/log paths with 27 method routes,
  11 internal `/v1/migration/*` paths with 11 method routes, plus
  3 internal operational routes — `POST /v1/blob-holders/sync`,
  `GET /v1/meter/rollup`, and `POST /v1/registry/drop`):
  `GET /v1/state`; `GET /v1/custody`; `GET /v1/usage` (usage,
  ceiling, `at_cap`, `budget_step` and `watermark`); `GET
/v1/storage` (contract version, head, backend manifest,
  capability flags, declared limits and budget — see the storage
  contract section below); `GET /v1/export` (full KV plus blob index;
  stays available at cap); `PUT|GET|DELETE /v1/kv/<key>` (per-tenant
  store; the key must match `[A-Za-z0-9._-]{1,128}`); `PUT /v1/blobs`,
  `GET|DELETE /v1/blobs/<64-hex>` (content-addressed blobs in
  jurisdiction-bound R2 — `BLOBS_US`/`BLOBS_EU`/`BLOBS_FEDRAMP` picked
  strictly from the authoritative jurisdiction and deduped within each
  bucket — except client-encrypted blobs (§7 of the #2258 spec), whose
  R2 keys are scoped to the owning binding and dedupe only per user.
  DELETE drops only this user's reference; when `BLOB_HOLDERS` is
  bound, plaintext `PUT /v1/blobs` admits the binding in
  `BlobHolderDO` (`src/blob-holder-do.ts` over `BlobHolderLedger` in
  `src/blob-holder.ts`, one `<jurisdiction>:<shard>` object per
  jurisdiction and 2-hex-char hash prefix, migration `v4` in
  `wrangler.toml` and `wrangler.deploy.toml`) before reusing or
  writing bytes—failing closed `503 blob_holder_unavailable` if
  unreachable—and plaintext `DELETE /v1/blobs/<64-hex>` releases the
  holder last, recording failed releases under
  `holder_release_pending:<hash>` in `meta` without failing the
  delete); the signed-object bridge
  routes (`GET /v1/bridge/challenge`, `POST /v1/bridge/b02-snapshot`,
  `GET /v1/bridge/heads`, `POST /v1/bridge/push`, `POST /v1/bridge/pull`,
  `GET /v1/bridge/export`, `GET /v1/bridge/export/objects`,
  `GET /v1/bridge/export/blob/<64-hex>`, `GET /v1/bridge/ws`), covered
  in the bridge section below; the 6 `/v1/log` commit-order and
  consumer-group routes (`src/log-routes.ts`, #22870: `GET /v1/log`,
  `GET /v1/log/groups`, `PUT|GET /v1/log/groups/<group>`,
  `POST /v1/log/groups/<group>/{poll,commit,seek}`); the 11
  `/v1/migration/*` routes (`GET /v1/migration/target`,
  `GET /v1/migration/fence`, `POST /v1/migration/{freeze,unfreeze,seal,snapshot,import,activate,discard,rehome-d1,event-log/serve-d1}`);
  plus 3 internal operational routes: `POST /v1/blob-holders/sync`
  (#29536, guarded by the internal `x-blob-holder: 1` header stripped at
  the front door; paginates up to `HOLDER_SYNC_PAGE = 500` plaintext
  hashes via `?after=&limit=` to admit them and retries pending
  `holder_release_pending:*` releases), `GET /v1/meter/rollup`
  (`METER_ROLLUP_PATH`, guarded by `x-meter-rollup: 1`), and
  `POST /v1/registry/drop` (`REGISTRY_DROP_PATH`, guarded by
  `x-hosted-registry-drop: 1`). `BlobHolderDO` serves `GET /v1/internal/blob-holders/state`
  and `POST /v1/internal/blob-holders/{admit,release,sweep,backfill,promote}`
  behind `x-blob-holder: 1`; ledgers start dry until a backfill and
  two dry sweeps complete, and setting `BLOB_HOLDER_GC = "live"` lets
  the scheduled driver promote `BlobHolderDO` shards to delete (#29536). Storage
  metering and the per-user ceiling (`USER_CEILING_BYTES`, plus
  `TENANT_D1_CEILING_BYTES` for the D1 data plane in #15538) are
  implemented, not later steps. So is the per-binding request cap
  (#15485): with `USER_REQUEST_CEILING` set, requests past that many
  in a `USER_REQUEST_WINDOW_SECONDS` window (default one day) get a
  retryable 429 with `Retry-After`; `GET /v1/usage` stays available
  and reports the window. A malformed value fails requests closed.
- The durable source fence for jurisdiction migration (#3404,
  `src/migration-fence.ts`): the migration principal (an internal
  header the front door strips) can `POST /v1/migration/freeze`,
  `/seal` and `/unfreeze` with `{migration_id, routing_epoch}`, and
  `GET /v1/migration/fence`. While frozen or sealed, every mutation
  (bridge push and WebSocket batches, blob and KV writes and deletes,
  new bridge sessions) gets a retryable 503 `source_frozen` or
  `source_sealed`, checked at its commit point; reads and export stay
  open. A freeze closes live bridge sessions and acknowledges the
  mutation watermark. Unfreeze (abort) needs a newer epoch, a sealed
  source never unfreezes, and a replayed freeze at an old epoch is
  refused.
- Directory migration epochs (#3404, `planDirectoryTransition` and
  `PersistentHostedAccountDirectory.transition`, backed by the optional
  `HOSTED_DIRECTORY` transitional route-projection binding consulted
  only for migration state): an account record
  moves stable, pending, frozen, verified, switched and back to stable
  by compare-and-set on the whole record it was read as. Begin and
  switch advance the routing epoch, abort advances it again, a retried
  step returns the applied row, and a stale or competing step gets 409
  `directory_cas_conflict`. Migrating records still route to the
  source; a switched record gets a retryable 503 `migration_switching`
  at the front door until the migration completes.
- Migration snapshot and staged target (#3404, `src/migration-snapshot.ts`):
  the source answers `POST /v1/migration/snapshot` only while its
  fence stands for that migration and epoch, with every data table
  (KV, blob references, the bridge chain store), the freeze watermark
  and a SHA-256 digest. The target takes it at `POST /v1/migration/import`
  only when fresh, checks the digest before and after writing, and
  stays staged: every client route gets a retryable 503
  `target_not_serving`. `POST /v1/migration/activate` at the switch
  epoch serves it once every referenced blob is in the target's
  bucket; `/discard` empties a staged target for a retry.
- The migration coordinator (#3404, `src/migration-coordinator.ts`):
  `driveMigration` takes the account's migration lease
  (`migrations/0003_migration_leases.sql`, a token that rises whenever
  the lease changes hands) and drives begin, freeze, snapshot, blob
  copy, import, check, switch, activate, seal and complete, every
  directory step a compare-and-set that also checks the lease. It keeps
  no state of its own and resumes from the directory's phase after a
  crash or a lost response. `abortMigration` discards the staged copy,
  moves the directory back to the source at a fresh epoch and reopens
  the source, which then refuses a stale freeze. The internal operator
  API at `POST /v1/internal/migrations/{start,resume,abort}` exposes these
  operations only when the dedicated `MIGRATION_OPERATOR_TOKEN` secret is
  configured; it is unset by default, so the route remains disabled.
  Requests use a binding ID and stable migration ID, and retries resume
  from the durable directory phase. Abort remains refused after switch.

## Tenant Worker upload control (#20353)

`src/tenant-worker-upload.ts` supplies the platform-only WFP uploader.
`POST /v1/tenant/worker/upload` on TenantOpsDO requires a platform actor and a
provisioned D1 row; tenant/database/jurisdiction are read from that row, not the
request body. Owner-scoped front-door requests cannot invoke it. Configure only
the control plane with `WFP_PROVISIONING_ACCOUNT_ID`, the secret
`WFP_PROVISIONING_API_TOKEN`, `TENANT_WORKER_DISPATCH_NAMESPACE`, trusted bundled
ES-module source in `TENANT_WORKER_MODULE`, and JSON jurisdiction-to-bucket names
in `TENANT_WORKER_BLOB_BUCKETS`. Absent configuration fails closed.

The deterministic PUT (`src/tenant-worker-binding.ts`) sends five bindings:
`TENANT_DB` (D1), `TENANT_DB_ID` (plain-text identity), `USERS` (local SQLite
`UserDO` namespace), the selected jurisdiction's `BLOBS_*` R2 bucket, and a
cross-script `BLOB_HOLDERS` Durable Object namespace binding to `BlobHolderDO`
on `id-hosted-worker` (#29536). No
account credential is included in these bindings. The upload receipt is only
code/binding acknowledgement. TenantOps then freezes the current shared UserDO,
imports the snapshot, verifies its staged digest, activates the matching D1
target, writes a central activation proof and seals the source. The snapshot
digest covers KV, blob-serving references, bridge state and whitelisted
continuity metadata for request metering, request windows, budget steps,
event-log residency and store watermarks. The front door keeps the shared
UserDO selected until the central proof matches the registry D1 id and
deterministic WFP script. Before an upload, TenantOps compares the trusted
module digest with any active proof; it permits the same module on retry and
refuses a changed module before the deterministic script is overwritten.
Active code updates need versioned script names and a central route switch.
Per-request tenant Worker execution limits are configured via the optional
`TENANT_WORKER_LIMITS` JSON variable (`{ cpuMs?, subRequests? }`, `1..300000`
ms CPU and `1..10000` subrequests, `src/tenant-worker-limits.ts`, #30975);
absent or empty applies no override, while malformed values fail closed with
`503 tenant_worker_limits_invalid`.
No production deployment is part of this code-only change. See the [upload
design and verification contract](../../../doc/2026-12-06T01-43-00Z_feature_tenant_worker_upload/2026-12-06T01-43-00Z_feature_tenant_worker_upload.md).

## Storage contract, budget ladder and backend manifest (#15483)

`src/storage-contract.ts` is the one place on the hosted stack that
defines these; sibling slices (caps, the tenant data split #15482 and
its rehome slice, the Turso adapter #12801) import it and do not
restate a value. It is pure (no IO) and carries:

- the #5863 typed refusals (`limit`, `unavailable`, `fork`,
  `version`, `verification`) and their HTTP statuses, the watermark
  read check (`checkReadAtWatermark`, read-at-≥N), the head shape,
  the snapshot-plus-delta check (`checkSnapshotDelta`), the version
  check, declared limits and the §4.2 capability flags per backend;
- the #5868 budget ladder: `DEFAULT_LADDER_THRESHOLDS` (50/75/90 %,
  10-point hysteresis), `ladderStep(used, ceiling, previous)`, the
  per-step `LADDER_POLICY` over operation classes in the fixed
  `DEGRADE_ORDER`, and `admit`, which never refuses a journal append
  below the hard ceiling (the refused band is its reserve);
- the #5867 backend manifest: `createManifest`, `validateManifest`
  (missing, malformed or conflicting placement fails closed as
  `unavailable`/`placement_unknown`), `advanceManifest` and
  `checkPlacementGeneration`.

What `UserDO` wires today: every write goes through `admit` over the
storage ceiling (KV and blob PUTs as `write`, bridge pushes and the
WebSocket leg as `journal_append`, writes that do not grow storage as
`reclaim`). The hard ceiling keeps its `413 ceiling_exceeded`; a
ladder refusal is `413 budget_refused`; both bodies add the typed
`refusal`. The step is persisted for hysteresis and reported by
`GET /v1/usage` and `GET /v1/storage`. Every committed mutation
advances the store's head; successful answers carry
`x-storage-watermark`, a request carrying `x-read-at-watermark: N`
is refused `503 watermark_unavailable` until the store reaches `N`,
and one carrying `x-placement-generation` must name the current
generation (`503 placement_stale`). The object records its manifest
(`do_sqlite`, generation 1, cutover 0) in `meta` on first serve and
fails closed (`503 placement_unknown`) if that record is invalid. Not
wired yet: snapshot/delta export and replay-in (the rehome slice),
signing of the manifest (the #5681 manifest authority), and row
meters (`meters.rows_read`/`rows_written` are reported as null).
Tests: `test/storage-contract.test.ts`.

### Check attachment availability before a move

A trusted operator can call `attachmentPage` from
[`src/attachment-availability.ts`](src/attachment-availability.ts) against
one already resolved tenant or public database with the
[`content_reference` schema](references/migrations/0001_reference_record.sql).
Use the same partition as the object plane. Never take a database handle,
partition or bucket name from a browser. The central directory and legacy
blob index use different schemas and cannot be used here.

```ts
const source = { backend: "d1" as const, db: env.TENANT_DB, partition };
// For an existing Turso store use { backend: "turso" as const, db: libsqlClient, partition }.
const page = await attachmentPage(source, objectPlane, { limit: 12 });
if (page.ok) {
  const { counts, next } = page.value;
  // Pass { after: next } with the same source and partition to continue if next is non-null.
}
```

Each call issues one parameterized read for distinct live content IDs,
then at most 20 object metadata lookups (each can consult replicas).
A missing object and a failed metadata lookup are reported separately.
A database outage returns a typed refusal, never an empty page.
The report is advisory and can change during paging. It grants no
access, makes no repairs, and cannot prove integrity or justify
deletion. Use the existing verified read for bytes. Keep content IDs
and cursors inside the operator boundary. There is no HTTP route,
new database, scheduled scan, or change to D1 provisioning defaults.

The R2 adapter uses the Workers [list API](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/)
for staging cleanup, passing the same partition prefix on every page
and continuing on `truncated` even when a page is short.

### Export verified attachment bytes

Use [`exportAttachmentPage`](src/attachment-export.ts) for a trusted
operator moving live attachments from one resolved D1 or Turso database.
The function returns a page of binary objects sorted by content ID, the
partition, total byte count and the next cursor. Each object includes its
SHA-256 content ID and the index of the verified replica that supplied it.
No capability or database credential is included.

```ts
const page = await exportAttachmentPage(source, objectPlane, authorize, {
  limit: 8,
  maxBytes: 2 * 1024 * 1024,
});
if (page.ok) {
  const { partition, objects, sizeBytes, next } = page.value;
  // Verify and commit the complete page in the destination before
  // recording next. Use { after: next } only if next is non-null.
}
```

The caller must already have permission to enumerate this database.
Supply an `authorize(contentId)` callback that checks the caller's current
rights, returning a short-lived whole-object grant or null. The R2 adapter
checks the grant before reading and rejects oversized bodies before
buffering. A replica with a bad length or digest can fall back to a good
copy. Every exported object's digest is checked again at the page boundary.

The page ceiling is 20 distinct attachments and 8 MiB of returned bytes.
The byte ceiling bounds payloads, not total provider traffic across
replicas. A refusal returns neither data nor a cursor. For `byte_limit`,
retry from the previous cursor with fewer objects. A single object over
8 MiB requires a different transfer path. `denied` requires fresh
authorization, `no_verified_copy` requires checking replicas, and a backend
outage produces a typed unavailable response. Pages can observe different
reference states. Freeze the source for consistent migration and preserve
reference metadata separately. An export alone never authorizes deletion.

This helper does no writes and adds no HTTP route. See
[`test/attachment-availability.test.ts`](test/attachment-availability.test.ts)
for page reconstruction, replica fallback, refusal and byte-limit cases.

## Tenancy control plane (component E, #9083)

`tenancy/` holds the central tenancy DB schema — the control plane
above this data plane: account registry, binding pointers,
tenant/database registry, role grants, peer policy, publish records
and credential metadata, as numbered migrations. It holds no user
content, no keys and no token values (design §2.3, "never central");
`test/tenancy-schema.test.ts` fails if a content/key/token column
ever appears. See `tenancy/README.md`.

After the login service has verified provider identity and the
client-held ID-key proof, it can create the first account and binding
with `POST /v1/internal/tenancy/initial-binding` and inspect registry
rows via `GET /v1/internal/tenancy/account` and
`GET /v1/internal/tenancy/binding` (`src/initial-binding-route.ts`).
Requests use the central registry's account and binding fields;
configure `TENANCY_REGISTRY_WRITE_TOKEN` only for that trusted service.
These routes are disabled when the token is absent, return `405
method_not_allowed` on wrong methods, and operate through
`TenancyRegistry`.

The binding service can publish a completed rebind with
`POST /v1/internal/bindings/rebind`, using the snake_case
`RebindRecord` produced by `pkgs/id/src/hosted_binding.rs`. The Worker
verifies both signatures against the configured
`REBIND_SERVICE_PUBLIC_KEY` before it updates the central binding row;
without that pinned key, the route stays closed.

- `src/tenant-ops.ts` — `TenantOpsDO` (E2 of #9083, #12797): one
  object per tenant, named by `binding_id`, implementing the design
  §4 provisioning state machine over the `tenant_db` row —
  `requested → db_creating → db_ready → active`, suspension,
  export-only, two-phase deletion (credential revocation,
  cooling-off window overridable via `TENANT_DELETION_COOLING_OFF_MS`,
  drop, tombstone), and platform D1 event-log
  residency cutover (`POST /v1/tenant/event-log/flip`). Creation is intent-first
  under a deterministic request id, so concurrent sign-ups create
  exactly one database; every step checks the actor §4 names for
  it. Bound as `TENANT_OPS` in `wrangler.toml` and
  `wrangler.deploy.toml`; the front door routes owner-scoped
  `/v1/tenant` and `/v1/tenant/*` calls to it (#15481), minting the
  owner actor from the authenticated binding and failing closed
  (`503 tenant_ops_unavailable`) when unconfigured (operator and
  platform roles are never minted at the front door). Cloudflare D1
  tenant database provisioning (`src/d1-provider.ts`, #15538) sits behind
  the `TENANT_DB_PROVIDER` seam (or builds from
  `D1_PROVISIONING_ACCOUNT_ID` and `D1_PROVISIONING_API_TOKEN`);
  unconfigured, it fails closed. Identity-link mutations under
  `/v1/tenant/identity-links*` require `IDENTITY_LINK_PROOF_KEY` and
  fail closed (`503`) when unset. It also serves the internal
  `GET /v1/tenant/registry-stamp` verification route (#30203) for
  tenant Workers, refusing front-door callers (`x-hosted-front-door: 1`)
  with `404 not_found` and unbound `TENANCY_DB` with
  `503 tenancy_db_unavailable`. `test/tenant-ops.test.ts` exercises the
  machine against the real tenancy migrations.

## Local reality check (verified 2026-11-03, wrangler dev / workerd)

Local workerd does **not** implement jurisdiction restrictions:
`namespace.jurisdiction("us")` throws `Jurisdiction restrictions are
not implemented in workerd.` and an unrestricted object id reports no
jurisdiction. So locally the application worker fails closed with
`503 jurisdiction_unavailable` for every fully-valid request — that is
the designed behaviour, not a bug: falling back to the unrestricted
namespace would silently create the second, unrestricted store the
design forbids. Residency on a real account can only be established by
the deployed canary and resource read-back; local tests do not establish
where production data resides. Production signup and migration remain
disabled until that validation passes.

The hosted account directory is one shared D1 database and is the **single
shared durable-directory residency exception**. Its allowlisted records
contain pseudonymous subject keys and minimal binding, jurisdiction, and
migration metadata. A hashed subject is potentially personal data, not
anonymous. The directory does not hold graph content, journals, blob bytes,
or private profile data. This exception describes D1 only and is not an
end-to-end residency claim: KV caches may be global; logs and request
processing may occur outside a tenant's jurisdiction; vendor backup
placement is a separate, unverified residency gap. These locations and
processing paths need their own disclosure and evidence.

## The signed-object bridge (#3818)

The hosted half of the #2046 bridge: production HTTPS/WebSocket
push/pull between native ID nodes and this per-tenant store. The
store is a sync peer — it holds signed objects and proof-carrying
chain/fork evidence, assigns no order, re-signs nothing, and
serves no authoritative snapshot.

- `src/event.ts` + `src/ed25519.ts` — the signed event as
  `chain.rs::decode` verifies it (canonical CBOR via
  `pkgs/hosted-primitives/src/canonical-cbor.ts`, Ed25519 over the signing
  bytes, BLAKE3 operation IDs via `pkgs/hosted-primitives/src/blake3.ts`),
  and a signer for clients/tests.
- `src/bridge-store.ts` — native ingest semantics (accept /
  duplicate / fork / waiting / frozen, the release drain, fork
  proofs, the derived applied prefix) mirrored on the object's
  SQLite (schema v3), with optional `UserDO` waiting-pool overrides
  `BRIDGE_WAITING_PER_AUTHOR`, `BRIDGE_WAITING_TOTAL`, and
  `BRIDGE_WAITING_MAX_AGE_MS`.
- `src/range.ts` — range reconciliation transcribed from
  `crates/id-events`' `range.rs`.
- `src/bridge-auth.ts` — ID-key proof against the binding record:
  the front door forwards the bound Iroh root key as the internal
  `x-hosted-iroh-id` header; callers prove possession against a
  single-use nonce. No bound key → bridge routes fail closed.
- `src/bridge-session.ts` — the session protocol (challenge/auth,
  heads, resume tokens, range flights, bounded acknowledged
  batches, withholding detection), the server session, and a
  reference client. A client may open with HELLO_PAGED or
  RESUME_PAGED and send no heads; the server answers with its heads
  in HEADS pages of at most 2,048, so no opening frame grows with
  the author count (#30609).
- A pull may name a window of authors, `from` (inclusive) and
  `until` (exclusive), and send only that window's positions; a page
  with more answers `x-bridge-next-from`, where the next window
  starts (#31335). A pull without a window covers every author.
- Routes: `GET /v1/bridge/challenge`, `POST /v1/bridge/b02-snapshot`,
  `GET /v1/bridge/heads`, `POST /v1/bridge/push`, `POST /v1/bridge/pull`,
  `GET /v1/bridge/export`, `GET /v1/bridge/export/objects`,
  `GET /v1/bridge/export/blob/<64-hex>`, `GET /v1/bridge/ws`. Push/ACK outcomes surface conflict reports
  naming both forked event IDs; no branch is selected. `SyncCoord`
  persists one live owner and the latest tenant watermark per peer in
  the tenant DB; it stores no event content.
  Bridge bytes count toward the storage
  ceiling. Design record:
  `doc/2026-11-23T05-00-00Z_design_bridge_v1_implementation/`.
  Cross-language fixtures: `pkgs/id/tests/bridge_fixtures.rs`.
- The `/v1/bridge/ws` socket hibernates (#15484): the DO accepts it
  with `state.acceptWebSocket`, never `server.accept()`, so an idle
  session does not keep the object resident. The socket's
  attachment names its session, and the session's state is written
  to `bridge_ws_sessions` after every frame, so a fresh instance
  after an eviction continues the same session. A socket whose
  state is gone gets a `session_lost` error and is closed; the
  client reconnects and resumes with its token.
- `src/export.ts` — §6 export production (slice 4b of #2852,
  #13157): enumerates the DO's applied events and the R2 blobs
  they cite into the object/blob sets `build_export`
  (`pkgs/id/src/hosted_export.rs`) assembles, under the
  object-model mapping recorded in the spec as §6.3. Routes:
  `GET /v1/bridge/export` (full sets), `GET /v1/bridge/export/objects`
  (object list), and `GET /v1/bridge/export/blob/<64-hex>` (individual
  blob fetch), all with ID-key proof like the other bridge HTTPS legs;
  pure reads, available at cap, and a referenced blob R2 cannot produce
  fails loudly (502 naming the hash).
  The produced sets are pinned to
  `test/fixtures/hosted-export-sets.json`, which the Rust suite
  verifies through `build_export` + `verify_import`.

## Scheduled triggers (#12807, #23109, #27686, #29536, #29651)

`wrangler.toml` and `wrangler.deploy.toml` declare two Cloudflare Cron
Triggers, both tracked under Surface 7 in `doc/fleet-schedule-registry.md`
(#17373, #27686, #29651):

- `41 * * * *` (`BACKGROUND_CRON`, hourly at `:41` UTC): runs only the
  bounded background steps — `holderTick` (`src/blob-holder-backfill.ts`,
  #29536, plaintext blob holder backfill and sweeps) and `meterTick`
  (`src/meter-rollup.ts`, #23109, daily content-free metering rollup) —
  covering up to 200 bindings per tick (4,800/day) and returning before
  the publication sweep.
- `23 */6 * * *` (every six hours at `:23` UTC): runs those same two
  isolated background steps alongside the `PublicPlaneDO` garbage
  collection sweep (`POST /v1/internal/publications/gc-sweep` across
  `SUPPORTED_JURISDICTIONS` in `src/public-plane-do.ts`), ending in the
  CDN epoch advance. Failures in `holderTick` or `meterTick` are logged
  and never block the publication sweep.

## Tests

- `npm test` discovers every top-level `test/*.test.ts` file in sorted order
  and runs the suite with `node --experimental-transform-types --test`.
  New suites are included automatically. An empty inventory or a failing
  test fails the command.
- `npm run test:world-blobs` — targeted `node --experimental-transform-types --test`
  run of `test/routing.test.ts` and `test/world-blob-store.test.ts`.
- `npm run smoke` — two local `wrangler dev` passes: (1) the app
  worker fail-closed matrix (401/403/503 above); (2) `UserDO`
  bootstrap / identity-guard / isolation through the test-only harness
  (`wrangler.test.toml`, `src/test-harness.ts`), which supplies the
  internal routing context directly because workerd cannot produce a
  restricted stub. The harness is never an application entry point.
- `npm run typecheck` — `tsc --noEmit`.

## Currency gateway PoC (#2298)

`src/currency/` is the gated #2298 proof of concept (gates cleared
2026-11-12/13; the user's ruling `hosted-boundary-2298`), flagged for a
review round — not the permanent currency service:

- `ledger.ts` — in-process ledger stub behind the gateway interface
  (TigerBeetle-shaped semantics: unique request IDs,
  `exists_with_different_fields`, two-phase holds, watermarks).
- `gateway.ts` — single-process stub gateway (in-package PoC surface,
  not routed by `src/worker.ts`), the only ledger client: serves
  `POST /v1/transfers`, `POST /v1/holds`, `POST /v1/holds/{id}/post`,
  `POST /v1/holds/{id}/void`, `GET /v1/balances/{account}`
  (gateway-signed, server-scoped snapshots), and `GET /v1/transfers/{id}`
  (request-ID lookup; `404 transfer_not_found` when unknown), plus
  bilateral signed double-entry for cross-server transfers.
- `relay.ts` — the hosted-edition UserDO relay: persists
  {request ID, intent hash, state} before the gateway fetch, caches
  signed snapshots only, reconciles by request-ID lookup on wake.
- `crypto.ts` — Ed25519 (WebCrypto) + canonical signing payloads.

Proofs: `test/currency.test.ts` (run by `npm test`). Results +
the explicit simplification list:
`doc/2026-11-14T06-22-00Z_poc_currency_gateway_boundary_results/`.
