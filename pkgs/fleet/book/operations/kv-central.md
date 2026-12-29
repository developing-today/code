# Running the `fleet kv` central plane

Hosts reach the shared `fleet kv` primary only through the hosted kv door
on `fleet-hosted`. They never connect to Turso directly. This page covers
wiring the door and the hosts, checking that it is ready, and backing up
and restoring a session's partition through it. It covers #13316,
acceptance 5 and the v1 operational integration. Design:
`doc/2026-11-23T12-45-00Z_design_fleet_kv` §4, §9, D011 and D014.

## Wire the door

| Setting                       | Where                  | What it is                                                                                                                                                                                                                                                                                          |
| ----------------------------- | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `KV_LIBSQL_URL`               | `[vars]` of the Worker | The shared primary, `libsql://…` or `https://…`. When it is unset, the door answers 503.                                                                                                                                                                                                            |
| `KV_LIBSQL_AUTH_TOKEN`        | Worker secret          | The primary's Turso token. Only the Worker holds it, and it is never given to hosts or agents.                                                                                                                                                                                                      |
| `KV_GROUP_LIBSQL_URLS`        | `[vars]` of the Worker | Granted group databases, as a JSON object mapping database name to its `libsql://…` or `https://…` URL. Unset means no group databases: the group door answers 503.                                                                                                                                 |
| `KV_GROUP_LIBSQL_AUTH_TOKENS` | Worker secret          | The group databases' Turso tokens, as a JSON object mapping database name to token. A database with no entry is reached without one. Only the Worker holds them.                                                                                                                                    |
| `TENANCY_D1`                  | D1 binding             | Separate authoritative D1 database required for group grant admission, membership-dependent group-door access, `POST /v1/kv/memberships`, and `POST /v1/kv/namespace-owners`. Kept separate from `QUEUE_D1`, `FLEET_CONFIG_D1`, and the KV primary; when unset, those paths fail closed with `503`. |
| `KV_BLOBS`                    | R2 bucket binding      | Object store for the sibling `kv-upload` blob plane (`PUT /v1/kv/blobs`, `POST /v1/kv/blobs/capability`, `GET /v1/kv/blobs/read`, `POST /v1/kv/blobs/purge`, #13318). When unset, blob routes fail closed with `503`.                                                                               |

The door runs the schema migrations itself, from the catalogue, the first
time an isolate serves a request. A failed migration is retried on the next
request. Hosts never send DDL.

## Wire a host

```sh
export FLEET_KV_URL=https://<fleet-hosted>/v1/kv
export FLEET_KV_TOKEN_FILE=/run/fleet/kv-token   # mode 0600
```

The token file holds one of three credentials:

- **A person's RP token:** the caller reads and writes only as its own
  tenancy binding id. The session's launch identity `owner_user_id` must
  be that binding id.
- **An agent's RP token:** the same rule, and the token must name its lane
  and session.
- **A service token scoped to the `kv` door:** for a host daemon that
  sweeps for several users. It is trusted for any owner, but only inside
  its route scope.

A per-user Turso data-plane token is refused with
`data_plane_credential_refused`. Central access never uses one.

Namespace definitions and grants are admin statements. They need the
`kv-admin` role on an RP token, or a service token scoped to the `kv-admin`
door as well as `kv`.

## Define namespaces

A host can use a namespace only after it is defined on central. Run these
with an admin credential in `FLEET_KV_TOKEN_FILE`. They never open a local
store, so they work from a machine with no session.

```sh
fleet kv namespace define status --shared fleet-status
fleet kv namespace define notes --private --blob-threshold 65536
fleet kv namespace list
```

- `--shared SCOPE` puts every agent in one shared scope. `--private` gives
  each owner and context its own scope.
- Defining a namespace again keeps the settings you leave out and raises
  its policy epoch.
- Changing a namespace between shared and private is refused with
  `namespace_scope_change`, because its existing keys would be stranded.
- Hosts pick up a change on their next `fleet kv sync`.
- Central holds every inline write to the threshold it has now. A host that
  still has an older, larger threshold gets `inline_above_ceiling`, and its
  value waits until the next sync places it as a blob.

## Reach a group database

A group database exists only behind a `kv_grants` row (design D014).
Hosts reach one through the group door, never with its Turso token:

```sh
export FLEET_KV_GROUP_URL=https://<fleet-hosted>/v1/kv/groups/<database>
```

A pipeline posted there runs the primary door's catalogue, identity
and scope checks, plus two of its own:

- a `kv_grants` row on the shared primary must name this database for
  every namespace the batch touches, or the batch is refused with
  `namespace_not_granted` before anything is forwarded;
- the database must be wired in `KV_GROUP_LIBSQL_URLS`, or the door
  answers 503 `group_db_unprovisioned`.

Admin statements never run on the group door (`kv_group_admin_refused`):
definitions and grants live on the primary. Provisioning a group
database means minting it, writing the grant row, wiring its URL on
the Worker, and replicating the granted namespaces' definitions into
it — the door migrates its schema and checks scopes against its own
`kv_namespaces`, so an unreplicated namespace refuses with
`kv_scope_refused`.

## Collect unreferenced blobs

A blob that no key references any more is collected in two steps. Run one
pass per partition, with the same admin credential:

```sh
fleet kv blob gc eu/standard
```

- The pass marks every published blob in the partition that nothing
  references, and clears a mark once a reference lands or the object is gone.
- It fences the delete of each blob that stayed unreferenced for the grace,
  24 hours by default (`--grace-ms` changes it).
- It prints `partition=… marked=N cleared=N deleted=N`, then one
  `deleted content=DIGEST epoch=N` line per fenced delete. A fenced delete
  retires the central record; the bytes stay in the bucket.
- `fleet kv blob gc eu/standard --purge` then has the blob door remove the
  bytes of every deleted blob that no published row names. It prints one
  `purged content=DIGEST` line per removal and ends with
  `purged=N released=N`; a released blob is retried by the next purge.
  While a purge holds a blob, uploading the same bytes is refused with
  `kv_blob_purge_in_progress`; upload again once it is done.

## Check readiness

- `GET /health` reports `kv.primary_configured`. It is a boolean and
  never the URL. `kv.groups_configured` counts the group databases
  wired on the Worker; it never names one.
- `fleet kv sync` from a wired host pulls the namespace definitions
  through the door. It exits 0 when the door, the credential and the
  primary all work.

## Validate the KV bindings before deployment (#19872)

The authoritative deployment shape is `pkgs/fleet/hosted-worker/wrangler.toml`,
released through `.github/workflows/cf-worker-versions-release.yml` (the
staged, exact-commit Cloudflare versions gate). The four KV settings map
to their sources as follows — the same split as the "Wire the door"
table above:

| Setting                       | Source                                                                                                                                                         |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `KV_LIBSQL_URL`               | `[vars]` in `wrangler.toml` (per environment)                                                                                                                  |
| `KV_LIBSQL_AUTH_TOKEN`        | Worker secret, installed by name at deployment (`wrangler versions secret put`); the value is minted when the primary is provisioned and never lives in a file |
| `KV_GROUP_LIBSQL_URLS`        | `[vars]` in `wrangler.toml` (per environment)                                                                                                                  |
| `KV_GROUP_LIBSQL_AUTH_TOKENS` | Worker secret, installed by name at deployment; one entry per provisioned group database                                                                       |

Before pointing traffic at an environment, run the preflight against
that environment's exported vars and secrets:

```sh
cd pkgs/fleet/hosted-worker
npm run kv-preflight
```

It prints a JSON assessment (primary configured or not, group
databases counted and named, problems as stable codes) and exits 1
when the bindings are not ready — an absent primary reports
`kv_primary_not_configured`, the door's own refusal code, and
malformed group maps are named per entry instead of being silently
dropped the way the door's runtime parse drops them. The output never
contains a configured value, so it is safe to paste into an issue or
a deploy log.

Non-production verification, in an isolated environment (a wrangler
`--env` target or a preview version — never production):

1. With the four settings absent, `GET /health` reports
   `kv.primary_configured` false and `kv.groups_configured` 0, and
   the kv door answers 503 `kv_primary_not_configured` — the
   documented fail-closed response.
2. Set the four settings for that environment only, redeploy that
   environment, and re-check: the preflight exits 0, `/health`
   reports `kv.primary_configured` true and `kv.groups_configured`
   equal to the wired group count, and `fleet kv sync` from a wired
   host exits 0.
3. Rollback is removing only these four settings from that
   environment and redeploying; no other door's configuration is
   touched. Production deployment remains a separate hands action
   after this verification is on record.

The repeatable manual check is `.github/workflows/fleet-hosted-kv-nonprod.yml`.
It creates a run-specific Worker from the isolated
`wrangler.kv-preview-*.toml` configs, with no production service, D1, KV
namespace, route or data binding. The configured pass uses reserved `.invalid`
URLs and randomly generated short-lived tokens; the workflow checks readiness
and `/health`, then deletes the preview Worker in its exit cleanup. It never
connects to a database or sends a KV write.

**Recorded verification (2026-12-05):** [preview run #47473845291](https://github.com/developing-today/code/actions/runs/47473845291) observed `kv_primary_not_configured` with primary false and zero groups, then passed preflight with primary true and one configured/authenticated group; `/health` reported the same count, and cleanup deleted the temporary Worker. The focused [Fleet test run #47470828239](https://github.com/dezren39/fleet/actions/runs/47470828239) passed 31 KV route and preflight tests with zero failures. This establishes fail-closed configuration and readiness reporting; it does not claim that a Turso primary or group database was reachable. Production remains unchanged.

## What the door refuses

The door forwards only the statements in
`pkgs/fleet/hosted-worker/src/kv-catalog.json`, matched by exact text.
That file is generated from `pkgs/fleet/crates/fleet-kv/src/catalog.rs`,
and a test keeps it equal. After a client statement changes, regenerate
the file with
`FLEET_KV_WRITE_CATALOG=1 cargo test -p fleet-kv central_catalog`.

| Code                        | Status | Meaning                                                                                                                |
| --------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------- |
| `kv_primary_not_configured` | 503    | No `KV_LIBSQL_URL`.                                                                                                    |
| `kv_pipeline_malformed`     | 400    | The body is not the client's one-transaction batch, or an argument is malformed.                                       |
| `kv_statement_not_allowed`  | 403    | A statement is not in the catalogue.                                                                                   |
| `kv_admin_required`         | 403    | A namespace or grant change without `kv-admin`.                                                                        |
| `kv_identity_refused`       | 403    | An owner or writer other than the caller.                                                                              |
| `kv_scope_refused`          | 403    | The scope is neither the namespace's shared scope nor the caller's own private scope, or the namespace is not defined. |
| `kv_primary_failed`         | 502    | The primary did not answer.                                                                                            |
| `service_token_route_scope` | 403    | The service token is not scoped to `kv`.                                                                               |
| `group_db_unprovisioned`    | 503    | The group door's database is not wired in `KV_GROUP_LIBSQL_URLS`.                                                      |
| `namespace_not_granted`     | 403    | No `kv_grants` row authorizes the group door's database for a namespace the batch touches.                             |
| `kv_group_admin_refused`    | 403    | An admin statement was posted to the group door; definitions and grants run on the primary.                            |
| `kv_membership_unavailable` | 503    | Authoritative tenancy membership is not configured or unavailable for grant admission / membership checks (`#19892`).  |

## Back up and restore a partition

Each session's partition is archived to the primary through the door. The
local host snapshots in [Backing up `fleet kv`](kv-backup.md) are a
separate mechanism.

- `fleet kv sync` sweeps this session's intents. It also writes a
  checkpoint when the last one is 15 minutes old or there is none.
- `fleet kv backup` syncs, then writes a checkpoint now.
- `fleet kv restore --archive` on a fresh host adopts the newest
  checkpoint. It never overwrites a key the host already has history for,
  and it then sweeps.

A checkpoint is a 15-minute online target, not a recovery point. Two kinds
of write are lost if the disk is lost:

- writes made after the checkpoint;
- writes made while the primary was unreachable.

Values over the inline threshold and working files are archived as
references to published blobs (`#13318`, acting as GC roots while the
checkpoint holds them) when the host has the upload door and the namespace
has a blob placement; without the door or a placement they are recorded as
`unprotected` and reported as `protection_unavailable_needs_phase3`.

## Grant admission readiness

Grant admission stays disabled until a production tenancy backend can
answer current membership by canonical `bindingId` and normalized group
ID, record operator-authorized membership changes in an append-only
audit trail, and establish namespace ownership. The current fixture
membership contract is for tests and local development only. Do not use
`grants.upsert` through the hosted KV pipeline as an admission path: the
door returns `kv_membership_unavailable` before forwarding it, including
for callers with `kv-admin`. Membership removal must be checked on each
admission and group-door authorization; existing grant rows remain
stored until explicitly revoked, but removal must stop that member's
group-door access once the authoritative source is connected.
