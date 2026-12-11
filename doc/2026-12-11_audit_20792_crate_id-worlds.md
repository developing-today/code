# Behavioural Drift Audit: `id-worlds`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `4c1979d68f908db00e1e55ae05c36d4fea9fe5a8`
- **Crate scope**: `pkgs/id/crates/id-worlds/src/{lib,release_manifest,release_preflight,capture_bridge}.rs`
- **Summary**: **8 holds**, **0 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-worlds` re-exports `id_core::port` for the `world-store` port contract. | `pkgs/id/crates/id-worlds/src/lib.rs:86-87` | `pkgs/id/crates/id-worlds/src/lib.rs:88` | `holds` | `pub use id_core::port;` is present at crate root (`88`). |
| 2 | `JournalFormatWindow::current()` derives `min_read`/`new_journal_version` from `JOURNAL_VERSION` and `max_read`/`max_write` from `MAX_JOURNAL_VERSION` rather than restating independent numbers. | `pkgs/id/crates/id-worlds/src/release_manifest.rs:16-21, 58-60` | `pkgs/id/crates/id-worlds/src/release_manifest.rs:35, 62-69` | `holds` | Imports `JOURNAL_VERSION` and `MAX_JOURNAL_VERSION` (`35`) and assigns all four fields directly from them (`63-68`). |
| 3 | Out-of-window journal header versions refuse loudly via `check` / `check_journal_version` returning `JournalOutsideWindow` with no silent rollback or migration. | `pkgs/id/crates/id-worlds/src/release_manifest.rs:23-31, 77-84, 121-130` | `pkgs/id/crates/id-worlds/src/release_manifest.rs:73-75, 85-94, 131-133` | `holds` | `contains()` checks `version >= min_read && version <= max_read` (`74`); `check()` and `check_journal_version()` return `Err(JournalOutsideWindow { version, window })` otherwise (`85-94, 131-133`). |
| 4 | `verify_active_release` refuses any module without recorded provenance, not from a bundle, lacking `TrustBasis::SignatureVerified`, or missing a signed release manifest/proof. | `pkgs/id/crates/id-worlds/src/release_preflight.rs:10-23, 53-59` | `pkgs/id/crates/id-worlds/src/release_preflight.rs:60-87` | `holds` | All five refusal paths return `Err(UnverifiedRelease(...))` (`65-87`). |
| 5 | `verify_active_release` runs `BundleRecord::verify()`, requires a capability release declaration, checks module-hash consistency across manifest/program/declaration and author/publisher consistency, and returns `VerifiedRelease` with `release_manifest_identity(manifest)`. | `pkgs/id/crates/id-worlds/src/release_preflight.rs:12-19` | `pkgs/id/crates/id-worlds/src/release_preflight.rs:88-119` | `holds` | Calls `record.verify()` (`93-95`), enforces `capability_release` (`96-98`), checks all three hash equalities (`99-106`) and author/publisher equalities (`107-113`), and computes `release_manifest_identity(manifest)` (`116`). |
| 6 | `capture_bridge` defines `CAPTURE_SEGMENT_SCHEMA = "id.capture.segment/v1"` and binds compressed `BlobObjectV1` segments to signed `JournalEntry` commits. | `pkgs/id/crates/id-worlds/src/capture_bridge.rs:8-21, 54` | `pkgs/id/crates/id-worlds/src/capture_bridge.rs:36-55` | `holds` | `CAPTURE_SEGMENT_SCHEMA` (`55`) and imports (`ZlibEncoder`/`ZlibDecoder`, `BlobObjectV1`, `JournalEntry`, `SigningKey`) match the documented design. |
| 7 | `blob_gate` and `groups` (seam 6 groups→worlds bridge) live in `id-worlds` above `id-groups`. | `pkgs/id/crates/id-worlds/src/lib.rs:64-70` | `pkgs/id/crates/id-worlds/src/lib.rs:92, 102` | `holds` | Both `pub mod blob_gate;` (`92`) and `pub mod groups;` (`102`) are exported by `id-worlds`. |
| 8 | `host_control` is gated to Unix targets. | `pkgs/id/crates/id-worlds/src/lib.rs:105` | `pkgs/id/crates/id-worlds/src/lib.rs:105-106` | `holds` | `#[cfg(unix)] pub mod host_control;` (`105-106`). |
| 9 | `sandbox-exec` wasmtime guest runner fuel budgets preserve determinism across the crate split canary. | `pkgs/id/crates/id-worlds/src/lib.rs:13-15` | Runtime wasmtime canary tests (outside static doc audit) | `unverifiable` | Requires runtime `cargo test --features sandbox-exec` execution in CI/integrator environment. |

## Follow-Up Findings

No behavioural drift was found in the audited `id-worlds` modules (`lib`, `release_manifest`, `release_preflight`, `capture_bridge`). All 8 statically checkable claims match the implementation at `4c1979d68f90`.
