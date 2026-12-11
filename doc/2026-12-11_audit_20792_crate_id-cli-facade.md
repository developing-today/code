# Behavioural Drift Audit: `id-cli` and Root Facade (`pkgs/id/src/lib.rs`)

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `9516b6a85e28984cdfbb9231431f9ccb57b84031`
- **Crate scope**:
  - `pkgs/id/crates/id-cli/Cargo.toml` and `src/{lib,boundary_gate}.rs`
  - `pkgs/id/src/lib.rs`
- **Summary**: **7 holds**, **1 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-cli` depends only downward on `id-core`, `id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`, `id-worlds`, `id-directory`, and `id-web` under `web`. | `pkgs/id/crates/id-cli/src/lib.rs:9-11` | `pkgs/id/crates/id-cli/Cargo.toml:14-16, 39-41` | `drifted` | **Doc omits** three additional workspace platform crates: `id-cli/Cargo.toml:39-41` also depends on `id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` (enabled by default under `world-state` at `14-16`). |
| 2 | `id-cli::blob_gate` acts as a facade re-exporting `id_groups::blob_gate` verdicts/wiring and `id_worlds::blob_gate` folded-world adapters. | `pkgs/id/crates/id-cli/src/lib.rs:18-20` | `pkgs/id/crates/id-cli/src/lib.rs:21-30` | `holds` | Both `pub use id_groups::blob_gate::{...}` (`22-25`) and `pub use id_worlds::blob_gate::{...}` (`26-29`) are re-exported. |
| 3 | `id-cli` preserves historical root re-exports (`groups::worlds`, `local_events::LocalEvents`, `CLIENT_KEY_FILE`, `KEY_FILE`, `SERVE_LOCK`, `STORE_PATH`, `META_ALPN`). | `pkgs/id/crates/id-cli/src/lib.rs:32-40, 61-63` | `pkgs/id/crates/id-cli/src/lib.rs:33-40, 64-67` | `holds` | All documented re-exports are present at crate root (`33-40, 64-67`). |
| 4 | `id-cli` defaults to `["world-state", "sandbox-exec"]` and feature-gates `web` (`id-web`/`axum`/`redb`), `dht` (`id-sync/dht`), and `ssh` (`id-worlds/ssh`). | `pkgs/id/crates/id-cli/Cargo.toml:8-29` | `pkgs/id/crates/id-cli/Cargo.toml:9-29` | `holds` | Feature definitions match exactly (`9-29`). |
| 5 | `ServerBoundaryGate` delegates evaluation to `id_core::boundary_surfaces::check_surface` and satisfies `id_directory::directory::BoundaryGate`. | `pkgs/id/crates/id-cli/src/boundary_gate.rs:5-10` | `pkgs/id/crates/id-cli/src/boundary_gate.rs:24-27, 44-65` | `holds` | Imports `check_surface` (`25`) and `BoundaryGate` (`27`) and wires `Boundaries`, `EvidenceVerifier`, and `ClaimsFactory` (`44-65`). |
| 6 | Root facade `pkgs/id/src/lib.rs` preserves public `id::` paths while `id-cli` implements `cli`, `commands`, and `repl`. | `pkgs/id/src/lib.rs:6-7, 48-51` | `pkgs/id/crates/id-cli/src/lib.rs:45-46, 55, 69-75` | `holds` | `id-cli` owns `cli`, `commands`, and `repl` and exports their public types/commands. |
| 7 | Metadata tag architecture references `tuple.rs` alongside `tags.rs`. | `pkgs/id/src/lib.rs:35` | `pkgs/id/crates/id-core/src/tuple.rs` | `holds` | `tuple.rs` exists in `id-core` and is re-exported through the workspace. |
| 8 | `distributed-topic-tracker` is pinned to `>=0.3.6, <0.3.7` for compatibility with `iroh-gossip 0.101`. | `pkgs/id/crates/id-cli/Cargo.toml:54-55` | `pkgs/id/crates/id-cli/Cargo.toml:56, 63` | `holds` | Both pins match (`56, 63`). |
| 9 | Every `sign_*` / `Signed*::sign` entry point across the crate family mirrors all decidable receipt rules ("sign only what receipt would accept", #6487/#6488). | `pkgs/id/src/lib.rs:53-75` | All signing entry points across workspace | `unverifiable` | Cross-workspace signing-contract compliance requires exhaustive test-suite verification in CI/integrator environment. |

## Actionable Drift Summary

1. **`id-cli/src/lib.rs:9-11`**: Add `id-platform-gemini`, `id-platform-gopher`, and `id-platform-html` (under `world-state`) to the crate-level member-dependency list so it matches `id-cli/Cargo.toml:14-16, 39-41`.
