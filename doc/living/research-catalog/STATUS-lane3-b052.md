# Research Library Status — Lane 3 (`languages-apps-runtimes`) — Batch `b052`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Published At**: `2026-12-24T06:51:00Z`
- **Base Commit**: `c509ea1821eae7f7048b8a15f0f7a059019be982`
- **Bundle**: `research-library-lane3-b052-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh` | FFI & ABI Boundaries | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `diplomat-012-to-015-...`, `uniffi-032-kotlin-jni-and-oxikt-vs-diplomat-017-for-id-android` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **UniFFI `0.32`** added `uniffi_parse_rs` (source-only metadata without compiling), experimental `uniffi-bindgen-kotlin-jni`, JNA thread-local call-status buffer (`#3011`), direct `ByteBuffer` (`#2878`), remote traits, and `oxikt` KMP Gradle plugin; **Diplomat `0.17.0`** covers C/C++/Dart/JS-Wasm/.NET/Kotlin/Python (`nanobind`) with borrowed lifetimes. | Swift `RustBuffer` `Data.copyBytes` perf issue (`#3013`); JNI backend still experimental; Android ARM64 latency benchmark needed. |
| `openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh` | Linear Algebra & SIMD | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `openblas-0330-to-0333-...`, `faer-0244-vs-openblas-0333-...`, `openblas-0334-vs-blis-and-apple-accelerate-sme-for-macos-nix-builds` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **OpenBLAS `0.3.34`** (July 2026) fixes Apple M `CGETF2`/`SSYRK` and GCC 15 AVX-512 miscompilations, adds `OpenBLASDllMain`, `WASM128_GENERIC`, and `ARMV9SME` single-thread fixes; **BLIS** still lacks released ARM SME/AMX support (only exp `flame/blis#921`), leaving **Apple Accelerate** fastest on M4+ and **`faer 0.24.4`** cleanest for portable Rust/Wasm/Nix. | Track `flame/blis#921` merge and `nixpkgs` `0.3.34` rollout. |
| `llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026` | Compilers & Perf Engineering | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `roc-compiler-zig-rewrite-...`, `cargo-pgo-and-llvm-bolt-for-rust-...`, `llvm-23-and-roc-zig-compiler-abi-milestones-for-roc-arcade` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **`Roc 0.1.0`** shipped **Nov 30, 2026** (verified in Rust/Go `1.27` compute-loop performance class on AMD EPYC; PIE/PIC host & version-pinning lessons from `roc-signals`); **LLVM 23 / `lld 23`** delivered parallelized linking (141 ELF commits), `-1.2%` `rustc` wall time, `-18%` PGO Clippy, Rust-ported PGO/LTO/BOLT pipeline, and Nightly Polonius Alpha. | Diff `Roc 0.1.0` host ABI against `roc-kit` and ROC Arcade hosts; measure `lld 23` vs. `wild` in Nix CI. |

## Starter Drafts Added (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `uniffi-032-kotlin-jni-and-oxikt-vs-diplomat-017-for-id-android` | FFI & ABI Boundaries | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh` |
| `openblas-0334-vs-blis-and-apple-accelerate-sme-for-macos-nix-builds` | Linear Algebra & SIMD | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh` |
| `llvm-23-and-roc-zig-compiler-abi-milestones-for-roc-arcade` | Compilers & Perf Engineering | `languages-apps-runtimes` | `r1` | `2026-12-24` | `2027-03-24` | `llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026` |

## Newly Queued Items for Lane 3 (`lane3-b053+`)

1. **`wasmtime-component-model-wasi-03-async-and-jco-2026-refresh`** (`queued`, priority: high) — Refresh WASI `0.3` native async streams/futures, Wasmtime, and `jco` browser bindings for `id` and ROC Arcade plugin sandboxes.
2. **`nix-228-lix-294-and-cloudflare-r2-binary-cache-2026-refresh`** (`queued`, priority: high) — Compare upstream Nix vs. Lix, ca-derivations, and `attic`/`harmonia` over Cloudflare R2 for `developing-today/code` binary caching.
3. **`cranelift-2026-rustc-codegen-cranelift-and-wasm-jit-performance`** (`queued`, priority: medium) — Evaluate `rustc_codegen_cranelift` late-2026 dev-build speedups alongside `Wild` / `lld 23` linkers.
4. **`android-17-art-profile-guided-dex-and-rust-jni-abi-2026`** (`queued`, priority: medium) — Track Android 2026 runtime/ART baseline profiles and 16 KB page-size enforcement ahead of the Feb 1, 2027 deadline.
