# The hosted Worker API

Source: https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/src/worker.ts, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/src/user-do.ts, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/src/tenant-ops.ts, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/wrangler.toml, https://github.com/developing-today/code/blob/main/pkgs/id/worker-poc/README.md

This chapter documents the hosted Worker **as it stands**. Two packages exist, and neither is a live service:

| Package                 | Status                                               |
| ----------------------- | ---------------------------------------------------- |
| `pkgs/id/hosted-worker` | A local-only scaffold. Not deployed.                 |
| `pkgs/id/worker-poc`    | A completed proof of concept. Not a production path. |

## Disposition: local-only scaffold, not deployed

The header of `hosted-worker/wrangler.toml` states the position in full:

> LOCAL ONLY: this config is for wrangler dev / tests. No account-level deployment, production binding, or billable resource is authorized by this package — deployment and the real-account jurisdiction canary are gated on #2285 / #3403.

Two consequences follow from that gate:

1. There is no production deployment, no production binding, and no billable resource for this package.
2. Local `workerd` does not implement jurisdiction restrictions. The app worker therefore **fails closed**: every fully-valid request run locally is answered `503` with the error `jurisdiction_unavailable`, by design. A local `503 jurisdiction_unavailable` is the expected result of a correct request, not a bug.

Deployment stays gated on issues #2285 and #3403 until both close.

## Verify the storage boundaries without a Cloudflare account

Use the repository's Fleet GitHub Actions runner against the exact checkout.
These checks use synthetic fixtures and need Node 24, not credentials.

    cd pkgs/id/hosted-worker
    node --experimental-transform-types --test test/d1-bridge-ingest-parity.test.ts test/object-plane-r2.test.ts test/storage-contract.test.ts

| Check | What it establishes | What it does not establish |
| --- | --- | --- |
| D1 journal | The D1 and Durable Object adapters agree on signed ingest decisions and canonical records when fed the same batches through SQLite-backed test bindings. | Cloudflare D1 replication, multi-region routing, or native-to-hosted synchronization. |
| R2 object plane | A memory-backed R2 binding exercises the shared adapter contract, partition isolation, publish retry and delete audit events. | Account-level jurisdiction, live R2 availability, or the cost of transferring a real corpus. |
| Storage contract | The shared DO/D1/Turso declarations and their pure limit, watermark and placement rules are tested together. | A live Turso connection or verification that any hosted route can select it today. |

D1 journal rows and R2 blob bytes serve different roles, not interchangeable
storage options. Do not move payloads or change placement on the strength
of this run. Cross-host peer equivalence still needs a native peer and the
hosted bridge to exchange the same signed objects and agree on their heads,
released events and fork outcomes. An account-level jurisdiction canary is
separate, and the deployment gates above still apply.

## What it would host, and for whom

The hosted data plane for bound hosted-edition users. There is one `UserDO` Durable Object per `binding_id`, holding that user's:

- per-user key/value store,
- blob references (the bytes live in R2),
- a signed-object bridge store that acts as a _sync peer_: it holds signed objects and fork evidence, assigns no order, re-signs nothing, and serves no authoritative snapshot.

## The front door

