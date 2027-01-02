# Tenancy control plane (component E)

The central tenancy database: one SQLite database (provisioned on
Cloudflare D1 as `TENANCY_DB` in `../wrangler.deploy.toml`, with legacy
Turso columns preserved for compatibility) holding the
account registry, binding pointers, the tenant/database registry,
role grants, peer policy, publish records, credential metadata and
the SSO identity links — and nothing else. Design record:
`doc/2026-11-17T16-55-00Z_design_hosted-tenancy-architecture`
(component E of epic #9078, issue #9083); the identity-link tables
are H2 of #9086 (issue #14260), designed in
`doc/2026-11-24T04-50-00Z_design_sso-relying-party-9086` §4.3.

This directory is the schema home for that database. The tenant
**data** plane (per-user databases and the `UserDO` that serves them)
is `../src/`; this is the control plane above it, queried by tenancy
Workers and driven, per tenant, by the `TenantOpsDO` in
`../src/tenant-ops.ts` (E2, #12797): the §4 provisioning state
machine over the `tenant_db` row — intent-first idempotent creation,
retry, compensation, and the two-phase deletion. E2 needed no schema
change: the baseline row already carries every field the machine
writes, and the machine's own journal lives in the object's storage,
not in this database.

## The invariant (design §2.3, "never central")

The tenancy DB holds **no user content, no keys, and no token
values**. Tokens are metadata only: the `credential` table records
scope, expiry and a `jti` revocation handle, never the token. The
public root key appears as `iroh_id` and nothing more. A tenancy-DB
dump must not yield content or database access.

`../test/tenancy-schema.test.ts` enforces this: it applies all
migrations (`0001`–`0005`, `meta.schema_version = 5`) and fails if any
content/key/token column appears, if the schema drifts from the schema
of record (the §2.1 baseline plus the H2 link tables and per-tenant
D1/residency/activation columns), or if a participant kind gets
special-cased.

## Peer principle

Hosted, Rust-binary and self-hosted nodes are the same participant
kinds. `tenant_db.participant_kind`
(`user_hosted | user_native | self_hosted_node | public`) is
configuration on the shared registry row; there are no hosted-only
tables and the sync/publish protocols never branch on "hosted".

## Migrations

Numbered, append-only SQL files in `migrations/`, applied in order.
`0001_tenancy_baseline.sql` is the §2.1 baseline (E1, #12796); later
E slices add migrations here rather than editing landed ones when
they need schema the baseline lacks (E2 provisioning needed none;
E4 credentials and E5 publish are the expected next authors).
`0002_identity_link.sql` (H2 of #9086, #14260) adds the
`identity_link` table — which login doors open which account — and
its append-only audit table `identity_link_event`; the link/unlink
API over them is `../src/identity-link.ts` (`schema_version = 2`).
`0003_d1_database_id.sql` (#15538) adds `tenant_db.database_id` for
per-tenant Cloudflare D1 databases while retaining the legacy Turso
columns (`schema_version = 3`).
`0004_event_log_residency.sql` (#15538) adds `tenant_db.event_log`
(`'do'` default, `CHECK (event_log IN ('do', 'd1'))`) and
`tenant_db.event_log_rehomed_at` to record event-log residency
(`schema_version = 4`).
`0005_tenant_worker_activation.sql` (#20353) adds
`tenant_db.tenant_worker_activation` to record the verified WFP target
activation proof before front-door dispatch switches
(`schema_version = 5`). `meta.schema_version` records the applied
schema version, mirroring the `UserDO` bootstrap pattern in
`../src/user-do.ts`.

Two deliberate statements of the design's rules over its sketch DDL
are documented in the baseline's header: the active-binding rule is
a partial unique index (not the sketch's table-level UNIQUE, which
would break the rebind chain), and the vocabularies the record names
as closed carry CHECK constraints.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows, Cloudflare Worker crons, and fleet automation cadences.
- [Hosted Worker Deploy Config](../wrangler.deploy.toml) — binds `TENANCY_DB` (`id-hosted-tenancy`, `migrations_dir = "tenancy/migrations"`) on `id-hosted-worker` and declares Surface 7 cron triggers `crons = ["23 */6 * * *", "41 * * * *"]`.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — `id` workflow covering `pkgs/id` checks, scheduled daily at `41 8 * * *` (08:41 UTC) plus manual `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Host ABI & Platform Contract

Tenants provisioned through this schema run Roc guest worlds, browser apps, and native CLI tools executing against three living host ABI contracts (audited at `45e7768a214b`):

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
