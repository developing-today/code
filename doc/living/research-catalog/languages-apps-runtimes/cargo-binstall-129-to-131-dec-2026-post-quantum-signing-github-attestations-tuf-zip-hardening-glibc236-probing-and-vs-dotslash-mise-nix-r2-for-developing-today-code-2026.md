# `cargo-binstall` `1.29`–`1.31.0` (Dec 2026): Post-Quantum Signing, GitHub Attestations + TUF, `CVE-2025-54368` ZIP Hardening, `glibc 2.36` Probing, and vs. `dotslash`, `mise`, `dist 0.34`, and Nix + R2 for `developing-today/code`

- **Category**: Languages, Apps & Runtimes (`languages-apps-runtimes`, Research Library Lane 3)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane3-b203-v1`
- **Refs**: `#20785`

---

## Executive Summary

**`cargo-binstall`** ([`cargo-bins/cargo-binstall`](https://github.com/cargo-bins/cargo-binstall/releases), **`GPL-3.0-only`**, `3,035` GitHub stars and `3,841,215` crates.io downloads as of December 26, 2026 per [XERJ live registry snapshot](https://xerj.org/rust/cargo-binstall-prebuilt-binary-installer)) acts as a drop-in binary-fetching counterpart to `cargo install`, resolving prebuilt release archives via `[package.metadata.binstall]` and falling back to source compilation only when no compatible binary exists. Across **`v1.29.0` through `v1.31.0`** (released `2026-12-20`), `cargo-binstall` crossed a major supply-chain and ABI-probing threshold relevant to Rust CLI distribution and CI tooling in `developing-today/code`, **id**, **Fleet**, **Launchpad**, and **Super**:

1. **Post-Quantum & Multi-Algorithm Package Verification (`v1.30.0`–`v1.31.0`)**: Added `Minisign 2.0` SLH-DSA keys (`v1.30.0`), OpenSSH `10.6` `ssh-mldsa44-ed25519` (`#2926`), and **`RFC 9980` OpenPGP ML-DSA / SLH-DSA** verification (`#2827`, `#2927`) with upload-time expiry checks (`#2940`) backed by `aws-lc`, `ssh-key`, and `rPGP` (`#2961`).
2. **Dual-Control GitHub Attestations + TUF Root Caching (`v1.31.0`)**: Setting `github-attestations = true` alongside a signing key requires **both** a valid package signature and a valid GitHub Artifact Attestation (`#2929`), backed by TUF-updated trusted roots that reuse local `cosign` and `gh` caches (`#2928`, `#2943`). `cargo-binstall 1.31+` enforces this on its own self-upgrades (`#2950`).
3. **Streaming ZIP Central-Directory Hardening (`CVE-2025-54368` class, `#2730`)**: Switched ZIP extraction to Astral's hardened `async_zip` fork, rejecting prepended/trailing data, local-header/central-directory mismatches, and bad CRC32s in line with `uv 0.8.6`'s fix for [CVE-2025-54368](https://nvd.nist.gov/vuln/detail/CVE-2025-54368).
4. **Host ELF ABI Probing (`glibc 2.36+` vs. `2.17+` vs. static `musl`)**: `v1.29.0` (`#2888`, closing `#1466`) and `v1.31.0` (`#2971`, `#2983`) introduced `const fn` probe ELFs in `detect-targets` and runtime skip-checks so `cargo-binstall` refuses downloaded binaries whose `glibc` symbol floor exceeds the host or whose `musl` binary is dynamically linked on a `glibc` system.
5. **Clear Architectural Boundary for `developing-today/code`**: `cargo-binstall` is **`GPL-3.0-only`**. Invoking it as a standalone CI/developer CLI to bootstrap third-party Rust dev tools (or publishing `[package.metadata.binstall]` in our crates) is license-clean, whereas embedding `binstalk`/`detect-targets` crates into permissively licensed binaries is not. For hermetic internal builds, **Nix + Cloudflare R2** remains canonical; for end-user release pipelines, `dist` (`cargo-dist 0.34.0`) and `cargo-binstall` complement each other.

---

## 1. Architecture & 2025–2026 Evolution (`v1.29.0`–`v1.31.0`)

`cargo-binstall` resolves a crate's `Cargo.toml` metadata (from crates.io, a local `--manifest-path`, or a git repo), determines compatible host target triples via its `detect-targets` subsystem, probes configured or default release URL templates (GitHub, GitLab EE permanent links, Codeberg, and Quickinstall fallbacks), streams and verifies the archive, and atomically installs executables into `$CARGO_HOME/bin` ([`SUPPORT.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md), [`crates.io/crates/cargo-binstall`](https://crates.io/crates/cargo-binstall)).

### Key 2025–2026 Architectural Shifts

| Subsystem                               | Prior Behavior (`< 1.29`)                                                                                 | Late-2026 State (`v1.29.0`–`v1.31.0`)                                                                                                                                                                                                          | Operational Impact                                                                  |
| :-------------------------------------- | :-------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- |
| **Host ABI & Target Probing**           | Guessed `gnu` / `musl` fallbacks without verifying downloaded ELF `glibc` floor or dynamic `musl` linkage | `detect-targets` builds probe ELFs via `const fn` (`#2983`); `v1.29.0` (`#2888`) skips binaries incompatible with host `glibc` or dynamic `musl`; `v1.31.0` (`#2971`) ships `glibc 2.36+` release archives alongside `2.17+` and static `musl` | Eliminates silent `GLIBC_2.38 not found` or missing `ld-musl` crashes after install |
| **Metadata Versioning & Layouts**       | Single archive per crate; `overrides` lacked binstall version predicates                                  | `v1.29+` adds `{ bin }` in `pkg-url` for one-package-per-binary layouts; `v1.30+` adds `cfg(binstall_version_at_least = "1.30")`; supports bare `bin` and single-file `gz`/`bz2`/`xz`/`zst` without TAR                                        | Supports multi-binary workspaces and minimal raw-compressed release assets          |
| **Archive Extraction & Atomic Install** | Separate copies for multicall binaries; sequential ZIP streaming                                          | Multicall binaries sharing one file install as symlinks/hard links (`#2930`, `#2931`); extracted files stay open as `NamedTempFile` until installed (`#2934`); Windows cleans up `{name}~RF*.TMP` (`#2938`)                                    | Shrinks disk footprint for multicall suites and closes TOCTOU/stale-temp races      |
| **Verification Pipeline**               | `minisign` Ed25519, basic SSH/Sigstore                                                                    | Single-pass `extract_verified()` (`#2944`) over `aws-lc` + `ssh-key` + `rPGP` (`#2961`); ~263 KiB binary shrink (`#2994`); TUF root updates (`#2928`, `#2943`)                                                                                 | Stronger crypto with smaller binary and fewer runtime verification passes           |

_Verification note_: All PR references (`#1424`, `#1466`, `#2730`, `#2827`, `#2888`, `#2926`–`#2997`) and version milestones are verified directly from [`cargo-bins/cargo-binstall` releases](https://github.com/cargo-bins/cargo-binstall/releases), [`SIGNING.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SIGNING.md), [`SUPPORT.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md), and [Issue `#1466`](https://github.com/cargo-bins/cargo-binstall/issues/1466).

---

## 2. Cryptographic Signing, Post-Quantum Algorithms & Dual-Control Attestations

Unlike automatic URL discovery, **signature verification in `cargo-binstall` has no autodiscovery**—package authors must explicitly declare `[package.metadata.binstall.signing]` in `Cargo.toml` ([`SIGNING.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SIGNING.md)).

### Supported Verification Algorithms (`v1.31.0`)

| `algorithm`                  | Post-Quantum Support (`2026`)                                                                        | Typical Key / Signature Size                                                                | Key Mechanics & Guardrails                                                                                                                                                                           |
| :--------------------------- | :--------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `"minisign"`                 | **SLH-DSA** (`Minisign 2.0` / `rsign2 0.7`, verified in `v1.30.0+`; rejected by `<= v1.29.0`)        | Ed25519: ~300 B sig; SLH-DSA: **~10 KB** sig (`.minisig2` default)                          | Legacy minisign format rejected; pass `-E` on `minisign 2.0` if supporting `<= v1.29.0` clients                                                                                                      |
| `"ssh"`                      | **OpenSSH 10.6 `ssh-mldsa44-ed25519`** (`v1.31.0`, `#2926`); RSA up to 8192-bit                      | PQ pubkey ~1.9 KB, sig ~5.4 KB                                                              | Strictly enforces `-n file` namespace so git-commit SSH signatures cannot spoof package releases                                                                                                     |
| `"openpgp"` (`"gpg"`)        | **`RFC 9980` composite ML-DSA + EdDSA (v6 keys) & standalone SLH-DSA** (`v1.31.0`, `#2827`, `#2927`) | Varies by parameter set (v6 keys per [RFC 9980](https://datatracker.ietf.org/doc/rfc9980/)) | Checks key/signature expiry against **package upload time** (`#2940`), keeping historical versions installable after key rotation; uses `rPGP` + `aws-lc` without the `rsa` crate (`#2939`, `#2947`) |
| `"sigstore"`                 | Follows Sigstore root / transparency log                                                             | `.sigstore.json` bundle (`cosign sign-blob --new-bundle-format`)                            | Keyless OIDC + Rekor transparency log; TUF root refresh cached ~1 week, reusing `cosign`/`gh` caches (`#2928`, `#2943`)                                                                              |
| `github-attestations = true` | Composable with any signing algorithm above (`v1.31.0`, `#2929`)                                     | GitHub Artifact Attestation bundle                                                          | **Dual-control**: accepts a release only when **both** the declared signature **and** a valid GitHub attestation verify                                                                              |

### Why Dual-Control (`signature + github-attestations = true`) Matters

A common supply-chain failure mode in single-key signing is **key exfiltration** (a leaked CI secret signs a rogue release) or **repository takeover** (an attacker with GitHub Actions write access mints a valid GitHub attestation for a malicious binary). Requiring both an offline/HSM-held signing key (`minisign`, `ssh`, or `openpgp`) and `github-attestations = true` forces an attacker to compromise both independent trust domains simultaneously ([`SIGNING.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SIGNING.md)).

### RFC 9980 OpenPGP Post-Quantum Context

Published June 30, 2026, [**RFC 9980: Post-Quantum Cryptography in OpenPGP**](https://datatracker.ietf.org/doc/rfc9980/) ([RFC Editor](https://www.rfc-editor.org/info/rfc9980/)) defines composite ML-DSA + EdDSA signatures (restricted to RFC 9580 v6 keys) and standalone FIPS 205 SLH-DSA signatures. `cargo-binstall 1.31.0` is among the first mainstream Rust developer tools to ship default-enabled RFC 9980 verification via `rPGP` + `aws-lc`.

---

## 3. Security Hardening, Atomic Installs & Failure Modes

### 3.1 `CVE-2025-54368`-Class ZIP Archive Confusion (`#2730`)

In August 2025, Astral disclosed [**CVE-2025-54368**](https://nvd.nist.gov/vuln/detail/CVE-2025-54368) ([Astral Security Advisory](https://astral.sh/blog/uv-security-advisory-cve-2025-54368)): streaming ZIP extractors that decompress local file headers sequentially without reconciling against the archive's End of Central Directory Record (EOCDR) can be tricked by "stacked" or offset-manipulated ZIPs into extracting different payloads than standard ZIP tools. `cargo-binstall 1.31.0` adopted Astral's hardened `async_zip` fork (`#2730`), streaming extraction while validating central-directory agreement, CRC32 checksums, and rejecting prepended/trailing bytes.

### 3.2 Known Failure Modes & Operational Traps

1. **`not(binstall_version_at_least = ...)` Metadata Trap**: Per [`SUPPORT.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md), `cfg(binstall_version_at_least = "1.30")` works in `1.30+`, but **`not(binstall_version_at_least = ...)` matches `1.17`–`1.29` while failing on `< 1.17`** (which parses the whole key as a target name). Always place legacy defaults at the top level and layer newer features inside positive `cfg(binstall_version_at_least = ...)` overrides.
2. **`--git` Signing Verification Mismatch**: If `Cargo.toml` on a git branch contains a partial `[package.metadata.binstall.signing]` block or an ephemeral release key that differs from the tagged release, `cargo binstall --git` fails hard as a corrupt-package error ([`SIGNING.md`](https://github.com/cargo-bins/cargo-binstall/blob/main/SIGNING.md)).
3. **CA Bundle Parsing with `native-tls` (`< 1.31.0`)**: Prior to `1.31.0` (`#2996`, `#2997`), `--root-certificates` rejected comment-prefixed PEM bundles (`curl`'s `cacert.pem`, Fedora's `ca-bundle.crt`, OpenBSD's `cert.pem`) or trusted only the first certificate under `native-tls`—a recurring enterprise/corporate-proxy CI failure now fixed.
4. **Release Binary Stack Traces (`#2959`)**: Official Linux/macOS `1.31.0` release binaries strip unwind tables (`RUST_BACKTRACE` no longer prints frames) to shrink binary size (`#2994`); debugging `cargo-binstall` crashes requires a source build or debug symbols.
5. **GPL-3.0-only Copyleft Boundary**: Unlike `cargo-dist` (MIT/Apache-2.0) or `dotslash` (MIT/Apache-2.0), `cargo-binstall` is strictly `GPL-3.0-only` ([XERJ](https://xerj.org/rust/cargo-binstall-prebuilt-binary-installer)). Using the compiled binary in CI or developer shells is fine; linking its internal crates into MIT/Apache-2.0 `developing-today/code` binaries would trigger GPL-3.0 obligations.

---

## 4. Comparative Matrix: `cargo-binstall` vs. `dist`, `dotslash`, `mise`, and Nix + Cloudflare R2

| Tool / Stack              | Primary Role                                                               | Latest Verified Version (`Dec 2026`)                                                                                                       | License                        | Verification / Trust Model                                                                                                              | Best Fit in `developing-today/code`                                                           |
| :------------------------ | :------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------- |
| **`cargo-binstall`**      | Rust CLI binary **consumer** (replaces `cargo install`)                    | **`1.31.0`** (`2026-12-20`)                                                                                                                | `GPL-3.0-only`                 | `minisign` (Ed25519/SLH-DSA), `ssh` (incl. `mldsa44-ed25519`), `openpgp` (RFC 9980), Sigstore + `github-attestations` dual-control, TUF | Fast CI/dev bootstrap of Rust CLIs outside Nix; metadata target for our published Rust crates |
| **`dist` (`cargo-dist`)** | Release **producer** (archives, installers, CI, ABI audit)                 | **`0.34.0`** (`2026-11-01`)                                                                                                                | MIT / Apache-2.0               | GitHub Artifact Attestations + SHA-256 + fallback mirror URLs                                                                           | Building & publishing public release tarballs/installers for `id`, `launchpad`, Roc CLIs      |
| **Meta `dotslash`**       | Repo-committed JSON pointer scripts that fetch/cache binaries on first run | **`0.5.9`** (`2026-04-09`, [GitHub](https://github.com/facebook/dotslash/releases), [Homebrew](https://formulae.brew.sh/formula/dotslash)) | MIT / Apache-2.0               | Embedded content hashes (SHA-256 / BLAKE3) committed in git per platform                                                                | Lightweight zero-Nix cross-platform tool pinning for external contributors                    |
| **`mise` (`jdx/mise`)**   | Polyglot dev-tool manager, env manager & monorepo task runner              | **`2026.12.22`** (`2026-12-30`, [GitHub](https://github.com/jdx/mise/releases))                                                            | MIT                            | Checksums, Sigstore/GitHub attestations (incl. `aqua` & `cargo-binstall` backends)                                                      | Optional non-Nix developer ergonomics & monorepo `--affected` task orchestration              |
| **Nix + Cloudflare R2**   | Hermetic, content-addressed build + binary cache                           | Flakes + `crane 0.24.0`                                                                                                                    | LGPL-2.1 (Nix) / MIT (`crane`) | NAR cryptographic signing keys (`narinfo` signatures) + full input-closure reproducibility                                              | **Canonical** reproducible builds for CI, `fleet`, `launchpad`, `id`, and Talos/Linux hosts   |

_Distinction_: `cargo-binstall` and `dist` are **complementary**, not rivals—`dist` produces the cross-platform release archives and GitHub Artifact Attestations, while `cargo-binstall` consumes them (and verifies the attestations + PQ signatures) for Rust users running `cargo binstall <crate>`.

---

## 5. Cross-Platform, Wasm & Android Implications

- **Linux (`x86_64`, `aarch64`, `armv7`, `riscv64`)**: `cargo-binstall 1.31.0` ships three Linux tiers—`musl` (static), `gnu` (`glibc 2.17+`), and `gnu-glibc2.36` (`glibc 2.36+`)—and probes the host loader before install (`#2971`, [`crates.io/crates/cargo-binstall`](https://crates.io/crates/cargo-binstall)). For `fleet` and NixOS/Talos containers, static `musl` (or Nix-built binaries) avoids `glibc` floor drift entirely, while desktop Ubuntu 24.04+/Fedora hosts cleanly pick `glibc 2.36+`.
- **macOS (`x86_64`, `aarch64`, `universal-apple-darwin`)**: Prebuilt universal binaries avoid Rosetta translation overhead and keep Homebrew/CI installs uniform.
- **Windows (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`)**: Native ARM64 MSVC binaries plus `#2938` running-binary temp cleanup make self-upgrades reliable on Windows developer machines without leaving `{name}~RF*.TMP` clutter.
- **Wasm & Android Boundaries**: `cargo-binstall` targets host CLI executables (`$CARGO_HOME/bin`), **not** Wasm component artifacts or Android `.so` `jniLibs`. For `id` Android builds, `cargo-binstall` is strictly a **host-side build-tool accelerator** (e.g., installing `cargo-ndk`, `cargo-nextest`, `cargo-deny`, or `uniffi-bindgen` quickly on non-Nix CI runners), while Android ABI packaging remains governed by NDK r30/r31, `cargo-ndk`, and 16 KB ELF alignment checks.

---

## 6. Concrete Relevance & Actionable Recommendations for `developing-today/code`

1. **Keep Nix + Cloudflare R2 as the Primary Hermetic Path**: Do not replace Nix dev shells or `crane` + R2 CI caches with `cargo-binstall`. Nix enforces full transitive closure reproducibility (including C/Zig toolchains and `OpenBLAS`/`musl` sysroots) that binary-only fetchers cannot guarantee.
2. **Add `[package.metadata.binstall]` + Dual-Control Signing to Public Rust CLIs**: When `id`, `launchpad`, or Roc platform helper CLIs ship public GitHub Releases via `dist 0.34.0`, pair `dist`'s GitHub Artifact Attestations with `[package.metadata.binstall.signing]` (`algorithm = "minisign"` or `"ssh"` + `github-attestations = true`), pinning `cargo-binstall >= 1.31.0` in non-Nix quickstart docs.
3. **Use `cargo-binstall 1.31.0+` Strictly as an Out-of-Process CLI**: Never add `binstalk*` or `detect-targets` crates to `developing-today/code` `Cargo.toml` dependencies due to `cargo-binstall`'s `GPL-3.0-only` license.
4. **Enforce `cargo-binstall >= 1.31.0` Where Used in GitHub Actions**: Any non-Nix workflow using `cargo-binstall` should pin `>= 1.31.0` to inherit `CVE-2025-54368` ZIP central-directory validation (`#2730`), TUF root refresh (`#2928`), and self-upgrade attestation enforcement (`#2950`).

---

## 7. Newly Queued Related Items (Lane 3 Follow-Ups)

- **`jdx/mise` `2026.12.x` (`v2026.12.1`–`v2026.12.22`)**: Monorepo `--affected` lockfile attribution (`Cargo.lock`, `uv.lock`, `go.work`, `pnpm-lock.yaml`), static shims, Nix source builds, and Windows container daemons vs. Nix Flakes + `just`.
- **Meta `dotslash 0.5.9` Deep-Dive**: Content-addressed executable pointer files (`SHA-256`/`BLAKE3`), HTTP/S3/R2 provider fetchers, and offline cache semantics vs. Nix and `mise`.
- **Rust Post-Quantum Signing Crates (`rPGP` + `aws-lc-rs` + `ssh-key`)**: Adopting `RFC 9980` ML-DSA/SLH-DSA and OpenSSH `10.6` `ssh-mldsa44-ed25519` verification inside `id` and `fleet` artifact/update verifiers.

---

## 8. Primary Citations & Sibling Cross-Links

### Primary External Sources

- [`cargo-bins/cargo-binstall` GitHub Releases (`v1.31.0`, Dec 20, 2026)](https://github.com/cargo-bins/cargo-binstall/releases)
- [`cargo-bins/cargo-binstall` `SIGNING.md` (Minisign 2.0, SSH PQ, OpenPGP, Sigstore, GitHub Attestations)](https://github.com/cargo-bins/cargo-binstall/blob/main/SIGNING.md)
- [`cargo-bins/cargo-binstall` `SUPPORT.md` (`cfg(binstall_version_at_least)`, `{ bin }`, URL templates)](https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md)
- [`cargo-bins/cargo-binstall` Issue `#1466` (Host ELF `glibc`/dynamic `musl` probing in `v1.29.0`)](https://github.com/cargo-bins/cargo-binstall/issues/1466)
- [`crates.io/crates/cargo-binstall` (`1.31.0` target matrix & install matrix)](https://crates.io/crates/cargo-binstall)
- [XERJ Live Registry Snapshot: `cargo-binstall 1.31.0` (Dec 26, 2026)](https://xerj.org/rust/cargo-binstall-prebuilt-binary-installer)
- [IETF RFC 9980: Post-Quantum Cryptography in OpenPGP (June 30, 2026)](https://datatracker.ietf.org/doc/rfc9980/) ([RFC Editor](https://www.rfc-editor.org/info/rfc9980/))
- [NVD `CVE-2025-54368` (ZIP Central-Directory Reconciliation)](https://nvd.nist.gov/vuln/detail/CVE-2025-54368) & [Astral `uv` Security Advisory](https://astral.sh/blog/uv-security-advisory-cve-2025-54368)
- [`meta/dotslash` GitHub Releases (`v0.5.9`, Apr 9, 2026)](https://github.com/facebook/dotslash/releases) & [Homebrew `dotslash` Formula](https://formulae.brew.sh/formula/dotslash)
- [`jdx/mise` GitHub Releases (`v2026.12.22`, Dec 30, 2026)](https://github.com/jdx/mise/releases) & [YADOC `mise 2026.12.1` Release Summary](https://rwatcher.yadoc.fr/components/85c3a1f7-4c9a-4166-900c-0eb1ca8bd6c9/99e6fbcd-ee84-44df-bd51-b87fb755e126)

### Sibling Cross-Links (`doc/living/research-catalog/languages-apps-runtimes/`)

- [`dist` (`axodotdev/cargo-dist`, `0.29.0`–`0.34.0`) vs. Nix + Cloudflare R2](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)
- [Layered Rust Supply-Chain CI: `cargo-deny 0.22.3`, Selective `cargo-vet`, and `cargo-auditable`](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)
- [`crane 0.21`–`0.24.0`: Nix Incremental Rust Builds, `buildDepsOnly`, `use_zstd`, and Hakari R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [`musl 1.2.5`–`1.2.6` vs. `glibc 2.44`: CVEs, `crt-static`, and `dlopen` Boundaries](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
- [`cargo-zigbuild 0.20`–`0.25`: Rust Cross-Compilation, `glibc` Pinning, and macOS `universal2`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [`cargo-xwin 0.21`–`0.24.2`: Rust Windows MSVC Cross-Compilation vs. `cargo-zigbuild`](./cargo-xwin-021-to-0242-2026-rust-windows-msvc-cross-compilation-clang-cl-sysroot-cmake-ninja-and-vs-cargo-zigbuild-for-developing-today-code-2026.md)
