# `cargo-hack`, `cargo-minimal-versions` (`0.1.40`), and `cargo-machete`: Feature-Powerset, MSRV/Minimal-Versions, and Unused-Dependency Hygiene for `developing-today/code` (2026)

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`lane3-b075`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `Fleet`, `Launchpad`, `Super`, Roc/Rust workspaces, Nix CI
- **Related catalog notes**:
  - [Rust 1.100.1 Cargo Publish Age, Unused Deps, and C-Variadics for `id` and `Fleet` (Starter)](./starter-rust-1100-1-cargo-publish-age-unused-deps-and-c-variadics-for-id-and-fleet-2026.md)
  - [Rust `musl` Static Linking, `mimalloc` Allocator, and `cargo-auditable` Supply-Chain Builds (2026)](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
  - [`wild` Linker & `libwild` (2025–2026): Rust Linker Default, Wasm Linker, Plugin LTO, and vs. `mold`/`lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [`rustc` 2026 Compiler Speedups: 64B AST Nodes, `rustc_codegen_gcc`, Cross-LTO, and Cranelift Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [Rust `bindgen` 0.71–0.73.2 & `cbindgen` 0.28–0.29.3 (2025–2026): Rust 2024, C23 ABI, and DLL FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [`wit-bindgen` 0.51–0.64: WASI Preview 3 Async Rust, Zig, and Kotlin Component Bindings (2026)](./wit-bindgen-051-to-064-wasip3-async-rust-zig-and-kotlin-component-bindings-2026.md)

## Executive Summary

Multi-crate Rust workspaces with optional feature flags (`wasm`, `android`, `ffi`, `tokio`, `metrics`, `no_std`) silently accumulate three recurring failure modes that standard `cargo check --workspace --all-features` cannot catch:

1. **Feature-combination compile breaks** (missing `#[cfg(feature = "...")]` imports, non-additive features, or broken `--no-default-features` builds), addressed by **[`taiki-e/cargo-hack`](https://github.com/taiki-e/cargo-hack)** (`--feature-powerset`, `--each-feature`, `--no-dev-deps`).
2. **Stale lower-bound `Cargo.toml` version specs** where a crate declares `dep = "1.0"` while using an API added in `1.12`, addressed by **[`taiki-e/cargo-minimal-versions`](https://github.com/taiki-e/cargo-minimal-versions)** (`v0.1.40`, Rust 2024 edition, MSRV 1.85, `Apache-2.0 OR MIT`) wrapping nightly `-Z minimal-versions` and `--direct` (`-Z direct-minimal-versions`) together with `cargo-hack`.
3. **Dead/unused `Cargo.toml` dependencies** that bloat compile times, lockfiles, and Nix vendor hashes, addressed quickly in CI by **[`bnjbvr/cargo-machete`](https://github.com/bnjbvr/cargo-machete)** (heuristic source scanner running without full compilation, complementing compiler-backed unused-dependency checks).

## 1. Tool-by-Tool Architecture, Trade-Offs & Verified Failure Modes

| Tool | Primary Job | Speed & Requirements | Key Failure Modes & Guardrails |
| --- | --- | --- | --- |
| **[`cargo-hack`](https://github.com/taiki-e/cargo-hack)** (`taiki-e`, `Apache-2.0 OR MIT`) | Tests feature subsets (`--feature-powerset`, `--each-feature`, `--no-dev-deps`) and MSRV/version ranges across workspace crates. | Stable `rustc` (MSRV 1.85 to build); build time scales with feature powerset size (bound with `--depth` / `--group-features` / `--skip`). | Combinatorial explosion on crates with 8+ features unless pruned with `--depth 2` or `--group-features`. Modifies `Cargo.toml` temporarily when `--no-dev-deps` is used. |
| **[`cargo-minimal-versions`](https://github.com/taiki-e/cargo-minimal-versions)** (`v0.1.40`, `taiki-e`, `Apache-2.0 OR MIT`) | Automates the multi-step workflow required to run nightly `cargo update -Z minimal-versions` (or `--direct` for `-Z direct-minimal-versions`) followed by `cargo hack check` without `dev-dependencies` inflating version floors ([`Cargo.toml`](https://github.com/taiki-e/cargo-minimal-versions/blob/main/Cargo.toml)). | Requires **both** a nightly toolchain (for `-Z`) and `cargo-hack`, though it can invoke older `rustc` toolchains (e.g., `cargo +1.59 minimal-versions check`). | **Mutates `Cargo.toml` and `Cargo.lock` in place and restores them on exit** — never edit files concurrently or run on a dirty working tree. Use `--ignore-private` to skip `publish = false` workspace binaries; use `--direct` when transitive deps break full `-Z minimal-versions`. |
| **[`cargo-machete`](https://github.com/bnjbvr/cargo-machete)** (`bnjbvr`, MIT/Apache-2.0) | Fast heuristic scan of `Cargo.toml` + `.rs` files for unused dependencies without invoking `rustc`. Exit codes: `0` (clean), `1` (unused found), `2` (error). | Sub-second even on large workspaces; no nightly compiler needed (unlike `cargo-udeps`). | **Imprecise by design**: triggers false positives for `build.rs`-generated code (e.g., `prost`), crates whose import name differs from their package name (e.g., `rustls-webpki` -> `webpki`), and `[build-dependencies]` used only in `mod`-loaded build submodules. Fix via `[workspace.metadata.cargo-machete]` `ignored` and `renamed` tables; note `--with-metadata` calls `cargo metadata --all-features` and **may modify `Cargo.lock`**. |

## 2. Why Raw `-Z minimal-versions` Fails Without `cargo-minimal-versions`

As [`taiki-e/cargo-minimal-versions`](https://github.com/taiki-e/cargo-minimal-versions) documents, running `cargo check -Z minimal-versions` directly is a common CI pitfall:

- `cargo check -Z minimal-versions` does not resolve minimal versions on its own unless split into `cargo update -Z minimal-versions` followed by `cargo check`.
- `[dev-dependencies]` silently raise resolved dependency floors across the workspace unless stripped prior to `cargo update`.
- In ecosystems where transitive crates fail strict `-Z minimal-versions`, **`--direct` (`-Z direct-minimal-versions`)** checks only the workspace's direct dependency lower bounds — trading transitive coverage for practical CI pass rates.

## 3. Concrete CI & Nix Integration for `developing-today/code`

1. **Gate PRs with `cargo machete --skip-targets` (no `--with-metadata` in read-only Nix checks)**: Configure `[workspace.metadata.cargo-machete.renamed]` (e.g., `rustls-webpki = "webpki"`) and `ignored` for proc-macro/codegen crates so PR CI catches dead dependencies in <1 second without mutating `Cargo.lock`. Use `--skip` / `--skip-patterns` to prune fixture crates under `tests/` or `examples/`.
2. **Run bounded `cargo hack check --feature-powerset --depth 2 --no-dev-deps`**: Enforce feature-flag hygiene on `pkgs/id`, `Fleet`, and Wasm/Android-targeted crates so `--no-default-features` and individual feature flags stay green without combinatorial CI blowups.
3. **Scope `cargo minimal-versions check --workspace --ignore-private --direct` to publishable crates**: Run on a dedicated nightly CI job (outside read-only Nix sandboxes, since it mutates and restores `Cargo.toml`/`Cargo.lock`) strictly for reusable library crates rather than `publish = false` applications.

## References

1. [`taiki-e/cargo-hack` — Feature Powerset & CI Subcommand](https://github.com/taiki-e/cargo-hack)
2. [`taiki-e/cargo-minimal-versions` — Proper `-Z minimal-versions` / `-Z direct-minimal-versions` Workflow](https://github.com/taiki-e/cargo-minimal-versions)
3. [`taiki-e/cargo-minimal-versions/Cargo.toml` — Version `0.1.40`, Edition 2024, MSRV 1.85](https://github.com/taiki-e/cargo-minimal-versions/blob/main/Cargo.toml)
4. [`bnjbvr/cargo-machete` — Fast Unused-Dependency Detection, Exit Codes, `ignored`/`renamed` Metadata, and `--with-metadata` Caveats](https://github.com/bnjbvr/cargo-machete)
5. [`bnjbvr/cargo-machete` Discussion #190 — GitHub Actions Version Pinning (`v0.8.0`)](https://github.com/bnjbvr/cargo-machete/discussions/190)
