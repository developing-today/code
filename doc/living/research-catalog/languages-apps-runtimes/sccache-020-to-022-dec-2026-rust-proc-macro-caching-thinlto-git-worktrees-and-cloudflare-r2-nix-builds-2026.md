# `sccache` `0.20.0` → `0.22.0` (Dec 24, 2026): Rust Proc-Macro Caching, ThinLTO Codegen, Git Worktree Sharing, and Cloudflare R2 / Nix Builds for `developing-today/code`

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`mozilla/sccache` GitHub Releases (`0.20.0` → `0.22.0`, Dec 24, 2026)](https://github.com/mozilla/sccache/releases)
  - [`sccache` Configuration Reference (Cloudflare R2, `SCCACHE_SKIP_CACHE_CHECK`, Zstd, Timeouts)](https://github.com/mozilla/sccache/blob/main/docs/Configuration.md?plain=1)
  - [`sccache` S3 / Cloudflare R2 Backend Guide](https://github.com/mozilla/sccache/blob/main/docs/S3.md)
  - [`mozilla/sccache#2595` — `SCCACHE_BASEDIRS` support for Git worktree & AI coding workflows](https://github.com/mozilla/sccache/issues/2595)
  - [`sccache` on PyPI (`0.16.0` baseline & Nix flake overlay docs)](https://pypi.org/project/sccache/) and [`sccache 0.22.0` on Docs.rs](https://docs.rs/crate/sccache/latest)
  - [Un-sandboxing `sccache` with `SCCACHE_BASEDIRS` & Direct Mode Benchmarks (Aug 2026)](https://badumbatish.github.io/posts/wa_sandbox_build_sccache)

## 1. Executive Framing: Why `sccache 0.22.0` Changes the Math for Rust Monorepos & Parallel Worktrees

Historically, `sccache` had two sharp pain points for Rust workspaces like `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, `ROC Arcade`) and multi-worktree / AI-agent workflows:

1. **Linker-invoking Rust crates were uncacheable**: Any crate invoking the system linker (`bin`, `dylib`, `cdylib`, and critically **`proc-macro`** crates like `serde_derive`, `tokio-macros`, `async-trait`, `clap_derive`, `strum_macros`) bypassed the cache on every fresh checkout or CI runner.
2. **Dynamic Git worktrees missed cache without static path lists**: Sharing compilation hits across parallel Git worktrees (e.g., `.worktrees/<branch>` or ephemeral agent checkouts) required manually maintaining every absolute path in `SCCACHE_BASEDIRS`.

Across `0.20.0`, `0.21.0`, and **`0.22.0` (Dec 24, 2026)**, Mozilla removed both bottlenecks while adding ThinLTO codegen caching, fixing multi-level remote cache rate-limiting, and patching 10 security advisories in `sccache-dist`.

## 2. Release Evolution (`0.20.0` → `0.22.0`, 2026)

| Release                       | Key Architectural & Performance Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| :---------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.20.0`**                  | Official release binaries built with **PGO (Profile-Guided Optimization)**; substantially less redundant work on C/C++ and Rust cache hits; client-side mode eliminated per-write latency; Rust caching across checkouts (`SCCACHE_BASEDIRS`); working Windows preprocessor cache; cache-key correctness fixes.                                                                                                                                                                                                                                                                                                                                                                      |
| **`0.21.0`**                  | **ThinLTO codegen caching** at link time; GCS fallback bucket support; per-compile `SCCACHE_BASEDIRS` overrides (allowing one long-lived daemon to serve multiple checkout roots); fixed long-lived server stall; stopped leaking `sccache` log lines onto compiler `stderr`.                                                                                                                                                                                                                                                                                                                                                                                                        |
| **`0.22.0`** _(Dec 24, 2026)_ | **Opt-in Rust proc-macro caching** (`SCCACHE_CACHE_PROC_MACROS=1`, `#3135`); **automatic Git worktree root stripping** (`SCCACHE_BASEDIRS_GIT_ROOT`, `#3136`); `.d` dependency file root-marker rewriting (`#3087`, bumps C/C++ cache version); **multi-level cache single-check fix** (`#3122`, `#3101`); **10 security advisories fixed** (primarily `sccache-dist`) + credential scrubbing from logs/errors; `SCCACHE_ERROR_LOG_MAX_SIZE` rotation (`#2925`); `CARGO_TRIM_PATHS_*` excluded from Rust hash key (`#3114`); S3 Express One Zone (`--x-s3`, `#2902`); Emscripten `clang -Xclang -iwithsysroot` support (`#3119`); 1x instead of 3x Clang detection spawns (`#3146`). |

## 3. Core Technical Mechanisms & Design Trade-Offs

### 3.1 Rust Proc-Macro Caching (`SCCACHE_CACHE_PROC_MACROS=1`, `#3135`)

- **How it works**: `sccache 0.22.0` hashes the linker binary's contents into the cache key so `proc-macro` `.so`/`.dylib`/`.dll` artifacts can be stored and restored safely across builds.
- **Measured Impact (upstream Firefox benchmark)**: In a Firefox build where every non-proc-macro crate hit cache, the **59 proc-macro crates still consumed ~180 CPU-seconds** uncached—precisely the bottleneck `SCCACHE_CACHE_PROC_MACROS=1` eliminates.
- **Why it is opt-in (ABI / libc risk)**: Whatever the linker pulls dynamically from the host system (such as system `libc` / `libstdc++`) is **not** hashed into the key. Enabling it is safe inside **hermetic Nix shells / pinned Docker/CI images** where `glibc` and linker paths are fixed, but risky when sharing a single remote bucket across heterogeneous Linux distros with different `glibc` versions.

### 3.2 Git Worktrees & Sandboxed Checkouts (`SCCACHE_BASEDIRS_GIT_ROOT`, `#3136` & `#3087`)

- **Problem**: As documented in [`mozilla/sccache#2595`](https://github.com/mozilla/sccache/issues/2595), AI coding agents and parallel feature branches create ephemeral worktrees under `.worktrees/<branch>` or UUID paths; static `SCCACHE_BASEDIRS` lists break immediately.
- **`0.22.0` Solution**: `SCCACHE_BASEDIRS_GIT_ROOT` strips the enclosing Git working-tree root automatically for C/C++ compiles, while `#3087` stores `.d` dependency files with a root marker and rewrites them to the restoring checkout's root on cache hit (preventing stale cross-checkout `.d` paths). Note that `#3087` intentionally bumps the C/C++ cache version, causing a one-time cold C/C++ cache on upgrade.
- **Env-Var Hygiene**: In `#3114`, `CARGO_TRIM_PATHS_*` is excluded from the Rust hash key because `rustc` does not read it; teams using `devenv`/Nix should still audit injected `CARGO_*` variables (e.g., per-project `CARGO_INSTALL_ROOT`) that can silently fragment Rust cache keys.

### 3.3 Direct Mode, Allocator & Multi-Level Cache Performance

- **Multi-Level Remote Cache (`#3122`)**: Before `0.22.0`, `sccache` issued a capability check before every write on remote tiers (2 extra requests per compile to the same `.sccache_check` object), triggering GCS per-object 429 rate limits and flipping remote caches read-only. `0.22.0` checks each tier once, and `SCCACHE_SKIP_CACHE_CHECK=1` can skip `.sccache_check` probes entirely in CI.
- **Direct Mode & Allocator Caveats (third-party Aug 2026 benchmark)**: In an independent benchmark on a large C++ repository (`Ada`) with sandboxed builds (`https://badumbatish.github.io/posts/wa_sandbox_build_sccache`), true build time dropped from **155s (no sccache) → 53s (non-direct mode) → 20s (direct mode)**, and further after avoiding musl's single-global-lock allocator (`glibc` or `mimalloc` without THP/fork hazards). Takeaway: prefer **glibc-linked or PGO release binaries** over generic musl static binaries when running high-concurrency local daemons.

## 4. Failure Modes & Security Guardrails

1. **Incremental Compilation Incompatibility**: Cargo's default debug `CARGO_INCREMENTAL=1` disables `sccache` for workspace members and path dependencies; CI and multi-worktree shells must set `CARGO_INCREMENTAL=0` alongside `RUSTC_WRAPPER=sccache`.
2. **Stale Clang Config Directories (`#3143`)**: `0.22.0` intentionally refuses to cache Clang invocations using `--config-user-dir` or `--config-system-dir` because `sccache` does not hash config files inside those directories.
3. **`sccache-dist` Security Surface**: `0.22.0` fixes **10 advisories** mostly in `sccache-dist` and scrubs credentials from error logs; any distributed compilation setup must upgrade immediately, and local/CI setups should cap logs with `SCCACHE_ERROR_LOG_MAX_SIZE`.
4. **Slow Remote Backend Stalls**: Set `SCCACHE_CACHE_READ_TIMEOUT_SECS` (default `60`, recommend `5–10` in CI) so transient R2/S3 latency degrades gracefully to local compilation rather than stalling runners.

## 5. Cloudflare R2 & Nix Integration for `developing-today/code`

`sccache` complements our **Cloudflare R2 Nix binary cache** (`nix-lix-and-cloudflare-r2-binary-cache-2026.md`) at a finer granularity: Nix caches whole-derivation outputs, whereas `sccache 0.22.0` caches individual Rust crates (now including **proc-macros** and **ThinLTO codegen**) and C/C++/Emscripten object files across active development branches and agent worktrees.

- **Verified Cloudflare R2 Environment Configuration** (`docs/Configuration.md` & `docs/S3.md`):
  - `SCCACHE_BUCKET=<r2-bucket-name>`
  - `SCCACHE_ENDPOINT=https://<ACCOUNT_ID>.r2.cloudflarestorage.com` (must include `https://`)
  - `SCCACHE_REGION=auto`
  - `SCCACHE_CACHE_ZSTD_LEVEL=3` (tunable `1–22`)
  - `SCCACHE_SKIP_CACHE_CHECK=1` and `SCCACHE_CACHE_READ_TIMEOUT_SECS=10` (for CI resilience)
  - `SCCACHE_CACHE_PROC_MACROS=1` (safe inside our pinned Nix `devShell` where `glibc` and linker inputs are hermetic)
  - `SCCACHE_BASEDIRS_GIT_ROOT=1` + `CARGO_INCREMENTAL=0`
- **Nix Delivery**: Pin `mozilla/sccache` via its upstream Nix flake overlay (`github:mozilla/sccache`) until `nixpkgs` advances to `0.22.0` (avoiding the older `0.16.x`/`0.18.x` releases that lack proc-macro, ThinLTO, and worktree caching).
- **Wasm & Android Relevance**: `0.22.0`'s Emscripten `clang -Xclang -iwithsysroot` fix (`#3119`) and ThinLTO caching (`0.21.0`) directly benefit C/C++ Wasm and Android NDK (`cargo-ndk`) native dependencies in `id` and `ROC Arcade`.

## 6. Related Catalog Notes

- [Nix, Lix, and Cloudflare R2 Binary Cache](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)
- [`mold` 3.0.0 Rust Rewrite, SFrame v3, Android APS2, and `wild` Linker Comparison](./mold-300-rust-rewrite-sframe-v3-android-aps2-asplos27-and-wild-oct-2026-comparison-2026.md)
- [`cargo-pgo` and LLVM BOLT for Rust: Profile-Guided Post-Link Optimization & CI Trade-Offs](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [`cargo-nextest` 0.9.152: Process Isolation, Record/Replay, Perfetto, and RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [Rust 1.101 (Dec 2026) Release Audit: Stabilizations, ABI, Cargo, and Migration for `id`, `Fleet`, and `Roc`](./rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
- [Rust `musl` Static Linking, `mimalloc` Allocator, and `cargo-auditable` Supply-Chain Builds](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
