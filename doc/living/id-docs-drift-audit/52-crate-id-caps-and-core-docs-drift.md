# ID Docs Drift Audit -- Slice 52: Crates `id-caps` and `id-core` Module Docs

- **Snapshot commit**: `5fcf846e23eb504d43f5d20c0ae797739c33fb94`
- **Generated (UTC)**: `2026-12-29T06:44:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-caps/Cargo.toml:1-38` (header comment, features, dependencies)
  - `pkgs/id/crates/id-caps/src/lib.rs:1-47` (crate module docs and `## Modules` map)
  - `pkgs/id/crates/id-core/Cargo.toml:1-60` (package description, features, dependencies)
  - `pkgs/id/crates/id-core/src/lib.rs:1-62` (crate module docs and `## Module map`)
- **Claims extracted**: `9`
- **Verdicts**: `4` holds | `5` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `CC-01` | `pkgs/id/crates/id-caps/Cargo.toml:10-12` | `id-caps` depends on `id-core` for `json_unique` only. | `pkgs/id/crates/id-caps/src/` imports 10 `id_core::*` modules (`abuse`, `canonical_cbor`, `freshness`, `graph`, `hash_profile`, `id_shape`, `jini_lease`, `json_unique`, `presentation_policy`, `signed_envelope`); `id-caps/src/lib.rs:11-14` already lists 9 of them. | **drifted** | Update `id-caps/Cargo.toml:10-12` comment to match the full `id-core` leaf primitive set. |
| `CC-02` | `pkgs/id/crates/id-caps/src/lib.rs:11-15` | `id-caps` depends on `id-core` for 9 listed leaf primitives (`abuse`, `canonical_cbor`, `freshness`, `graph`, `id_shape`, `jini_lease`, `json_unique`, `presentation_policy`, `signed_envelope`). | `pkgs/id/crates/id-caps/src/pinned_deps.rs:31` also imports `id_core::hash_profile::ProfileDispatch` (10 `id_core::*` modules in total). | **drifted** | Add `hash_profile` to the `id-core` primitive list in `id-caps/src/lib.rs:11-15`. |
| `CC-03` | `pkgs/id/crates/id-caps/src/lib.rs:17-46` | `## Modules` enumerates the public module surface of `id-caps` (75 modules across 5 groups). | `pkgs/id/crates/id-caps/src/lib.rs:48-128` declares 81 `pub mod` items; 6 exported modules are missing from `## Modules`: `fetch_policy`, `metering_schedule`, `pinned_deps`, `platform_context`, `platform_operand`, and `query_cap_terms`. | **drifted** | Add the 6 missing `pub mod` entries to `## Modules` in `id-caps/src/lib.rs`. |
| `CC-04` | `pkgs/id/crates/id-caps/Cargo.toml:14-38` | `id-caps` has `default = ["sandbox"]`, non-production features `test-provider` and `test-support`, and depends on `id-core` as its only workspace crate. | `pkgs/id/crates/id-caps/Cargo.toml:14-38` matches verbatim; no other `id-*` workspace dependency is declared. | **holds** | None |
| `CC-05` | `pkgs/id/crates/id-core/Cargo.toml:1-60` | `id-core` is the foundation leaf crate with zero `id-*` workspace dependencies. | `pkgs/id/crates/id-core/Cargo.toml` declares zero `id-*` dependencies under `[dependencies]`. | **holds** | None |
| `CC-06` | `pkgs/id/crates/id-core/src/lib.rs:25-61` | `## Module map` enumerates the public module surface of `id-core` (111 modules across 7 groups). | `pkgs/id/crates/id-core/src/lib.rs:63-194` declares 122 `pub mod` items (117 unconditional + 5 gated, plus private `mod unicode` re-exporting `is_format_char`); 11 unconditional `pub mod` items are missing from `## Module map`: `diagnostic_envelope`, `fork_quarantine`, `history_read`, `hlc`, `holder_bloom`, `lease_renewal`, `reader_policy`, `replication_scope`, `schema_lens_graph`, `schema_version_reader`, and `threat_feed_ops`. | **drifted** | Add the 11 missing `pub mod` entries to `## Module map` in `id-core/src/lib.rs`. |
| `CC-07` | `pkgs/id/crates/id-core/src/lib.rs:20-23` | `id-caps` depends on `id-core` for 9 listed leaf primitives (`abuse` through `signed_envelope`). | `pkgs/id/crates/id-caps/src/pinned_deps.rs:31` also imports `id_core::hash_profile::ProfileDispatch` (10 `id_core::*` modules total). | **drifted** | Add `hash_profile` to the `id-caps` dependency list in `id-core/src/lib.rs:20-23`. |
| `CC-08` | `pkgs/id/crates/id-core/src/lib.rs:59-61` | Feature- and test-gated modules are `petname`, `screen_codec`, `world_presentation` (`world-state`), `qr` (`qr`), and `test_forgeries` (`any(test, feature = "test-utils")`). | `pkgs/id/crates/id-core/src/lib.rs:182-194` matches all 5 `#[cfg(...)] pub mod` gates verbatim. | **holds** | None |
| `CC-09` | `pkgs/id/crates/id-core/src/lib.rs:11-12,196-264` | Root exports `Refusal` (5 variants), `KEY_FILE`, `CLIENT_KEY_FILE`, `SERVE_LOCK`, `is_node_id`, and `src/bin/` helpers (`id-atlas-notes`, `id-graph-export`, `id-graph-sign-names`). | `pkgs/id/crates/id-core/src/lib.rs:198-264` and `pkgs/id/crates/id-core/src/bin/` match verbatim. | **holds** | None |
