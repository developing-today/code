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

## What it would host, and for whom

The hosted data plane for bound hosted-edition users. There is one `UserDO` Durable Object per `binding_id`, holding that user's:

- per-user key/value store,
- blob references (the bytes live in R2),
- a signed-object bridge store that acts as a _sync peer_: it holds signed objects and fork evidence, assigns no order, re-signs nothing, and serves no authoritative snapshot.

## The front door

`src/worker.ts` (73 lines) is the entry point. It does not authenticate users itself. It consumes an _already-authenticated_ resolved context set by an authenticated internal caller; the binding ceremony that produces that context is native code, in `pkgs/id/src/hosted_binding.rs`.

Request handling, in order:

1. Read the resolved context headers `X-Binding-Id` and `X-Jurisdiction` (and `X-Iroh-Id`).
2. Strip every client-supplied internal header.
3. Re-set the internal headers itself: `x-hosted-binding-id`, `x-hosted-jurisdiction`, `x-hosted-routed: restricted`, `x-hosted-iroh-id`.
4. Enforce the front-door body limit (see `USER_CEILING_BYTES` below; the cap is 100 MiB).
5. When `HOSTED_DIRECTORY` (below) is configured, read and validate a stable `hosted_accounts` row for the binding before any namespace access. A missing row, a jurisdiction mismatch, migration/pending metadata, or an unreadable directory fails closed; only then:
6. Forward to the per-user Durable Object through the jurisdiction-restricted namespace only.

The optional directory guard is a read of a persisted snapshot, not authentication, migration coordination, signup, or a routing lease; unset, the front door keeps consuming the upstream resolved context as a local-only scaffold and performs no directory authorization.

Routing rules in `src/routing.ts` — the only module that touches the raw `USERS` namespace:

- Durable Objects are named by `binding_id`: 32 lowercase hex characters.
- Objects are never named by email or by provider subject.
- There is no unrestricted fallback. If the restricted namespace cannot serve the request, the request fails; it is not retried against an unrestricted namespace.

## Bindings

From `wrangler.toml`: Worker name `id-hosted-worker`, `compatibility_date` `2025-06-01`.

| Binding / var               | Type                                     | Notes                                                                                                                                                                                                                   |
| --------------------------- | ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `USERS`                     | Durable Object namespace → `UserDO`      | Migration tag `v1`, `new_sqlite_classes = ["UserDO"]`.                                                                                                                                                                  |
| `TENANT_OPS`                | Durable Object namespace → `TenantOpsDO` | Migration tag `v2`, `new_sqlite_classes = ["TenantOpsDO"]`. One object per tenant, named by `binding_id`. Exported by `worker.ts` but never routed by the front door; the tenancy Worker drives it.                     |
| `BLOBS`                     | R2 bucket `id-hosted-blobs`              | Content-addressed blob bytes. Local emulation only. In the `UserDO` interface the binding is optional, and the code that needs it fails closed without it.                                                              |
| `USER_CEILING_BYTES`        | String var, optional                     | Per-user storage ceiling. Absent or empty means no ceiling. A malformed value fails writes closed. Also read by the front door for the body limit: `MAX_BODY_BYTES` is a 100 MiB cap.                                   |
| `BRIDGE_WAITING_PER_AUTHOR` | String var, optional                     | Bridge waiting-pool bound, per author. Absent means the native default in `bridge-store.ts`. A malformed value fails bridge writes closed.                                                                              |
| `BRIDGE_WAITING_TOTAL`      | String var, optional                     | Bridge waiting-pool bound, total. Same default and failure rule.                                                                                                                                                        |
| `BRIDGE_WAITING_MAX_AGE_MS` | String var, optional                     | Bridge waiting-pool bound, maximum age in milliseconds. Same default and failure rule.                                                                                                                                  |
| `HOSTED_DIRECTORY`          | Optional structural adapter              | Presence enables the persisted read guard; absence preserves local-scaffold behaviour. Not a raw D1 binding: D1's `.all()` returns `{ results }` and needs an adapting statement. No production binding is provisioned. |

