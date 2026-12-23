# The hosted edition

ID is local-first: a native node holds its own stores and keys. The hosted edition is the same system offered as a service — a user's store and sync peer run in a Cloudflare Durable Object, bound to that user by a native binding ceremony, so a user without a running node still has a home for their signed objects. This chapter describes the hosted edition exactly as it stands, and the standing is the first fact:

**Deployment split (#27686):** `pkgs/id/hosted-worker/wrangler.toml` remains the local dev and test scaffold (retaining all three `us`/`eu`/`fedramp` R2 declarations required by `test/routing.test.ts`). Production deployment uses the sibling `wrangler.deploy.toml` via `.github/workflows/id-hosted-worker-deploy.yml`, which binds the provisioned `TENANCY_DB` D1 database (`id-hosted-tenancy`, migrations `0001..0005` applied, `schema_version = '5'`) and US/EU R2 buckets (`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`) while intentionally omitting unentitled Workers for Platforms (`TENANT_WORKERS`) and FedRAMP (`BLOBS_FEDRAMP`, `WORLD_BLOBS_FEDRAMP`) bindings (`src/routing.ts` fails closed when absent). (The pre-release Launchpad sandbox Worker in `pkgs/id-explorer/` is a separate package; see [Launchpad web, Android and audio architecture](../plans/launchpad-platform.md).)

## The binding ceremony is native; caller authentication is the worker's

Binding a hosted identity to an ID key happens natively, in the facade crate at `pkgs/id/src/hosted_binding.rs`, with companion facade modules `hosted_export` and `hosted_ingest`. Caller authentication at the hosted door is the worker's own work (#15479): the front door resolves the presented credential server-side against the front-door caller directory (`FRONT_DOOR_CALLERS`) to the caller's own binding and jurisdiction, then requires an active binding and account in the central tenancy registry. Those resolved values — never client-supplied headers — are the routing input; client copies of the internal headers are stripped and grant nothing.

The front door (`src/worker.ts`) handles `GET /v1/capabilities` and diverts the internal operator routes (`/v1/internal/bindings/*`, `/v1/internal/tenancy/*`, and `/v1/internal/migrations/*`) before caller authentication (the migration-operator path carries its own dedicated `MIGRATION_OPERATOR_TOKEN` credential). After authentication and the registry check it routes two families before the per-user data plane: `/v1/tenant` / `/v1/tenant/*` to the caller's own `TenantOpsDO` with the owner actor minted from the authenticated binding, and `/v1/publications` / `/v1/publications/*` to the jurisdiction's `PublicPlaneDO` with the publisher minted the same way. Everything else is forwarded to the per-user Durable Object through the jurisdiction-restricted namespace only, with the internal context re-set by the door itself (`x-hosted-binding-id`, `x-hosted-jurisdiction`, `x-hosted-routed: restricted`, plus the resolved ID-key header when the caller record carries one). Objects are named by `binding_id` — 32 lowercase hex characters — never by email or provider subject. `src/routing.ts` is the only module that touches the raw `USERS` namespace, and there is no unrestricted fallback. A `scheduled` handler drives the per-jurisdiction publication GC sweep. The jurisdiction side of this fence is covered in [Residency, jurisdiction and boundaries](residency.md).

## Bindings

The worker's `wrangler.toml` (compatibility date `2025-06-01`, name `id-hosted-worker`) declares:

- `USERS` — a Durable Object namespace bound to the `UserDO` class, migration tag `v1`, with SQLite-backed classes (`new_sqlite_classes = ["UserDO"]`).
- `TENANT_OPS` — a Durable Object namespace bound to the `TenantOpsDO` class, migration tag `v2`. The front door routes owner-scoped `/v1/tenant` calls to it (#15481).
- `PUBLIC_PLANE` — a Durable Object namespace bound to the `PublicPlaneDO` class, migration tag `v3`, one object per jurisdiction (#12807). The front door routes `/v1/publications` calls to it.
- `TENANCY_DB` — a D1 database (`id-hosted-tenancy`), the central account/binding registry the front door checks every request against.
- `TENANT_WORKERS` — a dispatch namespace binding (`id-tenant-workers`, `#15538`) for dispatching per-tenant User Worker scripts isolated to their own `TENANT_DB` binding.
- `FRONT_DOOR_CALLERS` — an optional string variable: the caller directory (#15479), a JSON array of `{ token, bindingId, jurisdiction, irohId?, clientSideEncryption? }` records. Absent means no callers are admitted.
- `MIGRATION_OPERATOR_TOKEN` — an optional string variable (secret): the dedicated credential for the `/v1/internal/migrations/*` operator routes. Unset keeps migration control disabled.
- `BLOBS_US`, `BLOBS_EU`, `BLOBS_FEDRAMP` — R2 buckets named `id-hosted-blobs-us`, `id-hosted-blobs-eu` and `id-hosted-blobs-fedramp`, one per supported jurisdiction, holding content-addressed user blob bytes (#3811 slice A, #9954). Local emulation only.
- `WORLD_BLOBS_US`, `WORLD_BLOBS_EU`, `WORLD_BLOBS_FEDRAMP` — separate R2 buckets named `id-world-blobs-us`, `id-world-blobs-eu` and `id-world-blobs-fedramp` holding world-owned blob bytes (`#9935`), isolated from the per-user `BLOBS_*` buckets. Local emulation only.
- `USER_CEILING_BYTES` — an optional string variable: the per-user storage ceiling. Absent or empty means no ceiling; a malformed value fails writes closed. The front door also reads it for the body limit; `MAX_BODY_BYTES` caps a request body at 100 MiB.
- `BRIDGE_WAITING_PER_AUTHOR`, `BRIDGE_WAITING_TOTAL`, `BRIDGE_WAITING_MAX_AGE_MS` — optional string variables bounding the bridge waiting pool. Absent means the native defaults in `bridge-store.ts`; malformed values fail bridge writes closed.
- `[triggers] crons = ["23 */6 * * *"]` — declared in `wrangler.toml` for the per-jurisdiction public-plane GC sweep (#12807), deployed via `wrangler.deploy.toml` (#27686) and tracked as a Surface 7 schedule in `doc/fleet-schedule-registry.md`.

A separate test harness config (`wrangler.test.toml`, name `id-hosted-worker-test`) binds `TEST_USERS` to the same `UserDO` class, a bucket `id-hosted-blobs-test`, and `USER_CEILING_BYTES = "1073741824"`. It is test-only and is never an application entry point.

Locally, the worker fails closed on jurisdiction: local workerd does not implement jurisdiction restrictions, so every fully valid request receives 503 `jurisdiction_unavailable`, by design.

## What UserDO implements

The per-user object is `UserDO` in `src/user-do.ts`. Its schema version is 3, stored in SQLite tables `meta`, `kv` and `blobs`, plus the bridge schema (`bridge_events`, `bridge_chains`, `bridge_forks`, `bridge_proof_ids`, `bridge_proof_headers`, `bridge_waiting`, `bridge_waiting_by_dep`, `bridge_meta`, `bridge_ws_sessions`) — the same table family as the native event store in [Events and the signed audit chain](events.md), under `bridge_` names.

Every route first runs the common guard: routing context present, runtime jurisdiction matches, and the persisted (binding_id, jurisdiction) pair — bound immutably by the first routed request — matches. The object exposes 29 method routes over 26 paths; the table below lists the 16 data-plane routes (including `POST /v1/bridge/b02-snapshot`), and the remaining routes — `GET /v1/storage`, `GET /v1/custody` and the 11 migration-control routes (#3404, including `POST /v1/migration/rehome-d1` and `POST /v1/migration/event-log/serve-d1`) — are tabulated in [The hosted Worker API](../reference/hosted-worker.md).

| Method and path             | Purpose                                                                                                             |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `GET /v1/usage`             | Usage, ceiling, and whether the user is at cap (`at_cap`)                                                           |
| `GET /v1/export`            | Full KV and blob index export; stays available at cap, by design                                                    |
| `GET /v1/state`             | binding_id, jurisdiction, schema_version, object name                                                               |
| `GET /v1/bridge/challenge`  | Issue a single-use ID-key proof nonce (bridge, #3818)                                                               |
| `POST /v1/bridge/b02-snapshot` | Verify and persist a B02 bridge snapshot payload                                                                 |
| `GET /v1/bridge/heads`      | Bridge chain heads; a fresh ID-key proof is required per call                                                       |
| `POST /v1/bridge/push`      | Ingest a batch of signed events; outcomes are accepted, duplicate, fork, waiting, refused                           |
| `POST /v1/bridge/pull`      | Pull events beyond per-author positions; binary batch, with `x-bridge-more` and `x-bridge-heads` headers            |
| `GET /v1/bridge/export`     | Export sets for the native `build_export` (#13157); 502 naming the hash if R2 cannot produce a cited blob           |
| `WS /v1/bridge/ws`          | Bridge session; in-band CHALLENGE/AUTH, binary frames only                                                          |
| `PUT /v1/blobs`             | Store a content-addressed blob, keyed by SHA-256 hex; deduplicated across users, with a per-user reference row      |
| `GET /v1/blobs/{64-hex}`    | Fetch a referenced blob                                                                                             |
| `DELETE /v1/blobs/{64-hex}` | Drop this user's reference only; the R2 bytes are deliberately not deleted (garbage collection is the #9935 family) |
| `PUT /v1/kv/{key}`          | Per-user KV write; the key must match `[A-Za-z0-9._-]{1,128}`                                                       |
| `GET /v1/kv/{key}`          | KV read                                                                                                             |
| `DELETE /v1/kv/{key}`       | KV delete; available at cap                                                                                         |

Any other path or method returns 404 with `{"error":"not_found"}`. Bridge routes additionally fail closed when the binding record names no ID (Iroh root) key.

Read the table as a data plane, because that is what it is. The hosted object holds one bound user's KV, blob references, and a signed-object bridge store. As a sync peer it holds signed objects and fork evidence; it assigns no order, re-signs nothing, and serves no authoritative snapshot. Ordering and authority stay with the authors' chains, exactly as on a native node.

Also in the package, but not routed by `worker.ts`, are `src/provisioning.ts` and `provisioning-surface.ts` (a provisioning surface), `src/account-directory.ts`, `src/admission-gate.ts`, `src/export.ts`, `src/tenant-ops.ts` (the `TenantOpsDO` provisioning state machine of the tenancy design §4 — exported and bound as `TENANT_OPS`; the front door routes owner-scoped calls to it, while platform/operator-actor calls arrive by other doors), and a currency gateway proof of concept under `src/currency/` (`gateway`, `ledger`, `relay`, `crypto`; #2298). The currency proof of concept is explicitly not the permanent currency service: it is an in-process ledger stub modelled on TigerBeetle, with gateway-signed balance snapshots and a UserDO relay reconciling by request-ID lookup. [Currency, tokens and metering](currency.md) covers it in place.

## Identity links: which doors open an account

The tenancy control plane's account registry is keyed by `account_id`, and an account is opened through a login **door** — `github`, `google`, `microsoft` or `devtoday`. Which doors open which account is the `identity_link` table in the central tenancy database (migration `0002_identity_link.sql`, H2 of #9086; the schema is inventoried in [Data stores and schemas](../reference/data-stores.md)). The link/unlink API over it is `src/identity-link.ts`, a library module rather than a routed surface: its `resolveAccountIdByDoor` is the lookup the SSO front door (H1) wires to the tenancy DB. Only **active** links resolve — an unlinked door stops opening the account immediately — and the lookup takes the door explicitly, because the (door, provider subject) pair is the key and no subject-only lookup is offered.

The module enforces one ceremony for every mutation:

- **Link** requires both an authenticated session on the account — resolved by the caller through an existing active door, with the session's binding verified as the account's own active binding — and a completed upstream login on the new door (the door plus the subject it issued). Links are only ever added to the session's own account; there is no way to name another account as the target. First-link and account creation are the provider's gated path (design §4.4), not this API: the account row must already exist.
- **Unlink** is guarded by the last-door rule: an account's single active link cannot be unlinked without a replacement door linked in the same operation, because an account with no doors is unrecoverable except by Drew-level intervention. The replacement is linked first, and only then is the old door unlinked; if the replacement link is refused, nothing changes.
- **One account per door-identity, ever.** The table's uniqueness spans history, so a second account claiming a door-identity the first account once held — even after unlink — is refused (`door_identity_claimed`). The owning account re-linking its own unlinked door reactivates the retained history row.
- **Every change is audited, atomically.** Each link and unlink writes an `identity_link_event` row (actor binding and timestamp) in the same transaction as the state change (#15024), so a failed audit insert leaves no unaudited identity mutation behind and the caller can simply retry. Refusals change nothing and write nothing: domain refusals are returned as `{ ok: false, reason }` — `bad_door`, `account_not_found`, `actor_not_account_binding`, `door_identity_claimed`, `already_linked`, `link_not_active`, `last_door_guard` — never thrown and never partially applied.

Continuity is by construction: tenant access keys off `account_id` and `binding_id`, never off a door, and the module touches no `binding`, `tenant_db`, `role_grant` or `credential` rows for effect — so linking or unlinking cannot touch tenant rows, re-key a database, or invalidate a session's tokens. Email is contact-only and never appears in the link tables at all.

## What it does not yet do

The list of absences is part of the specification of the current state:

- Unentitled Cloudflare account features remain intentionally omitted from `wrangler.deploy.toml`: `TENANT_WORKERS` (Workers for Platforms) and `BLOBS_FEDRAMP` / `WORLD_BLOBS_FEDRAMP` fail closed in `src/routing.ts` when absent (#27686).
- Local `wrangler dev` does not implement jurisdiction restrictions, so local jurisdiction-restricted namespace calls stay fail-closed (`503 jurisdiction_unavailable`).
- `DELETE /v1/blobs/{64-hex}` drops only the user's reference row and never deletes R2 bytes inline; deferred mark-and-sweep GC lives in `src/gc-sweep.ts` (#12806) and is driven on the 6-hourly public-plane cron schedule (`PublicPlaneDO`).
- Survey disagreement WEB-9 is resolved: `pkgs/id/hosted-worker/README.md` has been updated and now documents the full 26 paths / 29 method routes (15 client/bridge paths with 18 method routes plus 11 internal `/v1/migration/*` paths with 11 method routes), including blobs, custody, usage and metering, storage contract, export, KV DELETE, and the signed-object bridge.

## worker-poc: a completed proof, not a service

`pkgs/id/worker-poc` is a separate, finished proof of concept for #2271: run one example world unmodified in a Worker isolate and prove journal equality against the native wasmtime host. All of its acceptance boxes are checked (2026-11-01). Nothing in it is a production path.

Its worker (`src/worker.ts`) exposes a `WorldObject` Durable Object (binding `WORLD`, migration `v1-sqlite`, a CompiledWasm rule for the prebuilt guest) with three routes: `POST /step` taking `{participant, event}`, `POST /cold-start`, and `GET /state`. A SQLite `journal` table is the source of truth. The hosted loader (`src/manifest.ts`) refuses `portability=native` manifests and manifests declaring more than 64 MiB of memory, up front.

A subfolder, `d1-journal-poc/`, is a second, local-only fit probe for D1 (`DB`, `TENANT_A_DB`, and `TENANT_B_DB` bindings): `GET /health`, `POST /append`, `GET /snapshot`, `GET /tail`, plus `#15538` slice-3 tenant isolation routes `POST /tenant-append`, `GET /tenant-event`, `GET /tenant-head`, with journal header version 1 entries `created` and `caps_granted`, placeholder database IDs, and always `--local`. Its own note records that a D1 bookmark is not a stream cursor.

Both proofs of concept have their own chapters: [id-worker-poc: the World Durable Object proof of concept](../reference/worker-poc.md) and [id-d1-journal-poc: the D1 journal proof of concept](../reference/d1-journal-poc.md).

## Where the rest lives

The design for a deployed hosted edition — provisioning and SSO binding, per-user stores, storage contracts, self-hosted tier adapters and the media plane — is carried by the design chapter hosted and serverless editions (30 records in the survey's mapping). The shipped scaffold above is the ground that design stands on, and this chapter's claim is only the scaffold's: implemented locally, gated, and not running anywhere.
