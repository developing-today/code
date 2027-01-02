# Design: residency, jurisdiction and boundaries

This chapter covers 11 design records, the smallest design theme in the book. The survey keeps it as its own chapter rather than dissolving it into the hosted-editions chapter, for a stated reason: residency is a named programme thread with its own blocker chain, #3399 → #3400–#3404. It describes the system as designed in the programme's design archive. The final section states what runs today across server configuration, host CLI migration verbs, and the hosted Worker.

## The framework: declarations, evidence, enforcement

The framework record is `2026-11-08_design_id5683.md` (2026-11-08): the residency and boundaries framework — declarations, evidence, and an enforcement skeleton. The design's three-part structure is the chapter's structure:

1. A declaration states where data of a given class may reside and which boundaries it may cross.
2. Evidence states the facts a verifier can check: where a store is, where a request was routed, which jurisdiction a node claims and can prove.
3. Enforcement acts on declarations plus evidence: admit, route, restrict or refuse.

The evidence model has its own decision record: `2026-11-09_design_id5876_residency_evidence_model.md` (2026-11-09), the residency evidence model for ID. The enforcement inputs are designed in `2026-11-17T21-55-00Z_design_id8851_boundary_inputs.md` (2026-11-17): boundary enforcement inputs — declaration residence, evidence sources, and the verifier (#8851). A boundary decision in this design is a function of a stored declaration and named evidence sources, checked by a named verifier; it is not an operator's judgement call at request time.

The audit side is designed in `2026-11-08T09-15-00Z_design_boundary_audit_appeals.md` (2026-11-08): boundary audit and appeals UX — a boundary refusal produces an audit record, and the person refused has an appeals path with a designed interface. The sanctions boundary is a data model, decided in `2026-11-10T19-52-00Z_design_id_sanctions_boundary` (2026-11-10): the sanctions boundary data model, decision record for #5878. Sanctions enter the design as data with a model, not as a hard-coded list in a request path.

## Jurisdiction-aware stores and partitioned worlds

Two records of 2026-11-01, plus a third under a plainer name, design the hosted store side:

- `2026-11-01_design_id2283.md` (2026-11-01): jurisdiction-aware per-user hosted stores.
- `2026-11-01_jurisdiction_aware_user_store_design.md` (2026-11-01): jurisdiction-aware hosted user stores — a second record on the same subject, filed without the issue-number naming of the first.
- `2026-11-01_design_id3397.md` (2026-11-01): jurisdiction-partitioned hosted worlds and world blobs — a hosted world and its blobs reside in one jurisdiction partition, as a property of the world, not of each request.

The platform mechanism underneath the store design is investigated in `2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning` (2026-10-29): Durable Object jurisdiction and data-location pinning for per-user stores — whether the hosted platform can pin a per-user object to a jurisdiction at all, which the store design depends on.

`2026-11-01_design_id3398.md` (2026-11-01) extends boundaries beyond the hosted store: residency boundaries for the native bridge, federation and relays. A boundary in this design applies to the bridge between hosted and native nodes, to federation traffic, and to relays, not only to data at rest. `2026-11-01_investigation_shared_world_residency.md` (2026-11-01) investigates the hardest case: shared-world residency and federation — a world with participants in more than one jurisdiction has a residency question that no single-partition rule answers, and the record investigates the options instead of deciding one.

The hosted edition that consumes these designs is covered in [Design: hosted and serverless editions](hosted-editions.md); the sync machinery that moves data across the boundaries is in [Design: sync, replication and FileOps](sync-fileops.md).

## The #3399 → #3404 chain

The jurisdiction chain is tracked as #3399 → #3400–#3404. Within the chain, #3404 is the fenced jurisdiction migration control plane: the component that migrates data between jurisdictions under the declaration and evidence rules above, with fencing so that a migration in progress cannot be raced by ordinary writes.

The status of #3404: the migration control plane core (`migration_control.rs` in `id-core`) reached `main` on 2026-11-23 via PR #13347. Since that initial landing, both host-CLI and hosted-Worker migration surfaces have shipped: [`crates/id-cli/src/cli/host.rs`](../../crates/id-cli/src/cli/host.rs) exposes `id host jurisdiction`, `id host region`, `id host key`, `id host migrate-out`, `id host import`, `id host abort-migration`, and the 3-phase atomic `id host migrate` subcommands (`run`, `prepare`, `apply`, `commit`, `rollback`; #20627), while `pkgs/id/hosted-worker/src/user-do.ts` implements the 11 `/v1/migration/*` routes (`target`, `fence`, `freeze`, `unfreeze`, `seal`, `snapshot`, `import`, `activate`, `discard`, `rehome-d1`, `event-log/serve-d1`) and `src/worker.ts` exposes the operator-gated `POST /v1/internal/migrations/{start,resume,abort}` routes when `MIGRATION_OPERATOR_TOKEN` is configured. End-to-end operator migration orchestration across all hosted surfaces remains tracked under #22103.

## What exists today

Grounded in the code and configuration surveys, not the design records:

- Boundary configuration ships in the server config: the TOML server config carries a `[residency]` table and `[[boundaries]]` tables, with their forms owned by `crates/id-cli/src/server_config/boundaries.rs` (#8851). The design's declaration side therefore has a shipped configuration surface.
- Boundary cryptography ships as named domains: the boundary evidence domain is `id.boundary.evidence.v1` and the boundary declaration hash domain is `id.boundary.declaration.v1`.
- The hosted Worker enforces jurisdiction at routing: `pkgs/id/hosted-worker` routes each user only through the jurisdiction-restricted Durable Object namespace, objects are named by `binding_id` (32 lowercase hex characters, never an email or provider subject), there is no unrestricted fallback, and every `UserDO` route first checks that the runtime jurisdiction matches the jurisdiction bound immutably by the first routed request. Because local `workerd` does not implement jurisdiction restrictions, local `wrangler.toml` fails closed with 503 `jurisdiction_unavailable` for every fully valid request, by design.
- Declarative production deployment ships via `pkgs/id/hosted-worker/wrangler.deploy.toml` and `.github/workflows/id-hosted-worker-deploy.yml` (#27686), provisioning four SQLite-backed Durable Object bindings (`USERS` / `UserDO`, `TENANT_OPS` / `TenantOpsDO`, `PUBLIC_PLANE` / `PublicPlaneDO`, `BLOB_HOLDERS` / `BlobHolderDO`), `TENANCY_DB` (migrations `0001`–`0005`, `schema_version = 5`), US/EU R2 buckets (`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`), `[vars] REGISTRY_CACHE_TTL_MS = "30000"` (#29625), and production cron triggers (`23 */6 * * *` and `41 * * * *`; #17373), while `BLOBS_FEDRAMP`, `WORLD_BLOBS_FEDRAMP`, and `TENANT_WORKERS` remain omitted due to Cloudflare account entitlements.
- Shipped migration surfaces include `id-core::migration_control`, host CLI commands (`id host jurisdiction`, `id host region`, `id host key`, `id host migrate-out`, `id host import`, `id host abort-migration`, and `id host migrate {run,prepare,apply,commit,rollback}`), `UserDO` `/v1/migration/*` routes, and operator-gated `/v1/internal/migrations/{start,resume,abort}`. The remainder of the residency framework — declarations driving automated enforcement across federation and relays, and the audit-and-appeals interface — remains design, with the records cited in this chapter as its complete statement in the archive.

## Canonical living specifications and CI

- Capability negotiation and wants protocol: [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- Plaza ABI v1 host/guest contract: [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
- Web Wasm ABI v1 contract: [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`)
- Native `x64musl` and `arm64musl` 3-callback stdio platform: [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`)
- Scheduled workflow registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and flat `r3` producer exchange contract [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
- ID CI gates: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`)
