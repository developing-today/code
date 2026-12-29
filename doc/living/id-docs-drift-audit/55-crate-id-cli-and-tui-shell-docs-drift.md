# ID Docs Drift Audit -- Slice 55: Crates `id-cli` and `id-tui-shell` Module Docs

- **Snapshot commit**: `bcf01ef50f2a67ee254184ef9a7c91f345189057`
- **Generated (UTC)**: `2026-12-29T07:19:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-cli/Cargo.toml:1-46` (features and workspace dependencies)
  - `pkgs/id/crates/id-cli/src/lib.rs:1-16` (crate module docs and dependency contract)
  - `pkgs/id/crates/id-tui-shell/Cargo.toml:1-43` (header comment, features, dependencies)
  - `pkgs/id/crates/id-tui-shell/src/lib.rs:1-23` (crate module docs and F13.1 shell capability statement)
- **Claims extracted**: `7`
- **Verdicts**: `7` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `CT-01` | `pkgs/id/crates/id-cli/src/lib.rs:1-7` | Crate docs list all 18 exported `id-cli` modules (`cli`, `commands`, `repl`, `server_config`, plus 14 shared support modules). | `pkgs/id/crates/id-cli/src/lib.rs` exports 18 `pub mod` items (`aliases`, `app_manifest`, `asset_performance`, `boundary_evidence`, `boundary_gate`, `chat_presence`, `cli`, `commands`, `helpers`, `local`, `match_audit`, `meta_client`, `protocol`, `publications`, `publications_runtime`, `repl`, `schema_roc`, `server_config`); 18/18 match verbatim (plus private `peer_announcement`, `fileops_tests`). | **holds** | None |
| `CT-02` | `pkgs/id/crates/id-cli/src/lib.rs:11-15` | `id-cli` depends downward on 8 unconditional member crates (`id-core`, `id-caps`, `id-store`, `id-events`, `id-groups`, `id-sync`, `id-worlds`, `id-directory`), 3 `id-platform-*` crates under `world-state`, and `id-web` under `web`. | `pkgs/id/crates/id-cli/Cargo.toml:10-28,35-46` declares those exact 12 workspace `id-*` dependencies with matching optional feature gates. | **holds** | None |
| `CT-03` | `pkgs/id/crates/id-cli/Cargo.toml:8-29` | Feature matrix provides `default = ["world-state", "sandbox-exec"]`, compatibility aliases `world` and `sandbox`, plus `ssh`, `web`, and `dht`. | `pkgs/id/crates/id-cli/Cargo.toml:8-29` matches verbatim. | **holds** | None |
| `CT-04` | `pkgs/id/crates/id-cli/src/lib.rs:9-11,26-96` | Re-exports compatibility facade symbols (`Cli`, `Command`, `run_repl`, `KEY_FILE`, `STORE_PATH`, `META_ALPN`, `LocalEvents`, `blob_gate`) and ships `id-discover` and `id-replay` binaries. | `pkgs/id/crates/id-cli/src/lib.rs:26-96` and `pkgs/id/crates/id-cli/src/bin/{id-discover,id-replay}.rs` match verbatim. | **holds** | None |
| `CT-05` | `pkgs/id/crates/id-tui-shell/src/lib.rs:18-22` | Exports 10 unconditional modules (`frames`, `session`, `form`, `present`, `default_view`, `render`, `keys`, `term`, `release`, `app`) plus `world_mux` behind `world-mux`. | `pkgs/id/crates/id-tui-shell/src/lib.rs` declares all 11 `pub mod` items with `#[cfg(feature = "world-mux")] pub mod world_mux`; 11/11 match verbatim. | **holds** | None |
| `CT-06` | `pkgs/id/crates/id-tui-shell/Cargo.toml:17-42` | `default = ["world-mux"]` gates optional `anyhow`, `id-caps`, `id-core`, `id-worlds`, `iroh-blobs`, and `tokio`, alongside `id` facade (`world` feature) and `ratatui` 0.30.2 (`std`, `crossterm`). | `pkgs/id/crates/id-tui-shell/Cargo.toml:17-42` matches verbatim. | **holds** | None |
| `CT-07` | `pkgs/id/crates/id-tui-shell/Cargo.toml:9-15`; `src/lib.rs:11-18` | Records `CAPABILITY_STATEMENT_JSON` (`capability-statement.json`) pinned by `tests/capability_statement.rs` against the F13.1 shell contract. | `pkgs/id/crates/id-tui-shell/src/lib.rs:11-18` and crate root `capability-statement.json` contract references are consistent. | **holds** | None |
