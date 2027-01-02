# Lix 2.93–2.96 ("Bingsu") & Snix (Rust Nix) (2025–2026): Cap'n'Proto RPC, KJ Async, the Oct 13, 2026 Daemon Security Floor, and Evaluation vs. CppNix 2.36.1 for `developing-today/code` & R2 Binary Cache

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `research-library-lane3-b206-v1`
- **Status**: `r2` deep-dive research article (strictly additive; `Refs #20785`)
- **Date**: 2026-12-31
- **Repository Baseline**: `developing-today/code` (`origin/main` @ `740027eb6414f2c5412d8298c92e1d685588f510`)

## Executive Summary

By late December 2026, the Nix implementation landscape has diverged into three distinct engineering tracks that directly affect reproducible Rust/Zig/Android CI, multi-user homelab build hosts, and Cloudflare R2 binary cache pipelines in `developing-today/code`:

1. **Lix (`2.93` → `2.96` "Bingsu")**: A correctness- and maintainability-focused C++/Rust implementation that has replaced legacy synchronous daemon internals with the **KJ async runtime** (`2.93`), migrated daemon IPC toward **Cap'n'Proto RPC** (`2.94`–`2.96`), parallelized `nix store sign`, dropped default substituter `connect-timeout` from `300s` to `5s`, removed CA derivations and `builtins.fetchClosure` (`2.95`), and tightened language anti-features.
2. **Snix (Rust Nix)**: Forked from Tvix in March 2025 ([Announcing Snix](https://snix.dev/blog/announcing-snix/)), Snix is a modular, pure-Rust re-implementation comprising a Nix evaluator, content-addressed `castore`, gRPC store protocol (`nixos.snix.store`), and a shared `nix-language-test-suite`. It is an architectural watch-target for zero-C++ store/CAS tooling and custom Rust build services, not yet a drop-in replacement for full nixpkgs/flake CI.
3. **Upstream CppNix (`2.36.1`)**: Upstream Nix remains the broadest ecosystem baseline (stable `2.36.1` as of December 13, 2026; [Nix (package manager)](<https://en.wikipedia.org/wiki/Nix_(package_manager)>)), retaining experimental CA-derivation work and `fetch-closure`.

Most urgently for operations, the **October 13, 2026 Nix/Lix security advisory** ([LinuxSecurity, Oct 14, 2026](https://linuxsecurity.com/features/privilege-escalation-linux-build-services-nix-lix)) disclosed two critical vulnerabilities affecting multi-user daemons, shared build hosts, and CI PR runners: an unprivileged store-repair race/alteration vector enabling privilege escalation or store poisoning, and an out-of-bounds memory access during untrusted evaluation. Any multi-user build host or CI runner running Lix **must enforce the patched floor of `2.94.3`, `2.95.4`, or `2.96.0+`** (`2.93` and older are affected and EOL), and CppNix hosts must avoid EOL `2.29`/`2.32`/`2.33` branches.

---

## 1. Lix Release Progression (`2.93` through `2.96` "Bingsu")

Lix's 2025–2026 release cadence demonstrates a systematic re-architecture of the legacy C++ daemon and evaluator without breaking standard Nixpkgs/flake workflows:

| Release        | Codename & Date                                                                    | Runtime / IPC Architecture                                                                               | Operational & CI Highlights                                                                                                                                                                                                                                                                    | Language / Feature Policy                                                                                                                                                                                                                                                                                                                                                                                                          |
| :------------- | :--------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Lix `2.93`** | "Bici Bici" ([May 6, 2025](https://lix.systems/blog/2025-05-06-lix-2.93-release/)) | Integrated **KJ async runtime**; replaced buggy macOS `poll(2)` daemon close-monitoring with `kqueue(2)` | Default `connect-timeout` lowered `300s` → `5s`; parallel `nix store sign` thread pool; `nix store diff-closures --json`; unconditional `post-build-hook` logs; **eBPF USDT/dtrace probes**; `lix` custom subcommands (`lix-custom-sub-commands`); `IN_NIX_SHELL=impure`/`pure` in `nix shell` | Deprecated CR/CRLF line endings; **now EOL and vulnerable to Oct 2026 CVEs**                                                                                                                                                                                                                                                                                                                                                       |
| **Lix `2.94`** | "Açaí na tigela" ([Lix Blog](https://lix.systems/blog/))                           | Began **Cap'n'Proto RPC** runtime integration for daemon IPC                                             | Hardened daemon/IPC boundary; security maintenance branch                                                                                                                                                                                                                                      | Patched security floor: **`2.94.3+`**                                                                                                                                                                                                                                                                                                                                                                                              |
| **Lix `2.95`** | "Kakigōri" ([Mar 25, 2026](https://lix.systems/blog/2026-03-25-lix-2.95-release/)) | Continued Cap'n'Proto RPC migration                                                                      | Daemon cache directory moved `/root/.cache/nix` → `/var/cache/nix` (honors systemd `CacheDirectory`); cleaner host-daemon filesystem hygiene                                                                                                                                                   | **Removed `fetch-closure` / `builtins.fetchClosure`** (following CA-derivation removal); deprecated `broken-string-indentation`, `broken-string-escape`, `floating-without-zero`, `rec-set-merges`, `rec-set-dynamic-attrs`, `or-as-identifier`, `tokens-no-whitespace`, expanded `shadow-internal-symbols` (`null`/`true`/`false`); promoted `ancient-let` and `rec-set-overrides` to parser errors. Patched floor: **`2.95.4+`** |
| **Lix `2.96`** | "Bingsu" ([Oct 13, 2026](https://lix.systems/blog/))                               | Continued **Cap'n'Proto RPC** & **Rust integration**                                                     | 7th major release; ships with Oct 13, 2026 security fixes, improved debugger support, and QoL refinements                                                                                                                                                                                      | Current recommended Lix baseline (`2.96.0+`)                                                                                                                                                                                                                                                                                                                                                                                       |

### Why Lix `2.93`–`2.96` Changes Matter for `developing-today/code`

- **Cloudflare R2 Binary Cache Resilience (`connect-timeout` `300s` → `5s` + Parallel `nix store sign`)**: When a developer laptop is offline, behind a captive portal, or hitting a transient R2 edge blip, legacy `300s` connect timeouts stalled local builds for five minutes per substituter. Lix's `5s` default fails over to local builds rapidly. On the publishing side, parallelized `nix store sign` (matching `nix store copy-sigs`) removes a single-threaded signing bottleneck when pushing large Rust/Crane closures to R2 (see [Crane 0.21–0.24.0 Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)).
- **Machine-Readable Closure Diffing (`nix store diff-closures --json`)**: Enables automated CI size-regression gates and dependency-graph diffing for Rust (`cargo-dist`, `crane`), Python (`uv`/`PyO3`), and glibc closures without scraping ANSI tables.
- **Unconditional `post-build-hook` Logging**: Directly improves debuggability of R2 upload hooks in CI and homelab builders when signing or uploading NARs fails silently.
- **eBPF USDT / dtrace Probes & macOS `kqueue(2)` Fix**: Native USDT probes pair cleanly with `blazesym` symbolication workflows (see [Blazesym 0.2.7 & Nix debuginfod Symbolication](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)) for profiling evaluator hotspots on Linux builders, while the `kqueue(2)` fix eliminates orphaned macOS `nix-daemon` build processes after `Ctrl-C`.
- **Systemd `CacheDirectory` (`/var/cache/nix`)**: Aligns multi-user Linux build nodes with immutable/ephemeral root filesystems and standard systemd unit sandboxing, avoiding writes into `/root/.cache/nix`.
- **Strict Language Hygiene**: Lix `2.95+`'s parser errors on `ancient-let` and `rec-set-overrides` and deprecation of `or-as-identifier` / `rec-set-merges` / `shadow-internal-symbols` act as an early linter for `developing-today/code` flake expressions before drift accumulates.

---

## 2. The October 13, 2026 Nix/Lix Daemon Security Floor

The [October 13, 2026 Nix/Lix security disclosure](https://linuxsecurity.com/features/privilege-escalation-linux-build-services-nix-lix) is a hard operational boundary for any multi-user Nix/Lix deployment (shared Threadripper homelab builders, GitHub Actions self-hosted runners, or PR preview builders):

1. **Unprivileged Repair Store-Alteration / Privilege Escalation**: An unprivileged client issuing a repair request could trigger premature store path alteration, exposing shared multi-user daemons to store poisoning and privilege escalation.
2. **Out-of-Bounds Memory Access on Untrusted Evaluation**: Crafted expressions evaluated during PR/CI checks could trigger out-of-bounds memory access in the evaluator process.

### Mandatory Fleet Policy

- **Minimum Lix versions**: **`2.94.3`**, **`2.95.4`**, or **`2.96.0+`**. Immediately retire any host or container image pinned to `Lix 2.93` or earlier (affected and EOL).
- **Upstream CppNix hosts**: Upgrade off unsupported `2.29`, `2.32`, and `2.33` branches toward current supported releases (stable **`2.36.1`** as of Dec 13, 2026).
- **Runner Isolation**: Never grant untrusted PR jobs `trusted-users` daemon access; combine patched daemon floors with isolated ephemeral build sandboxes and signed R2 cache writes restricted to protected branches.

---

## 3. Snix (Rust Nix): Architecture & Role in 2026

Announced on March 16, 2025 ([Announcing Snix](https://snix.dev/blog/announcing-snix/), repository mirror at [`git.snix.dev/GavBog/snix`](https://git.snix.dev/GavBog/snix)), **Snix** is a community fork of **Tvix** out of the TVL monorepo designed to unblock contributor onboarding, CI stability, and independent architecture decisions for a modular **Rust re-implementation of Nix**.

### Core Architectural Components

- **`snix-eval` & `nix-language-test-suite`**: A bytecode-compiled Rust Nix evaluator validated against a standalone, implementation-independent language test suite.
- **`snix-castore`**: A content-addressed directory and blob storage model (distinct from traditional NAR-only store assumptions) designed for fine-grained deduplication and lazy remote mounting.
- **`snix-store` (`nixos.snix.store` gRPC protocol)**: A typed gRPC store service replacing the ad-hoc legacy `nix-daemon` wire protocol, enabling composable remote builders, virtual filesystems, and cloud-backed caches.

### Practical Assessment vs. Lix & CppNix

| Dimension                           | Lix (`2.96` "Bingsu")                                                                   | CppNix (`2.36.1`)                        | Snix (Rust Nix)                                                                    |
| :---------------------------------- | :-------------------------------------------------------------------------------------- | :--------------------------------------- | :--------------------------------------------------------------------------------- |
| **Implementation Language**         | C++20 + KJ async + Cap'n'Proto RPC + incremental Rust                                   | C++                                      | Pure Rust (`castore`, gRPC `nixos.snix.store`, `snix-eval`)                        |
| **Drop-in Nixpkgs / Flake CI**      | Yes (primary target; strict anti-feature hygiene)                                       | Yes (upstream reference)                 | Partial / experimental; best for targeted eval & CAS tooling                       |
| **CA Derivations / `fetchClosure`** | Removed in `2.95` (deliberate scope cut for maintainability)                            | Experimental support retained            | Native content-addressed `castore` architecture from the ground up                 |
| **Daemon Wire Protocol**            | Transitioning to Cap'n'Proto RPC (`2.94`–`2.96`)                                        | Legacy Nix daemon protocol               | Typed gRPC (`nixos.snix.store`)                                                    |
| **Observability & Ops**             | eBPF USDT/dtrace probes, `diff-closures --json`, `/var/cache/nix`, `5s` connect timeout | Standard Nix CLI/daemon                  | Rust tracing/gRPC ecosystem                                                        |
| **Fit for `developing-today/code`** | **Recommended primary daemon/CLI** on Linux & macOS CI/dev hosts (floor `2.96.0+`)      | Compatibility matrix verification target | **Watch / prototype target** for future Rust-native R2 CAS & remote store services |

---

## 4. Concrete Recommendations for `developing-today/code`

1. **Standardize Dev & CI Hosts on Lix `2.96.0+` (Hard Floor `2.94.3`/`2.95.4`/`2.96.0+`)**: Pin Lix `2.96+` across GitHub Actions, devcontainers, and homelab Linux builders to capture the Oct 13, 2026 security fixes, `5s` R2 substituter failover, parallel `nix store sign`, and `/var/cache/nix` systemd hygiene. Keep one lightweight CppNix `2.36.1` compatibility check in CI if external contributors use upstream Nix.
2. **Audit Flakes Against Lix `2.95+` Removals**: Confirm no `developing-today/code` flake or helper script depends on `builtins.fetchClosure`, CA derivations, `ancient-let`, `rec-set-overrides`, or CRLF-encoded `.nix` files.
3. **Wire `nix store diff-closures --json` into Release & Toolchain Gates**: Emit structured closure-size and dependency diffs on PRs touching Rust/Crane (`crane`), Python (`uv`/`PyO3`), or `glibc` inputs (see [Astral Rust/Python Toolchain & PyO3 Nix CI](./astral-rust-python-toolchain-2025-2026-ty-10-ga-lsp-uv-01317-pep751-pylock-vs-uvlock-and-pyo3-nix-ci-for-developing-today-code-2026.md) and [glibc 2.43–2.44 Dynamic Linker Breakthroughs](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)).
4. **Track `snix-castore` for Future R2 Deduplication**: Keep Snix on the quarterly architecture watch list rather than migrating production flakes today; its `castore` + gRPC design is the cleanest reference if `developing-today/code` later builds a Rust-native chunked artifact cache alongside `cargo-binstall` / `dotslash` / `cargo-dist` (see [cargo-binstall 1.29–1.31 vs. DotSlash, Mise & Nix](./cargo-binstall-129-to-131-dec-2026-post-quantum-signing-github-attestations-tuf-zip-hardening-glibc236-probing-and-vs-dotslash-mise-nix-r2-for-developing-today-code-2026.md) and [cargo-dist 0.29–0.34 vs. Nix](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md)).

---

## References

- [Lix News & Blog (Lix `2.96` "Bingsu" & `2.94` "Açaí na tigela")](https://lix.systems/blog/)
- [Lix `2.95` "Kakigōri" Release Announcement (Mar 25, 2026)](https://lix.systems/blog/2026-03-25-lix-2.95-release/)
- [Lix `2.93` "Bici Bici" Release Announcement (May 6, 2025)](https://lix.systems/blog/2025-05-06-lix-2.93-release/)
- [Privilege Escalation in Linux Build Services: Nix & Lix Oct 13, 2026 Security Advisory (LinuxSecurity, Oct 14, 2026)](https://linuxsecurity.com/features/privilege-escalation-linux-build-services-nix-lix)
- [Announcing Snix (Mar 16, 2025)](https://snix.dev/blog/announcing-snix/)
- [Snix Source Repository (`git.snix.dev/GavBog/snix`)](https://git.snix.dev/GavBog/snix)
- [Nix (package manager) — Upstream CppNix `2.36.1` Stable Release Reference](<https://en.wikipedia.org/wiki/Nix_(package_manager)>)
