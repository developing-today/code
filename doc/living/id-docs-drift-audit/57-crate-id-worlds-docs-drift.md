# ID Docs Drift Audit -- Slice 57: Crate `id-worlds` Module Docs

- **Snapshot commit**: `bcf01ef50f2a67ee254184ef9a7c91f345189057`
- **Generated (UTC)**: `2026-12-29T07:19:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-worlds/Cargo.toml:1-46` (header comment, features, workspace dependencies)
  - `pkgs/id/crates/id-worlds/src/lib.rs:1-134` (crate module docs, contents list, compatibility re-exports)
- **Claims extracted**: `6`
- **Verdicts**: `3` holds | `3` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `WD-01` | `pkgs/id/crates/id-worlds/Cargo.toml:10-11` | Opening header comment lists 6 design-map workspace dependencies (`id-core`, `id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`). | `pkgs/id/crates/id-worlds/Cargo.toml` declares 7 workspace `id-*` dependencies including `id-directory` (noted later at line 26 and accurately listed in `id-worlds/src/lib.rs:4-5`). | **drifted** | Add `id-directory` to the dependency summary at `id-worlds/Cargo.toml:10-11` for consistency with line 26 and `src/lib.rs:4-5`. |
| `WD-02` | `pkgs/id/crates/id-worlds/src/lib.rs:81-127` | `Contents:` provides a single non-redundant catalog of `id-worlds` module groups. | Lines `81-101` and lines `106-127` duplicate 5 entire module-group bullets (`host_snapshots`/`host_drill`/`world_export`/`host_control`/`node_control`, `multi_transport`/`world_line`/`kitty_*`/`world_ssh`, `program_registry*`/`program_gallery*`, `account_charge`/`guest_burn`/`world_memo*`, `attachment_dispatch`/`instance_persistence`/`instance_pool`). | **drifted** | Deduplicate the repeated module-group bullets in `id-worlds/src/lib.rs:81-127`. |
| `WD-03` | `pkgs/id/crates/id-worlds/src/lib.rs:7-128` | `Contents:` enumerates the exported `pub mod` surface of `id-worlds`. | `pkgs/id/crates/id-worlds/src/lib.rs` declares 84 `pub mod` items (plus private `mod session_host`); 3 exported modules are missing from `Contents:`: `compile_credits`, `vm_observability`, and `world_cache_pins` (`groups` is referenced via `groups::worlds`). | **drifted** | Add `compile_credits`, `vm_observability`, and `world_cache_pins` to `id-worlds/src/lib.rs` `Contents:`. |
| `WD-04` | `pkgs/id/crates/id-worlds/src/lib.rs:3-5` | `id-worlds` sits over `id-core`, `id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`, and `id-directory`. | `pkgs/id/crates/id-worlds/Cargo.toml` declares those exact 7 workspace `id-*` dependencies. | **holds** | None |
| `WD-05` | `pkgs/id/crates/id-worlds/src/lib.rs:13-17,85-93,115-127` | Conditional module gates cover `host_control` and `node_control` (`unix`), `sandbox`, `world_dev`, `world_function_host`, `world_function_tick` (`sandbox-exec`), and `world_ssh` (`ssh`). | All 7 `#[cfg(...)] pub mod` declarations in `pkgs/id/crates/id-worlds/src/lib.rs` match their documented gates verbatim. | **holds** | None |
| `WD-06` | `pkgs/id/crates/id-worlds/src/lib.rs:102-105,129-137,232-248` | Re-exports `id-directory` (`directory`, `directory_auth`, `directory_mail`, `directory_view`), `id_core::port`, and facade compatibility aliases (`world_caps`, `world_limits`, `abuse`, `connectivity`, `frames`, `petname`, `world_presentation`, `event_store`, `chain`, `store`) while keeping `session_host` private. | `pkgs/id/crates/id-worlds/src/lib.rs:137,232-248` and private `mod session_host;` match verbatim. | **holds** | None |
