# Behavioural Drift Audit: `id-caps` and `id-events`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `4c1979d68f908db00e1e55ae05c36d4fea9fe5a8`
- **Crate scope**:
  - `pkgs/id/crates/id-caps/Cargo.toml` and `src/{lib,http_fetch_url,world_scopes,abuse_terms,mcp_gateway,query_cap}.rs`
  - `pkgs/id/crates/id-events/src/{lib,graph_admission,pull_policy,world_access}.rs`
- **Summary**: **7 holds**, **2 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-caps` depends on `id-core` for `id_core::json_unique` only. | `pkgs/id/crates/id-caps/src/lib.rs:11`, `Cargo.toml:10-11` | `pkgs/id/crates/id-caps/src/{abuse_terms,mcp_gateway,query_cap}.rs` | `drifted` | **Doc says** `id-caps` depends on `id-core` for `id_core::json_unique` only; **code** imports 30+ items across `id_core::abuse` (`abuse_terms.rs:23`), `id_core::graph::{navigation,navigation_wire,cursor,query,term}` (`mcp_gateway.rs:42-43`, `query_cap.rs:46-47, 543-544`), `id_core::id_shape` (`query_cap.rs:545`), and `id_core::signed_envelope` (`query_cap.rs:50, 546`). |
| 2 | Group policy/enforcement "follows in step 4 (`id-groups`) and will depend on this crate", and `WorldAccess` implementations stay in "the facade's `blob_gate::FoldedWorlds` until step 4". | `pkgs/id/crates/id-events/src/lib.rs:9-11`, `world_access.rs:6-8` | `pkgs/id/crates/id-groups/`, `pkgs/id/crates/id-worlds/src/blob_gate.rs` | `drifted` | **Doc uses** pre-split future tense ("follows in step 4", "until step 4", "the facade's `blob_gate::FoldedWorlds`"); **code** has already landed both step 4 (`id-groups`) and step 5 (`id-worlds`, where `blob_gate::FoldedWorlds` now lives). |
| 3 | `http_fetch_url` caps declared sources at `MAX_HTTP_FETCH_SOURCES = 64` and `validate_http_fetch_entry` refuses schemes, paths, credentials, whitespace, wildcards, and invalid ports without misparsing bare IPv6. | `pkgs/id/crates/id-caps/src/http_fetch_url.rs:12-16, 40-44` | `pkgs/id/crates/id-caps/src/http_fetch_url.rs:16, 49-84` | `holds` | `MAX_HTTP_FETCH_SOURCES = 64` (`16`); `validate_http_fetch_entry` enforces all length/character/wildcard/port checks (`50-79`). |
| 4 | `HttpFetchSource` forbids unknown fields and holds `entry` plus optional `capture_lifetime_ms`. | `pkgs/id/crates/id-caps/src/http_fetch_url.rs:18-38` | `pkgs/id/crates/id-caps/src/http_fetch_url.rs:28-38` | `holds` | `#[serde(deny_unknown_fields)]` (`29`) and the two documented fields match (`33, 37`). |
| 5 | `WorldScopes::ALL` excludes `BUILDER` and `MODERATOR`, `all_recognized()` includes both for chain intersection, and `from_role` maps `spectator`/`observer`/`player`/`guest`. | `pkgs/id/crates/id-caps/src/world_scopes.rs:43-62, 76-83` | `pkgs/id/crates/id-caps/src/world_scopes.rs:44-62, 85-90` | `holds` | `ALL` omits `BUILDER`/`MODERATOR` (`48`), `ALL_BITS`/`all_recognized()` includes them (`52, 60-62`), and `from_role` matches (`85-90`). |
| 6 | `AppendAdmission` checks signature, idempotency conflict, closed mode, and auto-accepts only `Open` + eligible; `approve` rechecks `policy.revoked` and `eligible` before moving `pending` to `accepted`. | `pkgs/id/crates/id-events/src/graph_admission.rs:3-5, 30, 62, 97` | `pkgs/id/crates/id-events/src/graph_admission.rs:63-115, 130-142` | `holds` | Every guard in `submit` (`68-94`) and `approve` (`99-114`) matches the documented state machine without mutating `accepted` on error. |
| 7 | `PullPolicy` defaults to `Open` (admitting without reading `WorldAccess`), while `Members` queries `access.is_current_member` on every call. | `pkgs/id/crates/id-events/src/pull_policy.rs:6-12, 39-49` | `pkgs/id/crates/id-events/src/pull_policy.rs:41-55` | `holds` | `#[default] Open` (`41-42`) returns `true` (`52`); `Members` delegates to `access.is_current_member(world, peer)` (`53`). |
| 8 | `PullGate::admits` denies on `BlockLookup::Blocked` (peer or world topic tag) and fails open with a `tracing::warn!` on `BlockLookup::Indeterminate`. | `pkgs/id/crates/id-events/src/pull_policy.rs:14-19, 142-151` | `pkgs/id/crates/id-events/src/pull_policy.rs:153-165` | `holds` | Both `peer_lookup` and `topic_tag_lookup` return `false` on `Blocked` (`159`) and log `tracing::warn!` on `Indeterminate` (`160-165`). |
| 9 | `id-events` re-exports `id_core::port` for the `event-log` port contract. | `pkgs/id/crates/id-events/src/lib.rs:23-24` | `pkgs/id/crates/id-events/src/lib.rs:25` | `holds` | `pub use id_core::port;` is present at crate root (`25`). |
| 10 | `test-provider` exit proof (`pkgs/id/tests/provider_registry_exit_proof.rs`) and `proptest` quota-ledger properties pass. | `pkgs/id/crates/id-caps/Cargo.toml:17-20, 33-34` | Runtime tests (outside static doc audit) | `unverifiable` | Requires runtime `cargo test` execution in integrator/CI environment. |

## Actionable Drift Summary

1. **`id-caps/src/lib.rs:11` & `id-caps/Cargo.toml:10-11`**: Remove the outdated "for `id_core::json_unique` only" restriction and describe the actual `id-core` modules `id-caps` depends on (`json_unique`, `abuse`, `graph`, `id_shape`, `signed_envelope`).
2. **`id-events/src/lib.rs:9-11` & `id-events/src/world_access.rs:6-8`**: Update the pre-split future-tense comments ("follows in step 4", "until step 4", "the facade's `blob_gate::FoldedWorlds`") to reflect that `id-groups` and `id-worlds::blob_gate::FoldedWorlds` have already landed.
