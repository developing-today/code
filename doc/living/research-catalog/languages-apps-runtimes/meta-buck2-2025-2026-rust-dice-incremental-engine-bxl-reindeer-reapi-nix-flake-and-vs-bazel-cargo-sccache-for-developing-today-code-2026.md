# Meta Buck2 (2025–2026): Rust DICE Incremental Engine, Starlark BXL, `reindeer`, REAPI Remote Execution, and Trade-offs vs. Bazel, Cargo + `sccache`, and Nix

- **Category**: `languages-apps-runtimes` (Research Library Lane 3)
- **Status**: `completed`
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-03-30`
- **Issue Reference**: `Refs #20785`
- **Applies To**: `developing-today/code` monorepo, `id` (Rust/Android), `Fleet`, `Launchpad`, `Roc`, Nix + Cloudflare R2 CI

## 1. Executive Summary

**Buck2** ([meta/buck2](https://github.com/meta/buck2), dual-licensed MIT / Apache-2.0) is Meta's ground-up Rust rewrite of its original Java-based Buck build system. Designed for large polyglot monorepos (Rust, C/C++, Python, Java/Kotlin, Go, OCaml), Buck2 replaces Buck1's phased build pipeline with a single unified incremental computation graph—**DICE (Dynamic Incremental Computation Engine)**—and moves all language rules out of the core binary into **Starlark** (using **Transitive Sets** and **BXL** build-extension scripts).

Key verified 2025–2026 characteristics:

1. **Speed & Critical-Path Scheduling**: Meta reports Buck2 is **up to 2x faster than Buck1 in practice** due to DICE's fine-grained incremental invalidation, single-phase unified graph evaluation, and Rust daemon overhead.
2. **Hermeticity via Remote Execution (REAPI)**: Buck2 enforces strict input declaration when paired with Remote Execution—compatible with the Bazel Remote Execution API (REAPI) across open-source and managed backends including **BuildBarn, BuildBuddy, EngFlow, and NativeLink**.
3. **Rust-First Bootstrap & `reindeer`**: Third-party Rust crates are mapped from Cargo lockfiles into Buck2 targets via `reindeer --third-party-dir ... buckify`, enabling fine-grained per-crate remote caching and polyglot Rust/C++/Kotlin builds.
4. **Source Build & Nix Reality (2026)**: Prebuilt binaries ship bi-monthly via `install.sh` / `dotslash` (Linux, macOS, Windows x86_64/aarch64 `.zst`), while building Buck2 from source still requires a **pinned nightly Rust toolchain** (e.g., `nightly-2026-09-24`), `RUSTFLAGS="--cfg tokio_unstable"`, and `protoc`. The repo ships a `flake.nix` dev shell (`nix develop`), though an official first-party `nix build .#buck2` package does not yet exist in the Buck2 repo itself (users rely on `nixpkgs`'s `buck2` derivation).

**Bottom-line fit for `developing-today/code`**: Do **not** migrate `developing-today/code` off **Nix + Cargo + [`sccache`](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md) + [`cargo-nextest`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md) + [AGP 9.5–9.6 / Gradle](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)** right now. Buck2's ecosystem outside Meta remains thinner than Bazel's (especially for Android/Gradle parity and non-Meta languages like Roc/Zig), and its payoff only overtakes maintenance cost once a monorepo hits deep polyglot C++/Rust/Kotlin build-graph bottlenecks requiring remote execution clusters.

## 2. Architecture & Core Design

### 2.1 DICE (Dynamic Incremental Computation Engine)

Unlike Buck1 or traditional multi-phase build tools that separate loading, configuration, analysis, and execution into coarse barriers, Buck2 models every build computation—parsing `BUCK` files, resolving configurations, computing Starlark providers, and scheduling actions—as nodes in **DICE**, a single unified demand-driven incremental graph (conceptually aligned with Build Systems à la Carte / Salsa). When a file changes, DICE invalidates only affected graph edges and schedules the critical path immediately.

### 2.2 Starlark Prelude, Transitive Sets & BXL

- **Rule Isolation**: All language rules live in Starlark (`prelude`) rather than compiled into the Buck2 core, making custom language toolchains (e.g., Rust + C++ FFI, or theoretical Roc/Zig rules) first-class citizens without forking the build binary.
- **Transitive Sets (`tset`)**: Memory-efficient DAG structures for propagating transitive compiler flags, include paths, and link inputs across deep dependency trees without quadratic Starlark list copying ([buck2.build/docs/rule_authors/transitive_sets](https://buck2.build/docs/rule_authors/transitive_sets/)).
- **BXL (Buck Extension Language)**: Starlark-based scripting interface for inspecting the configured build graph, generating IDE project files (`rust-project.json` for `rust-analyzer`), running custom dependency audits, and integrating external tooling.

### 2.3 Remote Execution (REAPI) & Distribution

- **REAPI Compatibility**: Buck2 speaks Meta's RE protocol with REAPI compatibility, allowing external teams to plug into **NativeLink** (Rust REAPI backend), **BuildBarn**, **BuildBuddy**, or **EngFlow**.
- **Deferred Materialization**: When using remote execution, intermediate artifacts stay in the remote CAS (Content-Addressable Storage) and are materialized locally only when requested—dramatically cutting local disk I/O on large builds.
- **`dotslash` Distribution**: Meta publishes bi-monthly Buck2 release binaries consumable via a single checked-in `dotslash` JSON descriptor that fetches and caches the exact OS/arch binary automatically.

## 3. Design Trade-offs & Failure Modes

| Dimension                               | Strength                                                                 | Verified Constraint / Failure Mode                                                                                                                                                                                                                                                                                                                                          |
| :-------------------------------------- | :----------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ecosystem & Language Rules**          | Strong first-party Rust and C/C++ support; clean Starlark rule authoring | **Thinner outside Meta**: As independent 2026 evaluations ([Hermetiq, Feb 2026](https://www.hermetiq.com/blog/bazel-vs-buck2-vs-pants)) note, Buck2 has fewer external production deployments, less third-party documentation, and narrower ready-made language coverage than Bazel (no turnkey Roc/Zig rules, and Meta-divergent internal test runners tracked in `#161`). |
| **Rust Dependency Bridge (`reindeer`)** | Enables per-crate remote caching and unified Rust+C++ graphs             | **Dual-manifest tax**: Teams must maintain `Cargo.toml`/`Cargo.lock` alongside generated Buck targets (`reindeer buckify`), and non-standard `build.rs` scripts or proc-macros require explicit fixup rules for hermetic REAPI execution.                                                                                                                                   |
| **Source Compilation & Nix**            | Ships a `flake.nix` dev shell and `.envrc`                               | **Nightly Rust + `tokio_unstable`**: Building Buck2 from source requires pinned nightly Rust (e.g., `nightly-2026-09-24`), `--cfg tokio_unstable`, and `protoc`; no official `nix build .#buck2` output exists in the upstream flake yet.                                                                                                                                   |
| **Hermeticity Enforcement**             | Catches undeclared headers/inputs immediately under Remote Execution     | **Local-only trap**: Without Remote Execution enabled, local filesystem leaks can still slip through until CI turns on REAPI, creating an upfront migration cliff.                                                                                                                                                                                                          |
| **Android / Mobile Tooling**            | Meta uses Buck2 internally for massive Android/iOS apps                  | **Open-source gap**: External Android teams face steeper setup than AGP/Gradle (or even Bazel's `rules_android`), especially for Jetpack Compose, R8/Baseline Profiles, and UniFFI/Kotlin glue.                                                                                                                                                                             |

_Fact vs. Inference_: Meta's "up to 2x faster than Buck1" figure is a vendor-reported benchmark from `meta/buck2`'s README (no independent 2026 cross-repo Rust/Android benchmark suite comparing Buck2 vs. Cargo+`sccache` is published in `meta/buck2`). Toolchain requirements (`nightly-2026-09-24`, `--cfg tokio_unstable`, `reindeer`, `flake.nix` status, REAPI backends) are verified directly from `buck2.build` and `github.com/meta/buck2`.

## 4. Comparison Matrix: Buck2 vs. Bazel vs. Cargo + `sccache` + Nix

| System                                                                                                                                                                                                                                                            | Core Engine                                             | Remote Exec / Cache                                                             | Rust / Android Ergonomics                                                               | Operational Overhead                                                | Best Fit in `developing-today/code`                                                                   |
| :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------ | :------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------- |
| **Meta Buck2**                                                                                                                                                                                                                                                    | Rust + DICE unified incremental graph + Starlark/BXL    | REAPI (NativeLink, BuildBarn, BuildBuddy, EngFlow)                              | Strong Rust/C++ via `reindeer`; thinner open-source Android rules                       | High (REAPI cluster + `reindeer` fixups + custom rules for Roc/Zig) | Future evaluation if polyglot Rust/C++/Kotlin builds outgrow Cargo + Nix                              |
| **Bazel**                                                                                                                                                                                                                                                         | Java/C++ Skyframe + Starlark                            | Most mature REAPI ecosystem (used by Cloudflare, Uber, Dropbox, Figma, Zipline) | Broadest polyglot rules (`rules_rust`, `rules_android`), steeper Starlark/JVM footprint | High (remote cache/RE cluster + `crate_universe` maintenance)       | Reference benchmark (notably Cloudflare moved large Rust projects from Cargo to Bazel for CI caching) |
| **Nix + Cargo + [`sccache`](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md) + [`cargo-nextest`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)** | Nix derivations + Cargo workspace + R2/Nix binary cache | Cloudflare R2 Nix binary cache + `sccache` (proc-macros, ThinLTO)               | Native Rust/Roc/Zig/Android (Gradle/AGP) zero-translation ergonomics                    | Low–Moderate (native upstream toolchains)                           | **Current optimal stack** for `developing-today/code`, `id`, `Fleet`, and `Launchpad`                 |

## 5. Concrete Relevance & Actionable Recommendations

1. **Stay on Nix + Cargo + `sccache` + [`cargo-hakari`](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md) + [`mold`](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md) Today**: Because `developing-today/code` spans Rust, Roc, Zig, and Android (`id`), migrating to Buck2 right now would force maintaining custom Starlark rules for Roc/Zig/Android while giving up native Cargo/Nix ergonomics.
2. **Track the Concrete Inflection Trigger**: Re-evaluate Buck2 + **NativeLink** (pure-Rust REAPI backend) only if/when monorepo CI clean-build times or cross-language Rust/C++/Kotlin rebuild cascades exceed what Cloudflare R2 Nix binary caching + `sccache 0.22` + `cargo-hakari` can absorb.
3. **Adopt Buck2's Architectural Lessons Locally**: Even without Buck2, preserve its core principles—hermetic Nix toolchains, pinned cross-compilers ([`cargo-zigbuild`](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)), feature unification (`cargo-hakari`), and isolated test execution (`cargo-nextest`).

## 6. Primary Sources & Related Catalog Entries

### Primary Sources

- [meta/buck2 on GitHub](https://github.com/meta/buck2) — Architecture overview, dual MIT/Apache-2.0 licensing, 2x vs. Buck1 claim, REAPI backends (BuildBarn, BuildBuddy, EngFlow, NativeLink), `dotslash` bi-monthly releases.
- [Installing Buck2 — buck2.build](https://buck2.build/docs/getting_started/install/) — `install.sh`, `nightly-2026-09-24` + `--cfg tokio_unstable` source build requirements, `flake.nix` status, `protoc`, and `reindeer buckify` bootstrap.
- [Bazel vs Buck2 vs Pants (Feb 2026) — Hermetiq](https://www.hermetiq.com/blog/bazel-vs-buck2-vs-pants) — Independent 2026 comparison of DICE, language coverage, and open-source REAPI maturity.
- [WeBazel — Companies Building with Bazel](https://www.webazel.dev/) — 2025–2026 enterprise adoption evidence including Cloudflare moving large Rust projects from Cargo to Bazel for CI caching and Figma's Nov 2026 Bazel fork.
- [meta/buck2 Issue #161 (Public Roadmap)](https://github.com/facebook/buck2/issues/161) — Upstream discussion of internal vs. open-source test-runner divergence, deferred materialization, and Android/iOS bridging.

### Related Catalog Entries

- [sccache 0.20–0.22 (Dec 2026): Rust Proc-Macro Caching, ThinLTO, Git Worktrees & Cloudflare R2 Nix Builds](./sccache-020-to-022-dec-2026-rust-proc-macro-caching-thinlto-git-worktrees-and-cloudflare-r2-nix-builds-2026.md)
- [cargo-hakari 0.9.39 & cargo-llvm-cov 0.9.1: Workspace-Hack Feature Unification, MC/DC & Nextest/sccache Hygiene](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)
- [cargo-nextest 0.9.152: Process Isolation, Record-Replay, Perfetto & RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [AGP 9.5–9.6 & Gradle 9.9.3–9.9.4 (Dec 2026) for `id` Android](./agp-95-to-96-and-gradle-993-to-994-dec-2026-kgp-250-split-ksp-decoupling-on-device-coverage-markdown-reports-and-memory-budgets-for-id-android-2026.md)
- [mold 3.1.0 (Dec 2026) Rust Linker vs. Wild & LLD](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)
- [cargo-zigbuild 0.20–0.25: Rust Cross-Compilation, glibc Pinning & Zig 0.15–0.16](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
