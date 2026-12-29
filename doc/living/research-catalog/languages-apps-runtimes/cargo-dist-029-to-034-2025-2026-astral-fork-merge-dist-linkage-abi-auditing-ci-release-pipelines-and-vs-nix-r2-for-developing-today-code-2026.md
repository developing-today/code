# `dist` (`axodotdev/cargo-dist`, `0.29.0`–`0.34.0`): 2025–2026 Astral Fork Merge, `dist linkage` ABI Auditing, Mirror Fallbacks, and Binary Distribution vs. Nix + Cloudflare R2

- **Status:** Active Reference (`research-library-lane3`, batch `b143`)
- **Last Verified:** 2026-12-28
- **Related Issues:** `#20785`
- **Sibling References:**
  - [Nix, Lix, and Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
  - [Crane 0.21 to 0.24.0: Nix Incremental Rust Builds, `buildDepsOnly`, `use_zstd`, and Hakari R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
  - [cargo-zigbuild 0.20 to 0.25: Rust Cross-Compilation, glibc Pinning, Zig 0.15/0.16, and macOS universal2](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
  - [Layered Rust Supply-Chain CI: `cargo-deny` 0.22.3, Selective `cargo-vet`, and `cargo-auditable`](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
  - [PatchELF 0.19 to 0.19.3: `ldcache`, `NOTE`/`PT_LOAD`, `DT_VERDEF`, and Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [Rust 1.90, `rust-lld`, and Workspace Publish Audit for `developing-today/code`](./rust-190-rust-lld-and-workspace-publish-audit-for-developing-today-code.md)

## 1. Executive Summary

While **Nix + Cloudflare R2** excels at hermetic, reproducible builds for internal developer machines, CI, and Talos/Fleet servers, shipping end-user CLI binaries (`id`, `launchpad`, Roc platform tools) to macOS, Windows, and non-Nix Linux users still requires platform-native archives, shell/PowerShell/Homebrew/npm installers, dynamic-linkage auditing, and cryptographic attestations.

**`dist`** (formerly `cargo-dist`, [`axodotdev/cargo-dist`](https://github.com/axodotdev/cargo-dist), dual-licensed Apache-2.0 / MIT) matured significantly across **`0.29.0` (July 2025) through `0.34.0` (November 1, 2026)**:

1. **Upstream reunification (`0.29.0`, Jul 31, 2025):** Merged all features from Astral's high-velocity fork (`astral-sh/cargo-dist`), removed the deprecated Axo Releases hosted service, and unified configuration into `dist-workspace.toml` / `dist.toml` so `dist` runs **without Cargo** across Rust, Zig, and C projects.
2. **Dynamic linking & ABI audit (`dist linkage`):** Inspects built artifacts and reports every dynamic library / DLL dependency pulled in at link time—catching accidental `glibc` version bumps, host `libstdc++`/`OpenSSL` leaks, or non-portable DLLs before release.
3. **Supply-chain hardening (`0.30.0`–`0.30.2`) & fallback mirrors (`0.31.0`, Feb 23, 2026):** Added glob-filtered GitHub Artifact Attestations scoped to job-level permissions (`github-attestations-phase = "host"` or `"announce"`) and **installer fallback mirrors** (allowing shell/PowerShell installers to fall back cleanly to a Cloudflare R2 mirror if GitHub Releases is rate-limited or unreachable).

## 2. Architecture & Pipeline Model

`dist` splits release engineering into two decoupled halves ([`axodotdev/cargo-dist` README](https://github.com/axodotdev/cargo-dist)):

1. **Build & Introspection (`dist plan`, `dist manifest`, `dist build`, `dist linkage`):**
   - Selects release-grade compiler flags for "shippable binaries", packages per-target archives (`.tar.xz`, `.zip`), generates installers (shell, PowerShell, Homebrew, npm, MSI), and emits a machine-readable JSON manifest (`dist plan --output-format=json`, used downstream by tools like [`astral-sh/versions`](https://github.com/astral-sh/versions/blob/main/README.md)).
   - `dist linkage` audits ELF/Mach-O/PE dynamic dependencies of built artifacts, complementing `patchelf` and `LIEF` in ABI hygiene pipelines.
2. **Distribution & Generated CI (`dist init`, `dist host`):**
   - Generates a self-contained five-stage GitHub Actions workflow (`release.yml`): **Plan -> Build -> Host -> Publish -> Announce**.
   - Pushing a semver tag (`v1.0.0`, `my-app-v1.0.0`) triggers `plan` to select matching workspace apps, fans out native/cross build runners, creates a GitHub Release with changelog extraction, attests matching artifacts, and publishes to package managers.

## 3. 2025–2026 Release Evolution (`0.29.0`–`0.34.0`)

Verified from [`axodotdev/cargo-dist/blob/main/CHANGELOG.md`](https://github.com/axodotdev/cargo-dist/blob/main/CHANGELOG.md) and [GitHub Releases](https://github.com/axodotdev/cargo-dist/releases):

| Release               | Date                     | Key Engineering Changes                                                                                                                                                                                                                                                                  |
| :-------------------- | :----------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.29.0`**          | 2025-07-31               | Merged all features from Astral's `astral-sh/cargo-dist` fork; dropped Axo Releases hosted service; unlocked Windows cross-architecture builds (`cargo-xwin` default or Windows runners).                                                                                                |
| **`0.30.0`–`0.30.2`** | 2025-09-07 to 2025-10-31 | Added `github-attestations-phase` (`host` or `announce`) and `github-attestations-filters` globs; narrowed GitHub attestation permissions to job level (`0.30.1`); bumped x64 macOS default runner from deprecated `macos-13` to `macos-15-intel`; skipped `host` job when `plan` fails. |
| **`0.30.3`–`0.30.4`** | 2025-12-14 to 2026-02-16 | Security hygiene bumps (`rimraf` upgrades addressing `glob` and `@isaacs/brace-expansion` CVEs, non-exploitable in `dist`'s usage); fixed Windows POSIX-shell installer receipts and multiline `run` escaping.                                                                           |
| **`0.31.0`**          | 2026-02-23               | Introduced **installer fallback mirrors**, enabling installers to fail over automatically to secondary hosts (e.g., Cloudflare R2 / custom CDN) when primary release downloads fail.                                                                                                     |
| **`0.32.0`–`0.34.0`** | 2026-05-21 to 2026-11-01 | Reduced npm installer transitive dependencies (`0.32.0`), refreshed default GitHub Actions versions, refined shell installers (`0.33.0`), and shipped latest stable `0.34.0` (278 total releases).                                                                                       |

## 4. Trade-Offs, Failure Modes & Comparison vs. Nix + R2

| Dimension                         | `dist` (`0.34.0`)                                                                                                                                                  | Nix + Crane + Cloudflare R2                                                                                                                         |
| :-------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Primary Audience**              | External end users on macOS, Windows, and arbitrary Linux distros (`curl \| sh`, PowerShell, Homebrew, `cargo-binstall`, npm)                                      | Internal devs, hermetic CI, Talos/Fleet servers, and Nix users                                                                                      |
| **ABI / Dynamic Linking Hygiene** | `dist linkage` catches accidental shared-library/DLL leaks; Linux builds still depend on runner `glibc` unless paired with `musl` or `cargo-zigbuild`              | Hermetic store paths + `patchelf` guarantee exact shared-library closure, but binaries are not portable outside `/nix/store` without static linking |
| **Supply-Chain Attestations**     | Built-in job-scoped GitHub Artifact Attestations + `omnibor` support (note: `omnibor` integration tests pin `0.7.0` due to upstream CLI flag drift)                | Content-addressed Nix narinfo signatures (`nix-store --sign`) + `cargo-auditable` + `cargo-deny`                                                    |
| **Hosting & Availability**        | GitHub Releases primary + **`0.31.0` fallback mirrors** (pairs cleanly with Cloudflare R2)                                                                         | Cloudflare R2 primary binary cache (zero egress fees)                                                                                               |
| **Maintenance Caveat**            | Generated `release.yml` requires periodic `dist init --yes` re-runs to stay current with runner deprecations (e.g., `macos-13 -> macos-15-intel`) and action bumps | Nix flake lock updates centralize toolchain/runner drift in `flake.lock`                                                                            |

**Key Failure Modes to Watch:**

- **Runner `glibc` drift on Linux:** Default GitHub Actions Ubuntu runners advance `glibc` over time; without `musl` or `cargo-zigbuild` `glibc` pinning, `dist` Linux binaries silently break on older Debian/RHEL hosts unless gated by `dist linkage` in CI.
- **Unpinned `release.yml` drift:** Customizing the generated `release.yml` manually causes merge conflicts on `dist init` upgrades; keep customizations in `dist-workspace.toml` and custom build hooks rather than editing generated YAML directly.
- **Ecosystem fork history:** Before `0.29.0`, projects like `mozilla/dump_syms` and `paradigmxyz/solar` pinned `astral-sh/cargo-dist`; since `0.29.0`, `axodotdev/cargo-dist` is again the canonical upstream (confirmed through `0.34.0` in Nov 2026).

## 5. Concrete Relevance to `developing-today/code` (`id`, Launchpad, Fleet, Roc)

1. **Complementary Dual-Track Distribution:** Keep **Nix + Crane + Cloudflare R2** as the canonical hermetic build/cache backbone for `developing-today/code`, and use **`dist` `0.34.0`** strictly for public end-user CLI releases (`id` CLI, `launchpad` CLI, Roc platform tooling) with Cloudflare R2 configured as a `0.31.0` installer fallback mirror.
2. **CI ABI Gate via `dist linkage`:** Add `dist linkage` (alongside `cargo-deny` / `cargo-auditable` and `cargo-zigbuild` `glibc` pinning) to release CI to verify zero unintended dynamic library or Windows DLL leaks across Rust and Zig/Roc targets.
3. **Non-Cargo Multi-Language Packaging:** Because `dist` runs without Cargo via `dist-workspace.toml`, the same release pipeline can package **Zig-based Roc compiler/platform artifacts** alongside Rust workspace binaries.

## 6. Primary Sources

- [`axodotdev/cargo-dist` GitHub Repository](https://github.com/axodotdev/cargo-dist) — Architecture (`plan`/`build`/`host`/`publish`/`announce`), `dist-workspace.toml`, `omnibor` `0.7.0` test caveat, Apache-2.0 / MIT licensing, latest `0.34.0` (2026-11-01).
- [`axodotdev/cargo-dist` CHANGELOG.md](https://github.com/axodotdev/cargo-dist/blob/main/CHANGELOG.md) — Verified `0.29.0` (Astral fork merge, Axo Releases removal), `0.30.0`–`0.30.4` (job-scoped GitHub attestations, glob filters, `macos-15-intel`, `rimraf` CVE bumps), `0.31.0` (installer fallback mirrors), `0.32.0`–`0.33.0`.
- [Releases · `axodotdev/cargo-dist`](https://github.com/axodotdev/cargo-dist/releases) — Release tags through `0.34.0`.
- [`ocx.sh` `cargo-dist` CLI reference](https://ocx.sh/catalog/axodotdev/cargo-dist/) — `dist init`, `dist plan`, `dist build`, `dist manifest`, `dist linkage`, `dist host`.
- [`astral-sh/versions` README](https://github.com/astral-sh/versions/blob/main/README.md) — Production usage of `cargo dist plan --output-format=json`.
