# rustc Unstable Compiler Flags: `-Z print-codegen-stats` and `-Z print-codegen-stats-json`

- **Batch**: `21513-b584` (`Track I`, cells `I772-I774`)
- **Primary References**:
  - Rust Unstable Book (`print_codegen_stats_json`): `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/print-codegen-stats-json.html`
  - `rustc_session::options::UnstableOptions`: `https://doc.rust-lang.org/stable/nightly-rustc/rustc_session/options/struct.UnstableOptions.html`
  - `rustc_session` `options.rs` source: `https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html`
  - `rustc_session` `session.rs` source: `https://github.com/rust-lang/rust/blob/master/compiler/rustc_session/src/session.rs`

## Scope and Purpose

The nightly `rustc` unstable options `-Z print-codegen-stats` and `-Z print-codegen-stats-json` expose internal code-generation statistics from the compiler's codegen pipeline. Both flags are documented in the Rust Unstable Book as internal compiler flags with no public tracking issue, indicating they are designed for compiler performance diagnostics, backend telemetry, and regression investigation rather than stable user-facing contracts.

## Option Definitions and CLI Semantics

In `compiler/rustc_session/src/options.rs`, both flags are declared on `rustc_session::options::UnstableOptions` and surfaced through `rustc_session::Session` and `rustc_session::config::dbopts`:

| Flag                          | `UnstableOptions` Field    | Rust Type        | Default        | Incremental Tracking |
| ----------------------------- | -------------------------- | ---------------- | -------------- | -------------------- |
| `-Z print-codegen-stats`      | `print_codegen_stats`      | `bool`           | `false` (`no`) | `[UNTRACKED]`        |
| `-Z print-codegen-stats-json` | `print_codegen_stats_json` | `Option<String>` | `None`         | `[UNTRACKED]`        |

Key behavioral properties grounded in `rustc_session`:

1. **Boolean Toggle (`-Z print-codegen-stats=val`)**: Parsed via `parse_bool` (defaults to `no`/`false`). When enabled, `rustc` prints human-readable codegen statistics collected during code generation.
2. **Structured JSON Output (`-Z print-codegen-stats-json=<path>`)**: Takes an `Option<String>` argument specifying where to emit codegen statistics in JSON format for automated benchmarking or CI trend pipelines.
3. **Incremental Cache Isolation (`[UNTRACKED]`)**: Marking `print_codegen_stats` as `[UNTRACKED]` in `rustc_session::options` ensures that toggling diagnostic statistics printing does not perturb crate-hash or incremental-compilation dependency fingerprints, allowing developers to inspect codegen telemetry without forcing full cache invalidation.

## Relationship to Adjacent Codegen Diagnostics

Within the `rustc` unstable `-Z` flag surface, `-Z print-codegen-stats` and `-Z print-codegen-stats-json` complement other monomorphization and backend inspection tools:

- `-Z print-mono-items`: Lists individual monomorphized items and their codegen-unit (CGU) partitioning.
- `-Z dump-mono-stats` and `-Z dump-mono-stats-format`: Aggregates monomorphized items by definition with size estimates in `markdown` or `json` format.
- `-Z print-llvm-passes`: Emits the sequence of LLVM optimization passes executed by the backend.
- `-Z print-codegen-stats` / `-Z print-codegen-stats-json`: Summarizes aggregate codegen statistics from the codegen backend in plain text or machine-readable JSON.

## Operational Caveats for Spec-Gen and Build Tooling

- **No Stability Guarantee**: Because neither flag has a stabilization tracking issue, output schemas, metric names, and flag syntax may change across nightly toolchains.
- **Nightly-Only Invocation**: Requires a nightly `rustc` toolchain (`RUSTFLAGS="-Z print-codegen-stats"` or `cargo +nightly rustc -- -Z print-codegen-stats`).
- **Diagnostic-Only Role**: Tooling that parses JSON output from `-Z print-codegen-stats-json` should treat unknown or missing fields defensively and pin compiler versions when comparing longitudinal metrics.