`src/worker.ts` is the entry point. It authenticates the caller itself (#15479, `src/front-door-auth.ts`): the request's bearer credential is resolved server-side, through the caller directory (`FRONT_DOOR_CALLERS`, below), to the one binding and jurisdiction it may act for, and routing uses only that resolved record. Client-supplied `X-Binding-Id` / `X-Jurisdiction` headers grant nothing on their own and are refused when they disagree with the resolved record. The binding ceremony itself lives upstream, in native code (`pkgs/id/src/hosted_binding.rs`).

Request handling, in order:

1. **Migration-operator branch.** A path under `/v1/internal/migrations/` is handled by the migration-operator handler and is exempt from caller authentication: it carries its own dedicated credential (`MIGRATION_OPERATOR_TOKEN`, below). The branch fails closed when the operator credential is unset (`503 migration_operator_disabled`) or the directory is not configured (`503 directory_unavailable`).
2. **Caller authentication (#15479).** The bearer credential is resolved through the caller directory to the caller's binding and jurisdiction (and, when the record carries them, its Iroh ID key and client-side-encryption choice). An absent caller directory admits no callers: every non-operator request fails closed.
3. **Central registry check.** The resolved binding must exist and be active in the central tenancy registry (`TENANCY_DB`, below), and its account must be active: a missing record, an inactive binding, or an inactive account is refused `403` (`registry_binding_missing`, `registry_binding_inactive`, `registry_account_inactive`).
4. **Routing authority and migration gate.** The central `TENANCY_DB` binding/account rows decide identity and active state; `tenant_db.jurisdiction`, when present, decides the active route and must agree with the authenticated caller record. Before a tenant row exists, the authenticated caller's configured jurisdiction is the route. `HOSTED_DIRECTORY` cannot select or authorize an account: the front door reads only its migration phase and checks legacy inventory by the already validated binding ID. The projection retains migration phase/epoch and legacy inventory because `tenant_db` does not yet represent an in-progress jurisdiction switch or an unknown-residency legacy account. A central/projection jurisdiction disagreement, legacy binding, or switched phase fails closed; an unreadable projection fails closed (`503 directory_unavailable`). When unset, identity and route validation still run against the central registry, while only the optional migration gate is absent.
5. **Body limit.** For non-GET/HEAD requests, a declared body larger than the front-door limit (see `USER_CEILING_BYTES` below; the cap is 100 MiB) is refused before anything reads it. Bodies are streamed, never buffered at the door.
6. **Tenancy branch.** `/v1/tenant` and `/v1/tenant/*` are routed to the caller's own `TenantOpsDO` (see TenantOpsDO routes below), with the owner actor minted from the authenticated binding; client-supplied actor headers are stripped, and operator/platform roles are never minted here. An unconfigured `TENANT_OPS` namespace fails closed (`503 tenant_ops_unavailable`).
7. **Publication branch.** `/v1/publications` and `/v1/publications/*` are routed to the jurisdiction's `PublicPlaneDO`, with the publisher minted from the authenticated binding; the sweep header is never set here. An unconfigured `PUBLIC_PLANE` namespace fails closed (`503 publication_unavailable`).
8. **UserDO forwarding.** Everything else is forwarded to the per-user Durable Object through the jurisdiction-restricted namespace only. The door strips every client-supplied internal header (and the credential itself, which is consumed at the door and never forwarded), then re-sets the internal headers itself: `x-hosted-binding-id`, `x-hosted-jurisdiction`, `x-hosted-routed: restricted`, plus the Iroh ID key and client-side-encryption headers when the caller record carries them. The migration-principal header is stripped and never set here: only the migration coordinator sets it, on its own stub calls.

The Worker also exports a `scheduled` handler: on each cron tick (`23 */6 * * *` in `wrangler.toml`) it drives one publication GC sweep epoch on every supported jurisdiction's `PublicPlaneDO`. This handler is the one place the sweep header is ever set. An unconfigured public plane skips the tick; a configured plane whose sweep fails fails the invocation loudly.

Routing rules in `src/routing.ts` — the only module that touches the raw `USERS` namespace:

- Durable Objects are named by `binding_id`: 32 lowercase hex characters.
- Objects are never named by email or by provider subject.
- There is no unrestricted fallback. If the restricted namespace cannot serve the request, the request fails; it is not retried against an unrestricted namespace.

## Bindings

From `wrangler.toml`: Worker name `id-hosted-worker`, `compatibility_date` `2025-06-01`.

| Binding / var                             | Type                                                                               | Notes                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------------------------------- | ---------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `USERS`                                   | Durable Object namespace → `UserDO`                                                | Migration tag `v1`, `new_sqlite_classes = ["UserDO"]`.                                                                                                                                                                                                                                                                                                                |
| `TENANT_OPS`                              | Durable Object namespace → `TenantOpsDO`                                           | Migration tag `v2`, `new_sqlite_classes = ["TenantOpsDO"]`. One object per tenant, named by `binding_id`. The front door routes owner-scoped `/v1/tenant` calls to it (#15481), minting the owner actor from the authenticated binding; operator and platform roles are not minted at the front door (their auth story is #13710).                                    |
| `PUBLIC_PLANE`                            | Durable Object namespace → `PublicPlaneDO`                                         | Migration tag `v3`, `new_sqlite_classes = ["PublicPlaneDO"]`. One object per jurisdiction, hosting the public DB, the publication service and the GC sweeper (#12807). The front door routes `/v1/publications` calls to it, and the `scheduled` handler drives its GC sweep. Optional in the `Env` interface; a missing binding fails closed for publication routes. |
| `TENANCY_DB`                              | D1 database `id-hosted-tenancy`                                                    | The central account/binding registry every front-door request is checked against (see step 3 above). The `database_id` in `wrangler.toml` is a local-only placeholder; deployments create and bind the real database separately. Missing configuration fails closed.                                                                                                  |
| `TENANT_WORKERS`                          | Dispatch namespace `id-tenant-workers`                                             | Per-tenant User Worker script dispatcher (#15538): each uploaded script is bound strictly to its own `TENANT_DB` D1 database.                                                                                                                                                                                                                                         |
| `FRONT_DOOR_CALLERS`                      | String var, optional                                                               | The front-door caller directory (#15479): a JSON array of `{ token, bindingId, jurisdiction, irohId?, clientSideEncryption? }` records. Absent means no callers are admitted — the front door fails closed for every non-operator request.                                                                                                                            |
| `MIGRATION_OPERATOR_TOKEN`                | String var (secret), optional                                                      | The dedicated credential for the `/v1/internal/migrations/*` operator routes. Unset keeps migration control disabled (`503 migration_operator_disabled`).                                                                                                                                                                                                             |
| `BLOBS_US` / `BLOBS_EU` / `BLOBS_FEDRAMP` | R2 buckets `id-hosted-blobs-us` / `id-hosted-blobs-eu` / `id-hosted-blobs-fedramp` | Content-addressed user blob bytes, one immutable bucket per supported jurisdiction; `src/routing.ts` chooses the binding from the authoritative jurisdiction. Local emulation only. In the `UserDO` interface the bindings are optional, and the code that needs one fails closed without it.                                                                         |
| `WORLD_BLOBS_US` / `WORLD_BLOBS_EU` / `WORLD_BLOBS_FEDRAMP` | R2 buckets `id-world-blobs-us` / `id-world-blobs-eu` / `id-world-blobs-fedramp` | Content-addressed world-owned blob bytes (#9935), isolated from per-user `BLOBS_*` buckets. Local scaffolding only; no production R2 resources are provisioned or authorized.                                                                                                                                                                                        |
| `USER_CEILING_BYTES`                      | String var, optional                                                               | Per-user storage ceiling. Absent or empty means no ceiling. A malformed value fails writes closed. Also read by the front door for the body limit: `MAX_BODY_BYTES` is a 100 MiB cap.                                                                                                                                                                                 |
| `USER_REQUEST_CEILING`                    | String var, optional                                                               | Per-binding request cap (#15485): most requests one binding may make in a window. Absent or empty means no request cap. A malformed value fails every request closed. Only read by the `UserDO`.                                                                                                                                                                      |
| `USER_REQUEST_WINDOW_SECONDS`             | String var, optional                                                               | Length of the request-cap window in seconds. Absent or empty means 86400 (one day). Only read when `USER_REQUEST_CEILING` is set.                                                                                                                                                                                                                                     |
| `BRIDGE_WAITING_PER_AUTHOR`               | String var, optional                                                               | Bridge waiting-pool bound, per author. Absent means the native default in `bridge-store.ts`. A malformed value fails bridge writes closed.                                                                                                                                                                                                                            |
| `BRIDGE_WAITING_TOTAL`                    | String var, optional                                                               | Bridge waiting-pool bound, total. Same default and failure rule.                                                                                                                                                                                                                                                                                                      |
| `BRIDGE_WAITING_MAX_AGE_MS`               | String var, optional                                                               | Bridge waiting-pool bound, maximum age in milliseconds. Same default and failure rule.                                                                                                                                                                                                                                                                                |
| `TENANT_DELETION_COOLING_OFF_MS`          | String var, optional                                                               | Deployment override for the tenant-deletion cooling-off window (§4 step 10); the default is `DEFAULT_COOLING_OFF_MS` (24h) in `tenant-ops.ts`. A value that is not a non-negative integer fails deletion closed (`cooling_off_misconfigured`).                                                                                                                        |
| `TENANT_DB_PROVIDER`                      | Optional structural seam                                                           | The `TenantOpsDO`'s tenant-database provider seam in `tenant-ops.ts`. Not a wrangler-provisioned binding: like `HOSTED_DIRECTORY` below, it is an interface the object is constructed over, named here so the chapter's list of read names is complete.                                                                                                               |
| `HOSTED_DIRECTORY`                        | Optional structural adapter                                                        | Transitional migration metadata and unknown-residency legacy inventory, read only after central account/binding validation. The front door does not consume its copied subject or binding identities; it uses the central tenant jurisdiction when available and a binding-keyed migration gate. Not a raw D1 binding: D1's `.all()` returns `{ results }` and needs an adapting statement. No production binding is provisioned.                                                        |

Test harness: `wrangler.test.toml` defines a separate Worker, name `id-hosted-worker-test`, main `src/test-harness.ts`, with binding `TEST_USERS` → `UserDO`, bucket `id-hosted-blobs-test`, and `USER_CEILING_BYTES = "1073741824"`. It is test-only and is never an application entry point.

## UserDO routes

Implementation: `src/user-do.ts`. There are **23 paths and 26 method routes**: the 17 data-plane routes in the table below (including `GET /v1/storage` and `GET /v1/custody`) and the 9 migration-control routes listed after the table.

Every route first runs a common guard:

1. The routing context is present.
2. The runtime jurisdiction matches the routed jurisdiction.
3. The persisted `(binding_id, jurisdiction)` pair matches. That pair is bound immutably by the first routed request and cannot be changed by later requests.

The object's SQLite schema is `SCHEMA_VERSION = 3`, with tables `meta`, `kv` and `blobs`, plus the bridge schema (`bridge_events`, `bridge_chains`, `bridge_forks`, `bridge_proof_ids`, `bridge_proof_headers`, `bridge_waiting`, `bridge_waiting_by_dep`, `bridge_meta`, and `bridge_ws_sessions`) listed in [Data stores and schemas](data-stores.md).

| Method | Path                   | Purpose                                                                                                                                                                                                                                                                                                                                                                                      |
| ------ | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/v1/state`            | `binding_id`, `jurisdiction`, `schema_version`, object name.                                                                                                                                                                                                                                                                                                                                 |
| GET    | `/v1/custody`          | The custody surface (#19097, `src/custody.ts`): this object's custody state in the book's verbatim vocabulary — `saved` / `pending` / `accepted` / `retained-until` — derived from the object's own evidence (identity-bind commit, bridge waiting pool, applied bridge chains). No retention-commitment source exists on this plane yet, so the route never reports `retained-until` today. |
| GET    | `/v1/usage`            | Usage, ceiling, and `at_cap`.                                                                                                                                                                                                                                                                                                                                                                |
| GET    | `/v1/storage`          | The storage-contract read: `contract_version`, head, manifest, the manifest backend's capabilities, declared limits, meters, and the stored-bytes budget ladder.                                                                                                                                                                                                                             |
| GET    | `/v1/export`           | Full KV plus blob index export. Stays available at cap, by design.                                                                                                                                                                                                                                                                                                                           |
| PUT    | `/v1/kv/{key}`         | Per-user KV write. The key must match `[A-Za-z0-9._-]{1,128}`.                                                                                                                                                                                                                                                                                                                               |
| GET    | `/v1/kv/{key}`         | KV read.                                                                                                                                                                                                                                                                                                                                                                                     |
| DELETE | `/v1/kv/{key}`         | KV delete. Available at cap.                                                                                                                                                                                                                                                                                                                                                                 |
| PUT    | `/v1/blobs`            | Store a content-addressed blob. The key is the SHA-256 hex of the content. Bytes are deduplicated across users in R2; each user gets a per-user reference row.                                                                                                                                                                                                                               |
| GET    | `/v1/blobs/{64-hex}`   | Fetch a blob this user references.                                                                                                                                                                                                                                                                                                                                                           |
| DELETE | `/v1/blobs/{64-hex}`   | Drop this user's reference only. The R2 bytes are deliberately not deleted; garbage collection is a separate, unimplemented family of work.                                                                                                                                                                                                                                                  |
| GET    | `/v1/bridge/challenge` | Issue a single-use ID-key proof nonce for the bridge.                                                                                                                                                                                                                                                                                                                                        |
| GET    | `/v1/bridge/heads`     | Bridge chain heads. Requires a fresh ID-key proof per call.                                                                                                                                                                                                                                                                                                                                  |
| POST   | `/v1/bridge/push`      | Ingest a batch of signed events. Per-event outcomes: `accepted`, `duplicate`, `fork`, `waiting`, `refused`.                                                                                                                                                                                                                                                                                  |
| POST   | `/v1/bridge/pull`      | Pull events beyond per-author positions. Returns a binary batch, with `x-bridge-more` and `x-bridge-heads` headers.                                                                                                                                                                                                                                                                          |
| GET    | `/v1/bridge/export`    | Export sets for the native `build_export`. Answers `502` naming the hash if R2 cannot produce a cited blob.                                                                                                                                                                                                                                                                                  |
| POST   | `/v1/bridge/b02-snapshot` | Install an authoritative B02 revocation snapshot (#19800). Only the tenant's bound root ID key may publish: it signs the exact body under the distinct `b02-snapshot` proof context. The body (at most 256 KiB) is a version-1 envelope naming this binding, a monotonic sequence and a validity window of at most 24 h, carrying the revocation records; installation refuses an older sequence, a same-sequence conflict, an expired or future-dated window, and any snapshot that drops or alters an installed revocation, and an exact resend is a no-op. The installed snapshot is what bridge admission checks writes against. |
| WS     | `/v1/bridge/ws`        | Bridge session: in-band `CHALLENGE`/`AUTH`, binary frames only.                                                                                                                                                                                                                                                                                                                              |

### Migration-control routes

The remaining 9 routes are the migration control family (#3404). They are dispatched ahead of every other route and are exempt from the request cap — a capped tenant must still be able to move — and a staged migration target serves nothing else until it is activated. Only the migration principal reaches them: the handler refuses any call without the migration-principal header with `403 migration_principal_required`, and the front door strips that header from client requests (only the migration coordinator sets it, on its own stub calls). All routes are POST except the two reads.

| Method | Path                     | Purpose                                                                                                                                                                                                 |
| ------ | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/v1/migration/target`   | The staged migration target record for this object, plus its activation record once activated.                                                                                                          |
| POST   | `/v1/migration/import`   | Import a snapshot as the staged target. The imported data is digest-verified; a mismatch clears the staged tables and fails with `500 snapshot_verify_failed`.                                          |
| GET    | `/v1/migration/fence`    | The source fence status: the fence, the epoch floor, and the current mutation sequence.                                                                                                                 |
| POST   | `/v1/migration/freeze`   | Freeze the source at its last committed mutation watermark for a migration and epoch; live bridge sockets are closed with `source_frozen`.                                                              |
| POST   | `/v1/migration/unfreeze` | Clear the fence, raising the epoch floor.                                                                                                                                                               |
| POST   | `/v1/migration/snapshot` | Export the frozen snapshot. Refused with `409 freeze_not_acknowledged` unless the source is frozen for this migration at this epoch, and `500 fence_breached` if a mutation committed after the freeze. |
| POST   | `/v1/migration/activate` | Activate the staged target: refused until every blob the staged data references is present in this jurisdiction's bucket and the staged digest still matches.                                           |
| POST   | `/v1/migration/discard`  | Discard a staged import, clearing the migrated tables and the target record.                                                                                                                            |
| POST   | `/v1/migration/seal`     | Seal the source with a final fence for the migration.                                                                                                                                                   |

Failure shapes:

- Any other path or method: `404` with body `{"error":"not_found"}`.
- Locally, any fully-valid request: `503` with `jurisdiction_unavailable` (see "Disposition" above).
- Bridge routes additionally fail closed when the binding record names no ID (Iroh root) key.
- A KV key outside `[A-Za-z0-9._-]{1,128}` is not a valid route key.
- A blob path whose segment is not 64 hex characters does not name a blob.

## TenantOpsDO routes

Implementation: `src/tenant-ops.ts` (E2 of the hosted-tenancy component, #12797), implementing the provisioning lifecycle of the tenancy design record §4 over the central tenancy DB's `tenant_db` row (schema baseline in `pkgs/id/hosted-worker/tenancy/`). One object per tenant, named by `binding_id`. Since #15481 the front door routes owner-scoped calls to it: it mints the owner actor from the authenticated binding on the internal headers (`x-tenancy-actor-role`, `x-tenancy-actor-id`, `x-tenancy-trigger`), and client-supplied actor headers are stripped, never trusted. Operator and platform actors are not minted at the front door (their auth story is #13710), so a step naming one of those actors refuses a front-door-routed call in the DO's own role check; every step refuses an actor §4 does not name for it. All routes are POST except the state read.

| Method | Path                               | Who (§4)                                       | Effect                                                                                                                                                                                                                                                                                                                                             |
| ------ | ---------------------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| POST   | `/v1/tenant/request`               | owner (the bound binding)                      | Record the row `requested` with its provisioning intent; a missing or inactive binding fails validation on the row (`failed`). Idempotent.                                                                                                                                                                                                         |
| POST   | `/v1/tenant/provision`             | platform (the object itself)                   | `requested` → `db_creating` → `db_ready`: create the tenant database through the provider seam under the deterministic request id; retries adopt the database the intent already made instead of creating a second one.                                                                                                                            |
| POST   | `/v1/tenant/bootstrap-observed`    | platform                                       | Record that the TenantDO's schema bootstrap has been observed; activation is refused until this exists.                                                                                                                                                                                                                                            |
| POST   | `/v1/tenant/activate`              | platform                                       | `db_ready` → `active`.                                                                                                                                                                                                                                                                                                                             |
| POST   | `/v1/tenant/suspend`               | operator, or the abuse/ceiling trigger         | `active` → `suspended`. Reversible; data untouched.                                                                                                                                                                                                                                                                                                |
| POST   | `/v1/tenant/resume`                | operator                                       | `suspended` → `active`.                                                                                                                                                                                                                                                                                                                            |
| POST   | `/v1/tenant/export-only`           | owner, operator, or the ceiling trigger        | `active`/`suspended` → `export_only`: reads and export stay, writes refuse.                                                                                                                                                                                                                                                                        |
| POST   | `/v1/tenant/delete`                | owner (initiate); owner or platform (complete) | Two-phase: initiation (from `export_only` only) revokes all credential metadata and opens the cooling-off window (`deleting`); completion after the window drops the database and writes the tombstone (`deleted`, row retained).                                                                                                                  |
| GET    | `/v1/tenant/state`                 | owner, operator, platform                      | The registry row. Answers in every state — suspension must not look like loss.                                                                                                                                                                                                                                                                     |
| POST   | `/v1/tenant/credentials`           | owner                                          | E4 issuance (§4 step 6): mint a scoped, short-TTL credential for the caller's own active tenant. Answers `{credential_id, token, audience, scope, expires_at}`. The token is minted through the `TENANT_TOKEN_ISSUER` seam — the only seam that handles the opaque token value; unset, issuance fails closed (below) while revocation still works. |
| POST   | `/v1/tenant/credentials/revoke`    | owner                                          | Revoke one of the caller's own credentials by its metadata handle. A credential id naming another tenant's row answers exactly like an unknown id.                                                                                                                                                                                                 |
| GET    | `/v1/tenant/identity-links`        | owner                                          | List the account's identity links (H2).                                                                                                                                                                                                                                                                                                            |
| POST   | `/v1/tenant/identity-links`        | owner                                          | Link a login door to the caller's own account, given the door proof from the caller's SSO flow.                                                                                                                                                                                                                                                    |
| POST   | `/v1/tenant/identity-links/unlink` | owner                                          | Unlink a door, under the last-door guard: the account's single active door can only be swapped, never dropped — a supplied replacement is linked first, or nothing changes.                                                                                                                                                                        |

Failure shapes: no or unknown actor → `401`; an actor §4 does not name for the step (including an owner naming a different binding) → `403 actor_not_permitted`; a step attempted from a state §4 does not allow → `409 invalid_transition`; activation before observed bootstrap → `409 bootstrap_not_observed`; deletion inside the cooling-off window → `409 cooling_off`. With no database provider configured, provisioning and drops fail closed with `503 provider_unavailable` and the row does not advance. Credential issuance (E4) and the identity-link routes (H2) are served here, under the owner actor and this object's serialisation gate. Issuance refusal shapes: an unusable scope → `400 invalid_scope`; a session that is not the owner's → `403 not_owner`; a session that is not live → `401 session_not_live`; any other refusal → `409`. With no token issuer bound, issuance fails closed with `503 token_issuer_unavailable`; with no binding row in the tenancy store, the served routes fail closed with `503 binding_row_missing`. Revocation of an unknown or foreign credential id → `404 credential_not_found`. Identity-link refusals: a malformed door or proof → `400 bad_door` / `400 invalid_body`; no such account (or, for unlink, no active link) → `404`; a proof naming a different binding → `403 actor_not_account_binding`; any other refusal → `409`. Deletion still revokes all credential metadata directly, as its first phase.

### The README route list is a first-slice fossil (WEB-9)

The `hosted-worker` README describes the UserDO routes as `GET /v1/state` and `PUT|GET /v1/kv/<key>`, calls the KV store minimal, and states that R2 blobs, metering and caps are later steps and out of scope. The code implements blobs (PUT, GET, DELETE), usage and metering, export, KV DELETE, and the full bridge. The README's later sections cover the bridge and export but never revise that paragraph, and blobs, usage and KV-delete appear in no README route list. That is disagreement WEB-9; the table above is the implemented surface.

## PublicPlaneDO routes

Implementation: `src/public-plane-do.ts` (component F of #9078, #12807). One object per jurisdiction, bound as the `PUBLIC_PLANE` Durable Object namespace (migration tag `v3`, `new_sqlite_classes = ["PublicPlaneDO"]`), hosting that jurisdiction's public partition: the public DB's `ReferenceStore`, the derived `ReferenceIndex`, the `GcSweeper` and the `PublicationService`, all over the object's own SQLite storage. The front door routes `/v1/publications/*` to it behind the same authenticated registry edge as the tenancy routes (#15481). There are **7 paths and 7 method routes**.

Header discipline:

- The publisher is minted by the front door from the authenticated binding and carried on `x-publication-publisher`. Client-supplied publisher headers are stripped at the door and never trusted by the object; a call without the minted header fails closed.
- The sweep route additionally requires `x-publication-sweep: 1`, set only by the Worker's `scheduled` handler on a stub call it constructs itself. The front door strips the header from client calls and never routes the `/v1/internal/` prefix at all; a sweep call without the header answers `404 not_found`, exactly like an unknown route.

Key bindings (secrets, from `PublicPlaneEnv`):

| Binding                      | Notes                                                                                                                                                                                          |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PUBLICATION_CAPABILITY_KEY` | HMAC key for read capabilities and, unless `PUBLICATION_CDN_KEY` is also set, CDN paths. Unset or empty leaves the whole plane unavailable: the R2 adapter refuses to construct without a key. |
| `PUBLICATION_CDN_KEY`        | Optional separate HMAC key for CDN paths; when unset, `PUBLICATION_CAPABILITY_KEY` serves both.                                                                                                |

| Method | Path                                 | Purpose                                                                                                                                                                     |
| ------ | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| POST   | `/v1/publications/publish`           | Publish content to the public plane.                                                                                                                                        |
| POST   | `/v1/publications/unpublish`         | Unpublish.                                                                                                                                                                  |
| POST   | `/v1/publications/mint`              | Mint a read capability.                                                                                                                                                     |
| POST   | `/v1/publications/cdn-path`          | Issue a CDN path for published content.                                                                                                                                     |
| POST   | `/v1/publications/verify-cdn`        | Verify a CDN path back to its content and publication ids.                                                                                                                  |
| GET    | `/v1/publications/read/{...}`        | Read published content by capability path.                                                                                                                                  |
| POST   | `/v1/internal/publications/gc-sweep` | One GC sweep epoch: consume the public DB's reference events into the index, mark, sweep past-grace candidates against the authoritative store, then advance the CDN epoch. |

The sweep runs on the Worker's cron schedule (every six hours, per `wrangler.toml`), once per supported jurisdiction. Request bodies are bounded JSON objects: a body over 4096 bytes fails closed with `413 body_too_large` before any route logic reads it. Any other path or method: `404` with `not_found`. With no capability key provisioned, the plane fails closed with `503 publication_unavailable`.

### R2 object-plane multipart & byte-range reads (`src/object-plane-r2.ts`)

`R2_CAPABILITY_MATRIX` configures `rangeReads: "server"` and multipart streaming (`R2_MIN_PART_BYTES = 5 MiB`, `R2_DEFAULT_PART_BYTES = 8 MiB`, `R2_MAX_PART_BYTES = 5 GiB`, `R2_MAX_PARTS = 10_000`, `R2_STAGING_TTL_SECONDS = 86_400`):

- Unknown-hash streaming uploads stage under `tmp_<id>` with `.receipt.json` sidecars (`staging/<jurisdiction>/<tier>/<stagingId>.receipt.json`, optional HMAC+etag binding) and promote after SHA-256 and byte-length verification across all streamed parts (calling `abort()` before `complete()` on mismatch).
- Out-of-partition keys fail closed with `403 capability_wrong_partition`, oversized part counts fail with `413 object_too_large`, unsatisfiable byte ranges fail with `416 range_not_satisfiable`, and bindings lacking multipart methods fail with `501 multipart_unsupported`.
- Server-side byte-range reads forward `R2GetOptions { range: { offset, length } }` and verify returned range metadata and exact byte length only (full-object SHA-256 verification on range reads awaits Bao outboard sidecars `#22901` / `#23062`). Separately, head sizes are advisory; full-object reads and legacy non-range fallback reads verify SHA-256 against the content ID on every serve.

## In-package surfaces that the front door does not route

These modules exist in the package but are not routed by `worker.ts`:

| Module                                               | What it is                                                                                                                                                                                                                                                                                                                                      |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/provisioning.ts`, `src/provisioning-surface.ts` | The provisioning surface.                                                                                                                                                                                                                                                                                                                       |
| `src/tenant-ops.ts`                                  | `TenantOpsDO`, the tenancy provisioning state machine (see TenantOpsDO routes above). Exported and bound, and routed by the front door for owner-scoped calls; its operator/platform-actor surfaces are the part the front door does not drive.                                                                                                 |
| `src/account-directory.ts`                           | Account directory.                                                                                                                                                                                                                                                                                                                              |
| `src/identity-link.ts`                               | SSO relying-party identity links (H2 of #9086, #14260): the link/unlink API over the tenancy `identity_link` table (migration `0002_identity_link.sql`). One row per linked login door, keyed by the provider's subject at that door; email never appears in the table. Served through TenantOpsDO since #15481 (see TenantOpsDO routes above). |
| `src/admission-gate.ts`                              | Admission gate.                                                                                                                                                                                                                                                                                                                                 |
| `src/export.ts`                                      | Export support behind `/v1/bridge/export`.                                                                                                                                                                                                                                                                                                      |
| `src/currency/{gateway,ledger,relay,crypto}.ts`      | A currency gateway proof of concept. Its own documentation states it is "not the permanent currency service": an in-process ledger stub modelled on TigerBeetle, gateway-signed balance snapshots, and a UserDO relay that reconciles by request-ID lookup.                                                                                     |

## worker-poc: a completed proof, not live

`pkgs/id/worker-poc` is a proof of concept for issue #2271: run one example world unmodified in a Worker isolate and prove journal equality against the native wasmtime host. All of its acceptance boxes are checked (2026-11-01). Nothing in it is a production path.

Its Worker (`src/worker.ts`) exposes a `WorldObject` Durable Object (binding `WORLD`, migration `v1-sqlite`, with a CompiledWasm rule for the prebuilt guest):

| Method | Path          | Purpose                                       |
| ------ | ------------- | --------------------------------------------- |
| POST   | `/step`       | Apply one step. Body: `{participant, event}`. |
| POST   | `/cold-start` | Cold-start the object.                        |
| GET    | `/state`      | Read the state.                               |

The SQLite `journal` table is the source of truth. The hosted loader (`src/manifest.ts`) refuses a manifest with `portability=native`, and refuses a manifest declaring more than 64 MB of memory, up front.

The `d1-journal-poc/` subfolder is a second, local-only D1 fit probe. It uses a placeholder database ID and always runs `--local`. Binding `DB` (D1):

| Method | Path        | Purpose                                                                                                                                   |
| ------ | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/health`   | Health check.                                                                                                                             |
| POST   | `/append`   | Append a journal entry.                                                                                                                   |
| GET    | `/snapshot` | Read a snapshot.                                                                                                                          |
| GET    | `/tail`     | Read the journal tail. Journal header version is `1`; entries include `created` and `caps_granted`. A D1 bookmark is not a stream cursor. |

The two proofs of concept have their own chapters, which carry their full surfaces and results: [id-worker-poc: the World Durable Object proof of concept](worker-poc.md) and [id-d1-journal-poc: the D1 journal proof of concept](d1-journal-poc.md). A third Worker belongs to ID but is not part of the hosted edition at all: the production mail Worker covered in [The mail Worker API](mail-worker.md).

## Worked example

Toy data: a bound user with `binding_id` written here as `BINDING_ID`, run under the local test harness, where the ceiling is `1073741824` bytes.

```text
PUT  /v1/kv/profile.name        body: "Ada (toy)"   → 200
GET  /v1/kv/profile.name                            → 200  "Ada (toy)"
PUT  /v1/blobs                  body: <toy bytes>   → 200  (SHA-256 hex key returned)
GET  /v1/usage                                      → 200  {usage, ceiling: 1073741824, at_cap: false}
GET  /v1/export                                     → 200  (KV plus blob index)
DELETE /v1/kv/profile.name                          → 200
DELETE /v1/blobs/<64-hex>                           → 200  (reference dropped; R2 bytes remain)
GET  /v1/nope                                       → 404  {"error":"not_found"}
```

The same sequence against the local app worker (not the test harness) stops earlier: each fully-valid request is answered `503 jurisdiction_unavailable`, because local `workerd` has no jurisdiction restriction support and the worker fails closed. That is the designed local behaviour until the #2285 / #3403 gates clear.