Test harness: `wrangler.test.toml` defines a separate Worker, name `id-hosted-worker-test`, main `src/test-harness.ts`, with binding `TEST_USERS` → `UserDO`, bucket `id-hosted-blobs-test`, and `USER_CEILING_BYTES = "1073741824"`. It is test-only and is never an application entry point.

## UserDO routes

Implementation: `src/user-do.ts`. There are **23 paths and 25 method routes**: the 16 data-plane routes in the table below (including `GET /v1/storage`) and the 9 migration-control routes listed after the table.

Every route first runs a common guard:

1. The routing context is present.
2. The runtime jurisdiction matches the routed jurisdiction.
3. The persisted `(binding_id, jurisdiction)` pair matches. That pair is bound immutably by the first routed request and cannot be changed by later requests.

The object's SQLite schema is `SCHEMA_VERSION = 3`, with tables `meta`, `kv` and `blobs`, plus the bridge schema listed in [Data stores and schemas](data-stores.md).

| Method | Path                   | Purpose                                                                                                                                                        |
| ------ | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/v1/state`            | `binding_id`, `jurisdiction`, `schema_version`, object name.                                                                                                   |
| GET    | `/v1/usage`            | Usage, ceiling, and `at_cap`.                                                                                                                                  |
| GET    | `/v1/storage`          | The storage-contract read: `contract_version`, head, manifest, the manifest backend's capabilities, declared limits, meters, and the stored-bytes budget ladder. |
| GET    | `/v1/export`           | Full KV plus blob index export. Stays available at cap, by design.                                                                                             |
| PUT    | `/v1/kv/{key}`         | Per-user KV write. The key must match `[A-Za-z0-9._-]{1,128}`.                                                                                                 |
| GET    | `/v1/kv/{key}`         | KV read.                                                                                                                                                       |
| DELETE | `/v1/kv/{key}`         | KV delete. Available at cap.                                                                                                                                   |
| PUT    | `/v1/blobs`            | Store a content-addressed blob. The key is the SHA-256 hex of the content. Bytes are deduplicated across users in R2; each user gets a per-user reference row. |
| GET    | `/v1/blobs/{64-hex}`   | Fetch a blob this user references.                                                                                                                             |
| DELETE | `/v1/blobs/{64-hex}`   | Drop this user's reference only. The R2 bytes are deliberately not deleted; garbage collection is a separate, unimplemented family of work.                    |
| GET    | `/v1/bridge/challenge` | Issue a single-use ID-key proof nonce for the bridge.                                                                                                          |
| GET    | `/v1/bridge/heads`     | Bridge chain heads. Requires a fresh ID-key proof per call.                                                                                                    |
| POST   | `/v1/bridge/push`      | Ingest a batch of signed events. Per-event outcomes: `accepted`, `duplicate`, `fork`, `waiting`, `refused`.                                                    |
| POST   | `/v1/bridge/pull`      | Pull events beyond per-author positions. Returns a binary batch, with `x-bridge-more` and `x-bridge-heads` headers.                                            |
| GET    | `/v1/bridge/export`    | Export sets for the native `build_export`. Answers `502` naming the hash if R2 cannot produce a cited blob.                                                    |
| WS     | `/v1/bridge/ws`        | Bridge session: in-band `CHALLENGE`/`AUTH`, binary frames only.                                                                                                |

### Migration-control routes

The remaining 9 routes are the migration control family (#3404). They are dispatched ahead of every other route and are exempt from the request cap — a capped tenant must still be able to move — and a staged migration target serves nothing else until it is activated. Only the migration principal reaches them: the handler refuses any call without the migration-principal header with `403 migration_principal_required`, and the front door strips that header from client requests (only the migration coordinator sets it, on its own stub calls). All routes are POST except the two reads.

| Method | Path                      | Purpose                                                                                                                                                              |
| ------ | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/v1/migration/target`   | The staged migration target record for this object, plus its activation record once activated.                                                                     |
| POST   | `/v1/migration/import`   | Import a snapshot as the staged target. The imported data is digest-verified; a mismatch clears the staged tables and fails with `500 snapshot_verify_failed`.      |
| GET    | `/v1/migration/fence`    | The source fence status: the fence, the epoch floor, and the current mutation sequence.                                                                             |
| POST   | `/v1/migration/freeze`   | Freeze the source at its last committed mutation watermark for a migration and epoch; live bridge sockets are closed with `source_frozen`.                          |
| POST   | `/v1/migration/unfreeze` | Clear the fence, raising the epoch floor.                                                                                                                            |
| POST   | `/v1/migration/snapshot` | Export the frozen snapshot. Refused with `409 freeze_not_acknowledged` unless the source is frozen for this migration at this epoch, and `500 fence_breached` if a mutation committed after the freeze. |
| POST   | `/v1/migration/activate` | Activate the staged target: refused until every blob the staged data references is present in this jurisdiction's bucket and the staged digest still matches.     |
| POST   | `/v1/migration/discard`  | Discard a staged import, clearing the migrated tables and the target record.                                                                                         |
| POST   | `/v1/migration/seal`     | Seal the source with a final fence for the migration.                                                                                                                |

