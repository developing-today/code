# `roc-lang/roc-overlay` & `roc-lang/setup-roc` — Official Nix Flake & GitHub Action Distribution for Roc `0.1.0` & Zig-Compiler Nightlies (2026)

- **Category:** Languages, Apps & Runtimes (`research-library-lane3`)
- **Primary Sources:** [`roc-lang/roc-overlay`](https://github.com/roc-lang/roc-overlay) ([`README.md`](https://github.com/roc-lang/roc-overlay/blob/master/README.md), [`update.sh`](https://github.com/roc-lang/roc-overlay/blob/master/update.sh)), [`roc-lang/setup-roc`](https://github.com/roc-lang/setup-roc) ([GitHub Marketplace](https://github.com/marketplace/actions/setup-roc), [Releases](https://github.com/roc-lang/setup-roc/releases)), [`roc-lang/roc` Releases](https://github.com/roc-lang/roc/releases) ([`0.1.0` assets](https://github.com/roc-lang/roc/releases/expanded_assets/0.1.0)), [Roc Awesome](https://lukewilliamboswell.github.io/roc-awesome/)
- **Last Verified:** 2026-12-28
- **Tracking:** `Refs #20785`

## Executive Summary

With Roc `0.1.0` released on November 23, 2026 (`ee83568`) and the compiler now written in Zig, the Roc project maintains two official binary distribution channels that complement each other across local developer shells and CI:

1. **`roc-lang/roc-overlay`** — Official Nix flake (inspired by Mitchell Hashimoto's `zig-overlay`, originally created by `@thebrandonlucas`) that mirrors prebuilt official Roc stable (`roc-lang/roc`) and nightly (`roc-lang/nightlies`) binaries without compiling Roc from source. It wraps the Linux binary with Nix's C toolchain/core utilities for `libc` discovery and bundles Roc's minimal Darwin sysroot on macOS.
2. **`roc-lang/setup-roc`** — Official `UPL-1.0` GitHub Action supporting **Linux, macOS, and Windows** (covering Windows where `roc-overlay` does not). It adds native Roc build/`roc test` caching keyed by compiler content, exports glue environment variables (`ROC_GLUE_DIR`, `ROC_RUST_GLUE`, `ROC_GLUE_PLATFORM_URL`) for Rust/host platform glue generation, and documents concrete supply-chain pinning requirements because moving `nightly` downloads are not checksum-verified.

For `developing-today/code`, adopting `roc-overlay` in Nix devShells and Cloudflare R2 binary-cache pipelines while using SHA-pinned `setup-roc` for Windows/macOS CI matrices and `roc glue` checks eliminates ad-hoc tarball scripts and keeps stable (`0.1.0`) vs. nightly compiler selection reproducible.

## `roc-lang/roc-overlay` Architecture & Packaging Semantics

### Mirror-Only Prebuilt Model & Supported Systems

`roc-overlay` does **not** build Roc from source; it records release metadata and SHA-256 digests in `sources.json` and fetches official prebuilt archives from `roc-lang/roc` (stable) and `roc-lang/nightlies` (nightly).

| System                                         | Support Status             | Packaging / Sysroot Detail                                                                                                     |
| ---------------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `x86_64-linux`                                 | Supported                  | Binary wrapped with Nix C toolchain and core utilities so `roc` locates `libc` on NixOS and Nix-managed Linux environments.    |
| `aarch64-linux`                                | Supported                  | Same Linux C-toolchain/coreutils wrapper as `x86_64-linux` (matches `roc-linux_arm64-0.1.0.tar.gz`).                           |
| `aarch64-darwin`                               | Supported                  | Installs Roc's bundled minimal Darwin sysroot next to the `roc` executable.                                                    |
| `x86_64-darwin`                                | Supported (pinned branch)  | Uses the last compatible Nixpkgs Darwin release branch (**Nixpkgs `26.05`**) because unstable Nixpkgs dropped `x86_64-darwin`. |
| Windows (`x86_64-windows` / `aarch64-windows`) | Not supported by Nix flake | Use `roc-lang/setup-roc` in GitHub Actions or native release archives.                                                         |

**Why the Linux Wrapper Matters:** Ordinary platform apps and `roc version` alone do not surface missing `libc` lookup paths on NixOS; only full linking and native compilation paths fail without Nix's C toolchain and core utilities wrapped around `roc`. Relying on `roc-overlay` avoids subtle "works for `roc version`, fails on `roc build`" bugs in Nix devShells.

### Channel, Attribute & Tag-Naming Semantics

- **`default` vs. `stable` vs. `nightly`:** Before Roc `0.1.0`, `default` tracked nightlies. Once `0.1.0` shipped, `default` and `stable` both point to the highest recorded stable release (`0.1.0`), so consumers who want bleeding-edge Zig-compiler nightlies must explicitly select `nightly`.
- **Stable Attribute Format:** Release tag `0.1.0` maps to Nix attribute `roc_0_1_0` (dots replaced with underscores).
- **Nightly Tag Format Transition:** Nightly tags are exposed verbatim in `sources.json`. Note the August 2026 naming shift:
  - Through `nightly-2026-August-05-24f0b47`: English month names.
  - From `nightly-2026-08-06-61bbb59` onward: two-digit numeric months (`MM`).
  - Both formats coexist in `sources.json`, so scripts parsing nightly tags must handle both patterns or pin exact attributes.
- **Locking & Follows Pattern:** Consumers pin `roc-overlay` in `flake.lock` (`nix flake update roc-overlay` for explicit upgrades) and should wire `roc-overlay.inputs.nixpkgs.follows = "nixpkgs"` to avoid duplicate Nixpkgs evaluations (while noting `x86_64-darwin` compatibility relies on Nixpkgs `26.05`).

### Maintainer Verification Workflow (`update.sh`)

`roc-overlay`'s `update.sh` supports targeted refreshes (`./update.sh`, `./update.sh stable`, `./update.sh roc_0_1_0`, or an explicit nightly tag) and enforces four integrity gates before updating `sources.json`:

1. Immutable release status verification.
2. Presence of all four expected platform assets (`x86_64-linux`, `aarch64-linux`, `x86_64-darwin`, `aarch64-darwin`).
3. Tag/commit consistency and asset URL validation.
4. API-provided SHA-256 digest recording.

Standard flake validation commands documented for maintainers:

- `nix fmt -- --check`
- `nix flake check --all-systems --no-build`
- `nix flake check`
- `nix run . -- version`

## `roc-lang/setup-roc` GitHub Action Architecture

### Cross-Platform Version & Nightly Pinning

`roc-lang/setup-roc` (`UPL-1.0` license) installs the Roc compiler on **Linux, macOS, and Windows** runners:

- `version`: accepts `nightly` or a release tag from `roc-lang/roc` (for example, `0.1.0` or `0.1.0_RC1`).
- `nightly-tag`: pins a specific nightly release; applies **only** when `version: nightly`.

### Glue Generation Environment Variables

When pinned to a commit that includes glue support, `setup-roc` exports three environment variables for host/platform FFI integration:

- `ROC_GLUE_DIR` — directory containing generated glue specs for the installed Roc version.
- `ROC_RUST_GLUE` — path to the Rust glue spec for that compiler build.
- `ROC_GLUE_PLATFORM_URL` — URL of the matching glue platform package.

This enables deterministic host glue regeneration in CI without hardcoding compiler-version paths:

```bash
roc glue "$ROC_RUST_GLUE" ./platform/main.roc --output-dir ./platform
```

For `developing-today/code` Rust hosts and ROC Arcade platforms, pairing `ROC_RUST_GLUE` with a `git diff --exit-code` CI check guarantees host glue stays synchronized with the pinned Roc `0.1.0` ABI.

### Compiler-Content-Keyed Caching & Failure Persistence

`setup-roc` manages Roc's build and `roc test` cache (`cache: false` disables it) and exposes `cache-hit`, `cache-path`, and `cache-key` outputs:

- **Safe Cross-Nightly Fallback:** On restore, `setup-roc` prefers the newest cache from the same Roc nightly and falls back to any other nightly. Because Roc keys internal cache entries by the **compiler's content**, stale entries from a different compiler binary are safely ignored while unchanged-compiler nightlies reuse cached artifacts.
- **Preserving Cache on Failed Jobs:** By default, GitHub Action post-steps may skip saving partial progress on failure. The recommended pattern adds an explicit save step using `actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9` (`v6.1.0`) guarded by `if: always() && steps.roc.outputs.cache-key != ''` so already-passing test artifacts stay warm even when a downstream test fails.
- **Cache Hygiene & Limits:** Matrix workflows must pass a distinct `cache-key-suffix` (e.g., `${{ matrix.os }}`) to prevent OS cache collisions. A daily cron (`0 18 * * *`) keeps the `main` branch cache warm against GitHub's 7-day unused-entry eviction and 10 GB per-repository cache cap.

### Supply-Chain Security Requirements

`setup-roc` explicitly warns that moving `nightly` downloads are **not checksum-verified** because nightly artifacts roll continuously. Production and monorepo CI workflows should enforce two rules:

1. Pin either a stable release tag (`version: '0.1.0'`) or an immutable `nightly-tag` (never floating `nightly` on release/merge gates).
2. Pin the action itself by full commit SHA (`uses: roc-lang/setup-roc@<commit-sha>`) rather than a mutable tag (`@v1` / `@main`) so compromised maintainer credentials cannot silently alter action execution.

## Comparison: `roc-overlay` vs. `setup-roc`

| Dimension                           | `roc-lang/roc-overlay` (Nix Flake)                              | `roc-lang/setup-roc` (GitHub Action)                                          |
| ----------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Primary Environment                 | Local Nix devShells, NixOS, Nix-based CI, R2 binary caches      | GitHub Actions runners (Linux, macOS, Windows)                                |
| Windows Support                     | No                                                              | Yes                                                                           |
| Intel macOS (`x86_64-darwin`)       | Yes (via Nixpkgs `26.05` branch)                                | Yes                                                                           |
| Checksum / Digest Verification      | API SHA-256 digests recorded in `sources.json` via `update.sh`  | Stable/pinned tags immutable; moving `nightly` is **not** checksum-verified   |
| Native Toolchain / Sysroot Handling | Wraps Linux `libc`/C toolchain + bundles minimal Darwin sysroot | Relies on GitHub runner toolchain + Roc release archive                       |
| Host Glue Helpers                   | Standard `roc glue` CLI                                         | Exports `ROC_GLUE_DIR`, `ROC_RUST_GLUE`, `ROC_GLUE_PLATFORM_URL`              |
| Build/Test Cache Strategy           | Nix store + Cloudflare R2 binary cache                          | GitHub Actions cache (`cache-key-suffix`, `actions/cache/save` on `always()`) |

## Recommendations for `developing-today/code`

1. **Adopt `roc-overlay` in Root Flake DevShells:** Pin `roc-overlay` to `stable` (`roc_0_1_0`) with `nixpkgs.follows = "nixpkgs"` so Linux/NixOS and Apple Silicon developers get identical `libc`-wrapped / Darwin-sysroot-bundled Roc `0.1.0` binaries cached in our Cloudflare R2 Nix binary cache.
2. **Keep `setup-roc` for Windows CI & Rust Glue Verification:** Use SHA-pinned `roc-lang/setup-roc@<commit-sha>` with `version: '0.1.0'`, matrix-scoped `cache-key-suffix: ${{ matrix.os }}`, and `if: always()` `actions/cache/save` for Windows/macOS runners and automated `roc glue "$ROC_RUST_GLUE"` drift checks.
3. **Avoid Floating `nightly` on Merge Gates:** Restrict floating `nightly` to scheduled compatibility jobs; require pinned `nightly-tag` or `0.1.0` on branch-protection workflows.

## Related Catalog Entries

- [Roc `0.1.0` Official Release, Zig Compiler, Wasm Modules & Benchmarks (2026)](./roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026.md)
- [Roc Compiler Zig Rewrite (2025–2026): 89–92% Zig Codebase, Playground Wasm & Headerless Echo Platform](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
- [Roc Zig Compiler Codegen 10x Shrink & Rust Host C ABI (2026)](./roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026.md)
- [Nix, Lix & Cloudflare R2 Binary Cache (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- [Crane `0.21`–`0.24.0` Nix Incremental Rust Builds & Cloudflare R2 Cache (2026)](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [`sccache` `0.2.0`–`0.2.2` Rust Proc-Macro Caching, ThinLTO & Cloudflare R2 Nix Builds (2026)](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
