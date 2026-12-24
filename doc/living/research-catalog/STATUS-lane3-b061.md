# Research Library Status — Lane 3 Batch `b061`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Bundle**: `research-library-lane3-b061-v1`
- **Base Commit**: `596a14c5331de5a494f0947bb102cf465a23add5`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026` | Android Apps & Rust FFI | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter`, `android-17-art-16kb-page-size-and-rust-jni-abi-2026`, `uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh` | `Refs #20785` | Android 17 (API 37) adds `MemoryLimiter`, `ACCESS_LOCAL_NETWORK`, lock-free `MessageQueue`, WebView UA reduction, and `androidx.webgpu:1.0.0-alpha06` (`minSdk 26`, `HardwareBuffer` zero-copy); UniFFI `0.32` maps Rust `async fn` to Kotlin `suspend fun` over JNA `5.16+` (`5.19.1`) but requires explicit cancellation & `.use {}` | Benchmark `androidx.webgpu` vs. raw Vulkan on API 37; track UniFFI direct-JNI backend |
| `elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026` | DLL/Dynamic Linking & ABI Boundaries | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter`, `patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026`, `zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026` | `Refs #20785` | Use single-entrypoint versioned C vtable + `RTLD_NOW \| RTLD_LOCAL` + `nm -D` CI audit; avoid `dlmopen` (glibc 16-namespace cap, static TLS crashes, absent on musl) and avoid duplicate `--version-script` on `rustc` `cdylib` | Add CI `readelf --dyn-syms` export gate for native plugin `.so` artifacts |
| `openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh` | OpenBLAS & Performance Engineering | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `openblas-0335-zen5-and-apple-m-nix-ci-audit-starter`, `openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh`, `faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026` | `Refs #20785` | OpenBLAS `0.3.34` (Jul 16, 2026) fixes Level-3/GETRF/macOS-Clang-C11 races, adds overridable `XERBLA`, `OMATCOPY` ARM64, Fil-C support, and LAPACK 3.13 fixes; `0.3.33` adds auto-`BIGNUMA` (`>256` cores) & Win LLVM AVX-512 workaround; watch Zen 4/5 `OPENBLAS_CORETYPE` bug (`#6013`) fixed for `0.3.35` | Track `0.3.35` release tag & verify Nixpkgs OpenBLAS revision |
| `android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter` | Android Packaging & FFI | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026`, `android-17-art-16kb-page-size-and-rust-jni-abi-2026` | `Refs #20785` | Starter spec for Android 17 `MemoryLimiter`, `ACCESS_LOCAL_NETWORK`, JNA `5.19.1`, and UniFFI cancellation tokens | Pending `id` Android Gradle scaffold check |
| `elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter` | Plugin ABI & Linking | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026`, `patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026` | `Refs #20785` | Starter spec for single-symbol vtable ABI, `RTLD_LOCAL`, and `readelf`/`nm -D` CI gate | Pending Roc/id plugin host prototype |
| `openblas-0335-zen5-and-apple-m-nix-ci-audit-starter` | Numerical Libraries & Nix | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh`, `openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh` | `Refs #20785` | Starter spec for `>= 0.3.34` floor, Zen 4/5 `#6013` guard, Android SME exclusion, and `XERBLA` hook | Pending `0.3.35` tag |

## Newly Queued Next-Batch Candidates (Lane 3)

1. `llvm-mempgo-profile-guided-memory-optimization-and-tcmalloc-2026` — LLVM MemPGO heap-layout optimization and allocator-hint co-design.
2. `fil-c-memory-safe-llvm-c-toolchain-abi-and-openblas-interop-2026` — Fil-C garbage-collected memory-safe C ABI, pointer-capability overhead, and native C-library compatibility (including OpenBLAS `0.3.34`).
3. `roc-zig-compiler-rewrite-late-2026-platform-host-abi-and-wasm-refresh` — Late-2026 refresh of Roc's Zig compiler rewrite, host ABI stability, and Wasm target status.
4. `uniffi-direct-jni-vs-jna-and-rust-android-17-profiling-manager-2026` — Follow-up on UniFFI JNA overhead vs. direct-JNI alternatives and Android 17 `ProfilingManager` native heap triggers.
