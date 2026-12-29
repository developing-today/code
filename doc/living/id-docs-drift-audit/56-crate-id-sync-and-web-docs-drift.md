# ID Docs Drift Audit -- Slice 56: Crates `id-sync` and `id-web` Module Docs

- **Snapshot commit**: `bcf01ef50f2a67ee254184ef9a7c91f345189057`
- **Generated (UTC)**: `2026-12-29T07:19:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-sync/Cargo.toml:1-46` (header comment, features, workspace dependencies)
  - `pkgs/id/crates/id-sync/src/lib.rs:1-42` (crate module docs and categorized module map)
  - `pkgs/id/crates/id-web/Cargo.toml:1-46` (header comment, feature hygiene note, workspace dependencies)
  - `pkgs/id/crates/id-web/src/lib.rs:1-63` (crate architecture docs and `# Public Modules`)
- **Claims extracted**: `8`
- **Verdicts**: `5` holds | `3` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `SW-01` | `pkgs/id/crates/id-sync/Cargo.toml:12-14` | Header comment lists workspace dependencies as `id-core`, `id-store`, and `id-events`. | `pkgs/id/crates/id-sync/Cargo.toml:42-45` (and `[dependencies]`) declares 5 workspace `id-*` dependencies: `id-caps`, `id-core`, `id-events`, `id-store`, and `id-wire` (omitting `id-caps` and `id-wire` from the comment). | **drifted** | Update `id-sync/Cargo.toml:12-14` header comment to include `id-caps` and `id-wire`. |
| `SW-02` | `pkgs/id/crates/id-sync/src/lib.rs:3-41` | Crate docs enumerate the exported `id-sync` modules (46 modules listed directly plus `host::SessionHost`). | `pkgs/id/crates/id-sync/src/lib.rs` declares 55 `pub mod` items (plus private `mod checked_json`); 8 exported modules are absent from `src/lib.rs` docs: `bridge`, `journal_gossip_exchange`, `journal_gossip_net`, `namespace_front`, `namespace_refresh`, `old_bytes`, `transfer`, and `transport_negotiation` (`host` is only named via `host::SessionHost`). | **drifted** | Add the 8 missing `pub mod` entries (and explicit `host` entry) to `id-sync/src/lib.rs` docs. |
| `SW-03` | `pkgs/id/crates/id-sync/Cargo.toml:20-25` | `default = []`; opt-in `dht` feature enables mainline DHT dependencies and `world_dht`; `test-utils` feature is declared. | `pkgs/id/crates/id-sync/Cargo.toml:20-25` and `#[cfg(feature = "dht")] pub mod world_dht` in `src/lib.rs` match verbatim. | **holds** | None |
| `SW-04` | `pkgs/id/crates/id-sync/src/lib.rs:10-21` | Friend-envelope and artifact seam (`envelope`, `envelope_net`, `envelope_outbox`, `artifact`, `host::SessionHost`, `artifact::ArtifactSink`) lives here while `MetaClient` composition lives in `id-cli`. | `pkgs/id/crates/id-sync/src/lib.rs` and `pkgs/id/crates/id-cli/src/lib.rs` match. | **holds** | None |
| `SW-05` | `pkgs/id/crates/id-web/Cargo.toml:10-12` | Header comment lists 9 lower workspace crates (`id-core`, `id-caps`, `id-store`, `id-events`, `id-grants`, `id-groups`, `id-sync`, `id-directory`, `id-worlds`). | `pkgs/id/crates/id-web/Cargo.toml:35-45` declares 10 workspace `id-*` dependencies, including `id-render = { path = "../id-render" }` at line 44 (omitted from the comment). | **drifted** | Add `id-render` to the header comment in `id-web/Cargo.toml:10-12`. |
| `SW-06` | `pkgs/id/crates/id-web/Cargo.toml:18-25` | `id-web` has zero production cargo features (`default = []`; dead `sandbox` feature removed per S2 of #14056). | `pkgs/id/crates/id-web/Cargo.toml:24-25` declares only `default = []`. | **holds** | None |
| `SW-07` | `pkgs/id/crates/id-web/src/lib.rs:47-62` | `# Public Modules` enumerates all 14 public modules of `id-web`. | `pkgs/id/crates/id-web/src/lib.rs` declares 14 `pub mod` items (`admission`, `default_home`, `gallery`, `idempotency`, `presentation`, `problem`, `registry`, `remote_access`, `runs`, `sender_constrained`, `sessions`, `world_ws`, `world_ws_profile`, `wss_https`) and 18 private `mod` items; 14/14 match verbatim. | **holds** | None |
| `SW-08` | `pkgs/id/crates/id-web/src/lib.rs:1-45,98-130` | Axum router, SPA templates, ProseMirror collab, and rust-embed assets are exposed via root `pub use` re-exports (`create_router`, `static_handler`, `render_page`, `WebInterface`, `Problem`, `WebSecurity`, `SeitanState`). | `pkgs/id/crates/id-web/src/lib.rs:98-130` matches verbatim. | **holds** | None |
