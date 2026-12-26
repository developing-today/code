# `ipetkov/crane` (`v0.21`–`v0.24.0`, 2025–Aug 2026): Incremental Nix Rust Builds, `buildDepsOnly` + `use-zstd`, `mkCrossToolchainEnv`, and `cargo-hakari` / R2 Binary Cache Hygiene for `developing-today/code`

- **Catalog lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Captured**: 2026-12-26
- **Upstream project**: [`ipetkov/crane`](https://github.com/ipetkov/crane) (documentation: [crane.dev](https://crane.dev/API.html))
- **Tracked releases**: `v0.21.1` (2025-09-24), `v0.21.2` (2025-11-07), `v0.21.3` (2025-12-04), `v0.22.0` (2025-12-26), `v0.23.2` (2026-03-23), `v0.23.3` (2026-04-16), `v0.23.4` (2026-05-17), `v0.24.0` (2026-08-21)
- **Relevance to `developing-today/code`**: Direct build-system and CI-caching foundation for Rust workspaces (`id`, `fleet`, `launchpad`, `super`) paired with [Nix/Lix + Cloudflare R2 binary caches](./nix-lix-and-cloudflare-r2-binary-cache-2026.md), [`cargo-hakari` + `cargo-llvm-cov`](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md), and [`cargo-nextest`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)

## Executive Summary

`ipetkov/crane` is the leading composable Nix library for building Cargo projects with **incremental, Nix-store-cached dependency artifacts**—eliminating the full-dependency rebuild penalty of `nixpkgs`'s `rustPlatform.buildRustPackage` whenever a single workspace `.rs` file changes ([crane.dev/CHANGELOG.html](https://crane.dev/CHANGELOG.html); [GitHub Releases](https://github.com/ipetkov/crane/releases)).

Across `v0.21` through `v0.24.0` (September 2025–August 2026), `crane` underwent major architectural tightening that directly affects `developing-today/code`'s Nix + Cloudflare R2 binary cache workflow:

1. **Minimum toolchain floor & `x86_64-darwin` drop (`v0.24.0`, 2026-08-21)**: Dropped compatibility for Nix `< 2.31.2`, dropped `nixpkgs-25.11`, and dropped `x86_64-darwin` flake entries in lockstep with `nixpkgs` ([crane.dev/CHANGELOG.html](https://crane.dev/CHANGELOG.html)).
2. **Smaller non-Rust closures & leaner binary outputs (`v0.23.4` + `v0.21`–`v0.24`)**: `writeTOML` now defaults to `writeTOMLViaCraneUtils` instead of `remarshal` (flattening dependency chains), while `buildPackage` automatically enables `removeReferencesToRustToolchainHook` so installed binaries do not retain runtime Nix store references to `rustc`/`cargo` ([crane.dev/CHANGELOG.html](https://crane.dev/CHANGELOG.html)).
3. **Cross-compilation & `stdenv` selector cleanup (`v0.23.3`–`v0.24.0`)**: `mkCargoDerivation` replaced per-derivation `stdenv` overrides with `craneLib`-level `stdenvSelector`, and `mkCrossToolchainEnv` now writes full Nix store paths to cross-compiler env vars without injecting `cc` compilers into `nativeBuildInputs`—fixing previously broken cross-compilation graphs ([crane.dev/CHANGELOG.html](https://crane.dev/CHANGELOG.html)).
4. **Artifact caching & Cargo lockfile / Darwin cache fixes (`v0.22.0`–`v0.24.0`)**: `installCargoArtifactsMode` defaults to `"use-zstd"` (incremental zstd-compressed target artifacts), `"use-symlink"` was fixed in `v0.24.0` for Cargo's internal lock files, and `remapPathPrefixHook` was made opt-in and a no-op on Darwin to stop spurious cache invalidation across non-NixOS / macOS builders ([crane.dev/CHANGELOG.html](https://crane.dev/CHANGELOG.html)).

**Bottom-line guidance for `developing-today/code`**: Standardize workspace Nix builds on `crane >= 0.24.0` paired with [`cargo-hakari`](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md) so one `buildDepsOnly` derivation feeds `buildPackage`, `cargoClippy`, and `cargoNextest` (and pushes cleanly to the Cloudflare R2 / Attic binary cache). Keep `installCargoArtifactsMode = "use-zstd"` for remote R2 cache uploads and avoid re-enabling `remapPathPrefixHook` on macOS/non-NixOS runners.

## Release Timeline (`v0.21.1` → `v0.24.0`)

| Release | Date | Key Verified Changes |
| :--- | :--- | :--- |
| **`v0.24.0`** | 2026-08-21 | Dropped Nix `< 2.31.2`, `nixpkgs-25.11`, and `x86_64-darwin` flake entries; `mkCrossToolchainEnv` uses full Nix store paths and stops adding `cc` to `nativeBuildInputs`; indexed removed manifest paths in `cargoTomlConservative` to cut Nix eval overhead; fixed `urlForCargoPackage` for crate names `> 4` chars; fixed `installCargoArtifactsMode = "use-symlink"` with Cargo's internal lock files ([CHANGELOG](https://crane.dev/CHANGELOG.html)) |
| **`v0.23.4`** | 2026-05-17 | Added `writeTOMLViaCraneUtils` as default for `writeTOML` (replacing `remarshal`); `craneUtils` uses `writableTmpDirAsHomeHook` for non-sandboxed builds; UEFI `no_std` dummy source fix ([CHANGELOG](https://crane.dev/CHANGELOG.html)) |
| **`v0.23.3`** | 2026-04-16 | Replaced `stdenv` attr override in `mkCargoDerivation` with `stdenvSelector` on `craneLib`; added `cargoBuildExtraArgs` and `cargoNextestArchiveExtraArgs`; `downloadCargoPackage` extracts tarballs with `--no-same-owner` ([CHANGELOG](https://crane.dev/CHANGELOG.html)) |
| **`v0.23.2`** | 2026-03-23 | Updated `crane-utils` to `toml_edit@0.25` (TOML 1.1 parsing); `cargoNextest` defaults `NEXTEST_SHOW_PROGRESS=counter` to prevent garbled CI logs; `buildTrunkPackage` supports `rel="tailwind-css"`; `findCargoFiles` respects source filters ([CHANGELOG](https://crane.dev/CHANGELOG.html)) |
| **`v0.22.0`** | 2025-12-26 | `remapPathPrefixHook` became a no-op on Darwin to prevent cache invalidation; added `cleanCargoTomlFilter` (`cargoTomlAggressive`, `cargoTomlConservative`, `cargoTomlDefault`); `downloadCargoPackageFromGit` uses `cargo package -l` (fixing git deps like `aws-lc-rs`) ([GitHub Releases](https://github.com/ipetkov/crane/releases)) |
| **`v0.21.1`–`v0.21.3`** | Sep–Dec 2025 | `amdgpu` dummy source support; case-insensitive exclusions in `removeReferencesToRustToolchainHook`; `cleanCargoToml` retains target `harness` attributes; `cargoTest`/`cargoNextest` warn when `doCheck = false`; `installCargoArtifactsHook` tolerates empty artifact dirs ([GitHub Releases](https://github.com/ipetkov/crane/releases)) |

## Architecture & Caching Mechanics

`crane` splits a Cargo build into two or more pure Nix derivations chained through a shared `cargoArtifacts` store output:

1. **Source filtering & dummy-source synthesis (`cleanCargoSource`, `mkDummySrc`, `cleanCargoToml`)**: `mkDummySrc` strips workspace Rust sources down to minimal stub files while preserving `Cargo.lock` and cleaned `Cargo.toml` manifests (using configurable filters: `cargoTomlDefault`, `cargoTomlConservative`, or `cargoTomlAggressive`). Because `mkDummySrc` ignores `.rs` edits, the `buildDepsOnly` derivation hash stays stable across source-only commits.
2. **Dependency compilation (`buildDepsOnly`)**: Compiles all third-party crates once (setting `CRANE_BUILD_DEPS_ONLY` for conditional build hooks) and stores the resulting Cargo `target/` directory in the Nix store.
3. **Artifact serialization (`installCargoArtifactsMode`)**:
   - **`"use-zstd"` (default)**: Compresses incremental Cargo artifacts into zstd archives, trading minor compression CPU for drastically smaller Nix store closures and faster Cloudflare R2 / Attic binary-cache uploads and fetches ([CHANGELOG](https://crane.dev/CHANGELOG.html)).
   - **`"use-symlink"`**: Symlinks prior artifacts directly instead of copying/decompressing—useful for local high-IOPS builders, and fixed in `v0.24.0` to tolerate Cargo's internal lock files ([CHANGELOG](https://crane.dev/CHANGELOG.html)).
4. **Workspace fan-out (`buildPackage`, `cargoClippy`, `cargoNextest`, `cargoAudit`)**: Downstream derivations inherit `cargoArtifacts` via `inheritCargoArtifactsHook`. Upstream explicitly recommends pairing multi-crate workspaces with **`cargo-hakari`** so every crate shares one unified feature set and avoids rebuilding dependencies per member crate ([crane.dev workspace quick start](https://crane.dev/examples/quick-start-workspace.html)).
5. **Closure hygiene (`removeReferencesToRustToolchainHook`)**: Enabled by default in `buildPackage` (opt-out via `doNotRemoveReferencesToRustToolchain = true`), automatically scrubbing store paths to `rustc`/`cargo` from output binaries so runtime images (for `fleet` containers or `id` CLI binaries) do not drag in gigabytes of compiler toolchain ([CHANGELOG](https://crane.dev/CHANGELOG.html)).

## Failure Modes & Operational Gotchas

- **Workspace feature-unification cache misses**: Without a `workspace-hack` crate managed by [`cargo-hakari`](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md), invoking `craneLib.buildPackage` with `-p <crate>` computes a different feature set than `buildDepsOnly`, silently invalidating half the dependency graph.
- **`remapPathPrefixHook` cache invalidation**: `crane` removed `remapPathPrefixHook` from `mkCargoDerivation`'s default `nativeBuildInputs` and turned it into a no-op on Darwin in `v0.22.0` because Nix store path differences across non-NixOS and Darwin hosts invalidated build caches ([CHANGELOG](https://crane.dev/CHANGELOG.html)). Keep it disabled unless you run homogeneous NixOS builders and strictly require stripped build paths.
- **Cross-compilation `stdenv` and `nativeBuildInputs` migration (`v0.23.3`–`v0.24.0`)**: Old flakes that passed `stdenv = pkgs.clangStdenv;` directly to `mkCargoDerivation` or relied on `mkCrossToolchainEnv` putting `cc` on `nativeBuildInputs` must migrate to `craneLib.overrideScope (final: prev: { stdenvSelector = p: p.clangStdenv; })` and explicitly list any build-script host C compilers in `nativeBuildInputs` ([CHANGELOG](https://crane.dev/CHANGELOG.html)).
- **`cargoNextest` + `withLlvmCov` partition constraint**: `cargoNextest` supports `withLlvmCov = true` (invoking `cargo llvm-cov nextest`), but only when `partitions = 1`; partitioned CI runs must separate coverage from sharded test execution ([CHANGELOG](https://crane.dev/CHANGELOG.html)).
- **Non-Rust assets filtered out by `cleanCargoSource`**: SQL migrations, WIT schemas, shaders, or Roc fixture files embedded via `include_str!` / `include_bytes!` are dropped by `cleanCargoSource` unless explicitly retained with `lib.fileset` or a custom `filterCargoSources` predicate.

## Comparison: Nix Rust Build Strategies

| Approach | Incremental Dep Caching | Workspace Fan-Out | Binary Closure Hygiene | Cross-Compilation & Toolchain Flexibility | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`ipetkov/crane` (`v0.24.0`)** | Yes (`buildDepsOnly` + `use-zstd` / `use-symlink`) | Strong with `cargo-hakari` + `cargoNextest` | Built-in `removeReferencesToRustToolchainHook` | `overrideToolchain` + `stdenvSelector` + `mkCrossToolchainEnv` | Primary Nix + Cloudflare R2 CI pipeline for `id`, `fleet`, `launchpad`, and `super` |
| **`nixpkgs` `rustPlatform.buildRustPackage`** | No (rebuilds all deps on any `.rs` change) | Weak (single monolithic derivation) | Manual | Standard `nixpkgs` `pkgsCross` | Final single-package upstream `nixpkgs` submissions |
| **`crane` + [`sccache`](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)** | Two-tier (Nix store deps + object-level `sccache` for workspace crates) | Strongest for rapid workspace iteration | Same as `crane` | Requires impure/sandbox-bypassed cache socket for `sccache` | Local dev shells (`sccache` on R2) + pure `crane` in hermetic CI |
| **[`cargo-zigbuild`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)** | Cargo-managed (not Nix-store split) | Native Cargo | Manual | Easiest glibc version pinning & `universal2` | Release cross-builds targeting older glibc baselines outside `pkgsCross` |

## Recommendations for `developing-today/code`

1. **Pin `crane >= 0.24.0` and Nix/Lix `>= 2.31.2` compatible semantics**: Adopt `stdenvSelector` for any Clang/Mold/Wild toolchain overrides and drop legacy `x86_64-darwin` CI matrix entries.
2. **Pair `buildDepsOnly` with `cargo-hakari` and `"use-zstd"` for Cloudflare R2**: Keep `installCargoArtifactsMode = "use-zstd"` so Attic/R2 binary-cache uploads stay compact, and run `cargoHakari` checks in CI to prevent drift between `buildDepsOnly` and per-crate `buildPackage` / `cargoNextest` derivations.
3. **Keep `cargoNextest` (`NEXTEST_SHOW_PROGRESS=counter`) as the default Nix check**: Use `cargoNextestArchiveExtraArgs` for partitioned runs and run `withLlvmCov = true` (`partitions = 1`) as a dedicated non-blocking coverage derivation.
4. **Use `buildTrunkPackage` (`rel="tailwind-css"`) only if web frontends stay on Trunk**: For pure-Wasm `id` or `launchpad` frontends built via Trunk, `v0.23.2` adds first-class Tailwind asset handling when `tailwindcss` is in `nativeBuildInputs`.

## Related Catalog Entries

- [Nix, Lix, and Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- [`sccache` (`0.20`–`0.22`) and Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
- [`cargo-hakari` (`0.9.39`) and `cargo-llvm-cov` (`0.9.1`)](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)
- [`cargo-nextest` (`0.9.152`)](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [`cargo-zigbuild` (`0.20`–`0.25`)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [`cargo-deny` (`0.21`–`0.22.3`) and `cargo-vet`](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- [Rust `1.101` Dec 2026 Release Audit](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [Rust musl Static Linking, mimalloc, and `cargo-auditable`](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)

## References

- [`ipetkov/crane` Changelog](https://crane.dev/CHANGELOG.html) — Verified `v0.21`–`v0.24.0` release notes (`2025-09-24` through `2026-08-21`)
- [`ipetkov/crane` GitHub Releases](https://github.com/ipetkov/crane/releases) — Signed tags and release summaries
- [`crane.dev` API Reference](https://crane.dev/API.html) — `installCargoArtifactsMode`, `removeReferencesToRustToolchainHook`, and `removeReferencesToVendoredSourcesHook`
- [`crane.dev` Workspace Quick Start](https://crane.dev/examples/quick-start-workspace.html) — Workspace flake layout and `cargo-hakari` cache-hit guidance