Failure shapes:

- Any other path or method: `404` with body `{"error":"not_found"}`.
- Locally, any fully-valid request: `503` with `jurisdiction_unavailable` (see "Disposition" above).
- Bridge routes additionally fail closed when the binding record names no ID (Iroh root) key.
- A KV key outside `[A-Za-z0-9._-]{1,128}` is not a valid route key.
- A blob path whose segment is not 64 hex characters does not name a blob.

## TenantOpsDO routes

Implementation: `src/tenant-ops.ts` (E2 of the hosted-tenancy component, #12797), implementing the provisioning lifecycle of the tenancy design record §4 over the central tenancy DB's `tenant_db` row (schema baseline in `pkgs/id/hosted-worker/tenancy/`). One object per tenant, named by `binding_id`. The front door does not route to it; the caller is the tenancy Worker, which sets the actor on internal headers (`x-tenancy-actor-role`, `x-tenancy-actor-id`, `x-tenancy-trigger`) after authentication, and every step refuses an actor §4 does not name for it. All routes are POST except the state read.

| Method | Path                            | Who (§4)                                       | Effect                                                                                                                                                                                                                            |
| ------ | ------------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| POST   | `/v1/tenant/request`            | owner (the bound binding)                      | Record the row `requested` with its provisioning intent; a missing or inactive binding fails validation on the row (`failed`). Idempotent.                                                                                        |
| POST   | `/v1/tenant/provision`          | platform (the object itself)                   | `requested` → `db_creating` → `db_ready`: create the tenant database through the provider seam under the deterministic request id; retries adopt the database the intent already made instead of creating a second one.           |
| POST   | `/v1/tenant/bootstrap-observed` | platform                                       | Record that the TenantDO's schema bootstrap has been observed; activation is refused until this exists.                                                                                                                           |
| POST   | `/v1/tenant/activate`           | platform                                       | `db_ready` → `active`.                                                                                                                                                                                                            |
| POST   | `/v1/tenant/suspend`            | operator, or the abuse/ceiling trigger         | `active` → `suspended`. Reversible; data untouched.                                                                                                                                                                               |
| POST   | `/v1/tenant/resume`             | operator                                       | `suspended` → `active`.                                                                                                                                                                                                           |
| POST   | `/v1/tenant/export-only`        | owner, operator, or the ceiling trigger        | `active`/`suspended` → `export_only`: reads and export stay, writes refuse.                                                                                                                                                       |
| POST   | `/v1/tenant/delete`             | owner (initiate); owner or platform (complete) | Two-phase: initiation (from `export_only` only) revokes all credential metadata and opens the cooling-off window (`deleting`); completion after the window drops the database and writes the tombstone (`deleted`, row retained). |
| GET    | `/v1/tenant/state`              | owner, operator, platform                      | The registry row. Answers in every state — suspension must not look like loss.                                                                                                                                                    |
| POST   | `/v1/tenant/credentials`        | owner                                          | E4 issuance (§4 step 6): mint a scoped, short-TTL credential for the caller's own active tenant. Answers `{credential_id, token, audience, scope, expires_at}`. The token is minted through the `TENANT_TOKEN_ISSUER` seam — the only seam that handles the opaque token value; unset, issuance fails closed (below) while revocation still works. |
| POST   | `/v1/tenant/credentials/revoke` | owner                                          | Revoke one of the caller's own credentials by its metadata handle. A credential id naming another tenant's row answers exactly like an unknown id. |
| GET    | `/v1/tenant/identity-links`     | owner                                          | List the account's identity links (H2).                                                                                                                                                                                              |
| POST   | `/v1/tenant/identity-links`     | owner                                          | Link a login door to the caller's own account, given the door proof from the caller's SSO flow.                                                                                                                                     |
| POST   | `/v1/tenant/identity-links/unlink` | owner                                       | Unlink a door, under the last-door guard: the account's single active door can only be swapped, never dropped — a supplied replacement is linked first, or nothing changes.                                                          |

Failure shapes: no or unknown actor → `401`; an actor §4 does not name for the step (including an owner naming a different binding) → `403 actor_not_permitted`; a step attempted from a state §4 does not allow → `409 invalid_transition`; activation before observed bootstrap → `409 bootstrap_not_observed`; deletion inside the cooling-off window → `409 cooling_off`. With no database provider configured, provisioning and drops fail closed with `503 provider_unavailable` and the row does not advance. Credential issuance (E4) and the identity-link routes (H2) are served here, under the owner actor and this object's serialisation gate. Issuance refusal shapes: an unusable scope → `400 invalid_scope`; a session that is not the owner's → `403 not_owner`; a session that is not live → `401 session_not_live`; any other refusal → `409`. With no token issuer bound, issuance fails closed with `503 token_issuer_unavailable`; with no binding row in the tenancy store, the served routes fail closed with `503 binding_row_missing`. Revocation of an unknown or foreign credential id → `404 credential_not_found`. Identity-link refusals: a malformed door or proof → `400 bad_door` / `400 invalid_body`; no such account (or, for unlink, no active link) → `404`; a proof naming a different binding → `403 actor_not_account_binding`; any other refusal → `409`. Deletion still revokes all credential metadata directly, as its first phase.

### The README route list is a first-slice fossil (WEB-9)

The `hosted-worker` README describes the UserDO routes as `GET /v1/state` and `PUT|GET /v1/kv/<key>`, calls the KV store minimal, and states that R2 blobs, metering and caps are later steps and out of scope. The code implements blobs (PUT, GET, DELETE), usage and metering, export, KV DELETE, and the full bridge. The README's later sections cover the bridge and export but never revise that paragraph, and blobs, usage and KV-delete appear in no README route list. That is disagreement WEB-9; the table above is the implemented surface.

## PublicPlaneDO routes

Implementation: `src/public-plane-do.ts` (component F of #9078, #12807). One object per jurisdiction, bound as the `PUBLIC_PLANE` Durable Object namespace (migration tag `v3`, `new_sqlite_classes = ["PublicPlaneDO"]`), hosting that jurisdiction's public partition: the public DB's `ReferenceStore`, the derived `ReferenceIndex`, the `GcSweeper` and the `PublicationService`, all over the object's own SQLite storage. The front door routes `/v1/publications/*` to it behind the same authenticated registry edge as the tenancy routes (#15481). There are **6 paths and 7 method routes**.

Header discipline:

- The publisher is minted by the front door from the authenticated binding and carried on `x-publication-publisher`. Client-supplied publisher headers are stripped at the door and never trusted by the object; a call without the minted header fails closed.
- The sweep route additionally requires `x-publication-sweep: 1`, set only by the Worker's `scheduled` handler on a stub call it constructs itself. The front door strips the header from client calls and never routes the `/v1/internal/` prefix at all; a sweep call without the header answers `404 not_found`, exactly like an unknown route.

Key bindings (secrets, from `PublicPlaneEnv`):

| Binding                      | Notes                                                                                                                                                                                          |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PUBLICATION_CAPABILITY_KEY` | HMAC key for read capabilities and, unless `PUBLICATION_CDN_KEY` is also set, CDN paths. Unset or empty leaves the whole plane unavailable: the R2 adapter refuses to construct without a key. |
| `PUBLICATION_CDN_KEY`        | Optional separate HMAC key for CDN paths; when unset, `PUBLICATION_CAPABILITY_KEY` serves both.                                                                                              |

| Method | Path                                  | Purpose                                                                                                                                                                       |
| ------ | ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| POST   | `/v1/publications/publish`            | Publish content to the public plane.                                                                                                                                          |
| POST   | `/v1/publications/unpublish`          | Unpublish.                                                                                                                                                                    |
| POST   | `/v1/publications/mint`               | Mint a read capability.                                                                                                                                                       |
| POST   | `/v1/publications/cdn-path`           | Issue a CDN path for published content.                                                                                                                                       |
| POST   | `/v1/publications/verify-cdn`         | Verify a CDN path back to its content and publication ids.                                                                                                                    |
| GET    | `/v1/publications/read/{...}`         | Read published content by capability path.                                                                                                                                    |
| POST   | `/v1/internal/publications/gc-sweep` | One GC sweep epoch: consume the public DB's reference events into the index, mark, sweep past-grace candidates against the authoritative store, then advance the CDN epoch. |

The sweep runs on the Worker's cron schedule (every six hours, per `wrangler.toml`), once per supported jurisdiction. Request bodies are bounded JSON objects: a body over 4096 bytes fails closed with `413 body_too_large` before any route logic reads it. Any other path or method: `404` with `not_found`. With no capability key provisioned, the plane fails closed with `503 publication_unavailable`.

## In-package surfaces that the front door does not route

These modules exist in the package but are not routed by `worker.ts`:

| Module                                               | What it is                                                                                                                                                                                                                                                              |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/provisioning.ts`, `src/provisioning-surface.ts` | The provisioning surface.                                                                                                                                                                                                                                               |
| `src/tenant-ops.ts`                                  | `TenantOpsDO`, the tenancy provisioning state machine (see TenantOpsDO routes above). Exported and bound, but driven by the tenancy Worker, not the front door.                                                                                                         |
| `src/account-directory.ts`                           | Account directory.                                                                                                                                                                                                                                                      |
| `src/identity-link.ts`                               | SSO relying-party identity links (H2 of #9086, #14260): the link/unlink API over the tenancy `identity_link` table (migration `0002_identity_link.sql`). One row per linked login door, keyed by the provider's subject at that door; email never appears in the table. Served through TenantOpsDO since #15481 (see TenantOpsDO routes above). |
| `src/admission-gate.ts`                              | Admission gate.                                                                                                                                                                                                                                                         |
| `src/export.ts`                                      | Export support behind `/v1/bridge/export`.                                                                                                                                                                                                                              |
| `src/currency/{gateway,ledger,relay,crypto}.ts`      | A currency gateway proof of concept. Its own documentation states it is "not the permanent currency service": an in-process ledger stub modelled on TigerBeetle, gateway-signed balance snapshots, and a UserDO relay that reconciles by request-ID lookup.             |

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
