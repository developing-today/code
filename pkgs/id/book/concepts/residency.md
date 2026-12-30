# Residency, jurisdiction and boundaries

Residency answers a question the rest of ID mostly ignores: where is this data allowed to be? A native node keeps its stores on its own disk, under its operator's control. A hosted user, a relay, or a federated peer may be in a different legal jurisdiction, and some data — a hosted user's store, a world's blobs, a bridge peer's copy of the event log — must stay inside a named jurisdiction or not move at all. This chapter describes the residency model as it ships, the boundary machinery around it, and the current status of the fenced jurisdiction migration control plane.

## The model

The residency vocabulary lives in `id-core`: the modules `residency`, `residency_inventory`, `migration_control`, `boundary`, `boundary_surfaces`, `sanctions` and `sanctions_store`. The facade re-exports `residency` at `id::residency` and `migration_control` at `id::migration_control`. Routing and synchronisation for residency live one layer up, in `id-events`, as `residency_routes` and `residency_sync`.

On the operator side, residency is declared in the `id serve` server configuration. The server-config TOML has two optional tables owned by `crates/id-cli/src/server_config/boundaries.rs` (#8851): a `[residency]` table and a list of `[[boundaries]]` tables. Both tables are optional; a server config with neither is valid, as is an entirely empty server-config file. Both tables enforce `#[serde(deny_unknown_fields)]`: `[residency]` accepts `trust_roots` (64-hex issuer keys), optional `required` plane names, and `[[residency.planes]]` rows (`plane`, `jurisdictions`, `resources`, `evidence_sources`), while each `[[boundaries]]` entry declares `capability`, `scope` (`{ kind, id }` for `server`, `world`, or `account`), `subject_class`, `evidence_req` (`minimum_assurance`, `accepted_sources`), `enforcement`, `failure`, `enabled`, `version`, `declared_by`, and `declared_at`. See [Configuration and environment](../reference/configuration.md) for the full server-config reference.

Two signed domains name the boundary artefacts. A boundary evidence record is produced under the domain `id.boundary.evidence.v1`. A boundary declaration is hashed under the domain `id.boundary.declaration.v1`. Declarations state the rule; evidence is what an enforcement point checks. The design behind the shipped inputs — declaration residence, evidence sources and the verifier — is the #8851 record, and the fuller framework of declarations, evidence and enforcement is design work described below.

In `id-cli`, two modules work the boundary at runtime: `boundary_evidence` and `boundary_gate`. In `id-directory`, the `BoundaryGate` trait is the seam the directory consults. The names state the split: evidence is gathered and checked as data; the gate is the point that admits or refuses.

## Jurisdiction fences in the hosted edition

The one place jurisdiction is enforced end to end today is the hosted worker, and it fails closed. The front door authenticates the presented bearer credential server-side against `FRONT_DOOR_CALLERS` (`authenticateFrontDoor` in `pkgs/id/hosted-worker/src/worker.ts`, #15479) and verifies an active binding and account in `TENANCY_DB`. Client-supplied `X-Binding-Id`, `X-Jurisdiction`, `X-Iroh-Id`, and internal `x-hosted-*` headers grant nothing on their own and are stripped before the door re-sets `x-hosted-binding-id`, `x-hosted-jurisdiction`, `x-hosted-routed: restricted`, and (when present on the resolved caller record) `x-hosted-iroh-id` from the resolved caller record. Requests reach the per-user Durable Object only through the jurisdiction-restricted namespace; `pkgs/id/hosted-worker/src/routing.ts` is the only module that touches the raw `USERS` namespace, and there is no unrestricted fallback.

Inside the Durable Object, every route runs a common guard before it does any work: the routing context must be present, the runtime jurisdiction must match, and the persisted (binding_id, jurisdiction) pair — bound immutably by the first routed request — must match. The object's own state route, `GET /v1/state`, reports binding_id, jurisdiction, schema version and object name, so the fence is inspectable.

Local development shows the fence at its strictest. Local workerd does not implement jurisdiction restrictions, so the worker returns 503 with the error `jurisdiction_unavailable` for every fully valid request when run locally, by design. That behaviour is the subject of [The hosted edition](hosted.md); the point here is that the failure is closed, not open: when jurisdiction cannot be established, nothing is served.

## The migration control plane: status

Moving a hosted store from one jurisdiction to another is the job of the migration control plane in the issue chain #3399 → #3400–#3404. Its status must be stated plainly:

**The #3404 migration control plane core, host CLI verbs, and hosted-Worker migration routes have landed; end-to-end operator orchestration across all hosted surfaces remains open (#22103, IDEA-0050).** The `migration_control` slice in `crates/id-core/src/migration_control.rs` landed on `main` on 2026-11-23 (PR #13347), alongside the host library slices (`src/hosted_migration.rs`, `src/hosted_freeze.rs`, and `src/hosted_transfer.rs`). Since that initial landing, both host-CLI and hosted-Worker migration surfaces have shipped: `crates/id-cli/src/cli/host.rs` exposes `id host jurisdiction`, `id host region`, `id host migrate-out`, `id host abort-migration`, `id host import` (#20627), and the structured `id host migrate` subcommands (`run`, `prepare`, `apply`, `commit`, `rollback`) for signed host-to-host world handoff (no `id` CLI command yet drives the hosted-worker `/v1/internal/migrations/*` API directly), while `pkgs/id/hosted-worker/src/user-do.ts` implements the 11 `/v1/migration/*` routes (`target`, `import`, `rehome-d1`, `event-log/serve-d1`, `fence`, `freeze`, `unfreeze`, `snapshot`, `activate`, `discard`, `seal`) and `pkgs/id/hosted-worker/src/worker.ts` exposes the operator-gated `/v1/internal/migrations/*` routes when `MIGRATION_OPERATOR_TOKEN` is configured (failing closed with `503 migration_operator_disabled` when unset).

The forward design — how a fenced migration is proposed, evidenced, approved and executed without ever holding a user's store in two jurisdictions or in none — is carried by [Design: residency, jurisdiction and boundaries](../design/residency-jurisdiction.md). Ordinary data-plane requests still treat a UserDO's `(binding_id, jurisdiction)` pair as immutable after first routed request; only the migration coordinator principal can drive the `/v1/migration/*` transition routes, and full end-to-end operator migration orchestration across all hosted surfaces remains tracked under #22103.

## Boundaries beyond jurisdiction

Not every boundary is a jurisdiction fence. The surveys record boundary machinery in three other places, and a reader should not merge them:

- The sanctions boundary: `id-core` carries `sanctions` and `sanctions_store`, and the design record for the sanctions boundary data model is #5878. The federation layer carries key suspension records in `crates/id-sync/src/federation/slices/b02_key_revocation.rs` — operator maintenance suspension, bounded or indefinite. Suspension is a boundary on keys, not on places.
- The provider declaration lifecycle: a provider declaration moves `Filed → Admitted → Live → Suspended / Superseded / Stale → Tombstoned`. Suspension there is registry state; the provider's contents are unchanged. That lifecycle is covered in [Currency, tokens and metering](currency.md) where the registry family is discussed, because the same declaration machinery serves the program gallery.
- The payload boundary: a decision record (#5908) sets the procedure for decomposing a payload versus attaching it. That is a boundary on representation, not on residency.

## What the design records add

The design archive holds 11 records for this theme — the smallest concept theme in the book, kept as its own chapter because it has its own blocker chain (#3399 → #3400–#3404). They include the Durable Object jurisdiction pinning investigation, the jurisdiction-aware per-user hosted store designs (#2283 and the loose record `2026-11-01_jurisdiction_aware_user_store_design.md`), jurisdiction-partitioned hosted worlds and world blobs (#3397), residency boundaries for the native bridge, federation and relays (#3398), the shared-world residency investigation, the residency and boundaries framework (#5683), the residency evidence model (#5876), the sanctions boundary (#5878), boundary audit and appeals, and the boundary enforcement inputs record (#8851) behind the shipped server-config tables.

Where any of those records describes behaviour beyond the shipped fence, the hosted guard and the server-config tables named above, it is design, not current behaviour, and the design chapter says so record by record.

## Living specifications and CI contract

- Boundary capability enforcement and guest host contracts follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and the [Roc world Host ABI](../../examples/roc-world/ABI.md).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`).
