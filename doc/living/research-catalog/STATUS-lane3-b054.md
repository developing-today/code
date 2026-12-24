# Research Library Status — Lane 3 (`languages-apps-runtimes`) — Batch `b054`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b054`
- **Published At**: `2026-12-24T08:42:00Z`
- **Base Commit**: `e67842f07d16f90f7e0110f792ce56e93fec4eef`
- **Bundle**: `research-library-lane3-b054-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026` | Compilers, Languages & Host ABIs | `languages-apps-runtimes` | `r2` (new) | `2026-12-24` | `2027-06-24` | `roc-safe-compiler-ci-and-erased-callable-host-abi-starter`, `zig-016-to-017-dev-2026-refresh-...`, `wasmtime-component-model-wasi-03-async-and-jco-2026-refresh` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | `roc-lang/nightlies` (424 releases through Dec 22, 2026) ships **`ReleaseSafe` (`-safe`)** compiler builds that panic instead of silently corrupting memory on untrusted pure Roc code, while hosts migrated to the **6-argument erased-callable ABI** (`out_desc`) alongside Zig `0.17.0` (Oct 1, 2026). | Add CI gate verifying `-safe` builds and 6-arg erased-callable ABI on native + `wasm32 --opt=size`. |
| `rust-io-uring-compio-vs-monoio-and-tokio-late-2026` | Rust Async Runtimes & Performance Engineering | `languages-apps-runtimes` | `r2` (new) | `2026-12-24` | `2027-06-24` | `compio-v020-tokio-compat-and-thread-per-core-fleet-eval-starter`, `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026`, `openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **`compio` (`v0.19.2`–`v0.20.0-beta.2`, Dec 2026)** adds `io-compat-tokio` (`h2`/`tonic`/`tokio-rustls`), `AsyncFnOnce` dispatcher, UDP GSO/GRO (`compio-quic`), and `ProactorBuilder::drop_timeout`; Apache Iggy's migration cut P95/P99 by 23%–60% and P9999 by 57%–92% at 1,000 MB/s with `fsync`. | Benchmark `compio v0.20` vs. `tokio` on a `fleet` `fsync`-heavy relay microbenchmark. |
| `openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh` | Numerical Libraries, SIMD & ABI Boundaries | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `openblas-wasm128-and-gcc15-arm64-audit-starter`, `starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026`, `rust-io-uring-compio-vs-monoio-and-tokio-late-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | OpenBLAS `0.3.29`–`0.3.32` adds dedicated `WASM`/`WASM128_GENERIC`, works around a serious **GCC 15 ARM64 `DDOT` miscompilation**, fixes Neoverse V1/SVE `GEMV` & non-SME `STRMM`/`SSYMM`, adds Neoverse V3 autodetection & N2 `SHGEMM`, and fixes C-fallback `CDOT`/`ZDOT` ABI + concurrent `SYRK`. | Audit Nix `aarch64-linux` GCC 15 derivations for the OpenBLAS `0.3.32` `DDOT` patch. |

## Starter Drafts Added (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `roc-safe-compiler-ci-and-erased-callable-host-abi-starter` | Compilers, Languages & Host ABIs | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026` |
| `compio-v020-tokio-compat-and-thread-per-core-fleet-eval-starter` | Rust Async Runtimes & Performance Engineering | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `rust-io-uring-compio-vs-monoio-and-tokio-late-2026` |
| `openblas-wasm128-and-gcc15-arm64-audit-starter` | Numerical Libraries, SIMD & ABI Boundaries | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh` |

## Newly Queued Items for Lane 3 (`lane3-b055+`)

1. **`llvm-bolt-and-propeller-post-link-optimization-for-rust-cli-2026`** (`queued`, priority: high) — Deep-dive LLVM BOLT vs. Propeller (CDSort/ext-tsp layout, AutoFDO/CSSPGO, `cargo-pgo`) for `id`, `rust-analyzer`, and compiler-heavy CI binaries.
2. **`typescript-7-native-go-compiler-and-gleam-118-beam-js-2026`** (`queued`, priority: medium) — Evaluate TypeScript 7.0's native Go compiler rewrite and Gleam `1.18+` for Launchpad web/tooling ergonomics.
3. **`rust-197-to-1100-llvm-miscompilations-and-thin-lto-ci-gating-2026`** (`queued`, priority: medium) — Track Rust `1.97.1` LLVM miscompilation lessons, ThinLTO + `codegen-units = 1` release gating, and `hyperfine` CI regressions.
4. **`wild-010-wasm-and-macho-ports-plus-rustc-codegen-cranelift-2026-refresh`** (`queued`, priority: medium) — Refresh `Wild 0.9`–`0.10+` (Mach-O, Wasm GSoC port, aarch64 range-extension thunks, zstd debuginfo) paired with `rustc_codegen_cranelift`.
