# Research Library Status — Lane 3 Batch `b060`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b060`
- **Bundle**: `research-library-lane3-b060-v1`
- **Base Commit**: `eedd5043c1d6f44fe6dc99f4ff75fdebd909e24d`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026` | DLL/Dynamic Linking & Windows ARM ABI | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `arm64ec-arm64x-dll-abi-and-llvm-221-floor-for-id-starter`, `windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026` | `Refs #20785` | Rust `arm64ec-pc-windows-msvc` static libs crashed x64 hosts (`0xc0000096`) inside ARM64X DLLs (`rust#145154`); requires FLS thread-local destructors (`#148799`) + `LLVM 22.1.0+` (`lld-link`) | Verify `rustc 1.100+` ships `#148799` + LLVM 22.1+ on ARM64EC |
| `samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026` | Performance Engineering & Profiling | `languages-apps-runtimes` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `samply-profiling-profile-and-bytehound-gate-for-id-starter`, `perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026`, `divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026` | `Refs #20785` | `samply v0.13.1` gives local Firefox Profiler CPU/off-CPU profiling (macOS/Win; on-CPU on Linux) with MS symbol server; pair with `bytehound` on Linux for zero-alloc checks and keep `perf` for PMU counters/BOLT | Add `[profile.profiling]` to workspace & test `bytehound` on `id` hot loops |
| `mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh` | Allocators & DLL Isolation | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter`, `mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026`, `rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026` | `Refs #20785` | `mimalloc v3.7.2` (Nov 30, 2026) fixes thread-exit `theap` UAF (`#1518`), callback lock reentrancy (`#1525`), adds `MI_ENV_PREFIX` (`#1520`) for multi-instance DLL isolation, C++23 `mi_free_sized`, & Emscripten/Swift improvements | Track `libmimalloc-sys` `v3.7.2` release & add teardown stress test |
| `arm64ec-arm64x-dll-abi-and-llvm-221-floor-for-id-starter` | Windows-on-ARM Packaging | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026`, `windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026` | `Refs #20785` | Starter spec for ARM64EC/ARM64X dual-host smoke test & LLVM 22.1 floor | Pending Windows ARM64 CI runner check |
| `samply-profiling-profile-and-bytehound-gate-for-id-starter` | Developer Profiling | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026`, `divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026` | `Refs #20785` | Starter spec for shared `[profile.profiling]` + `bytehound` zero-alloc check | Pending workspace `Cargo.toml` profile addition |
| `mimalloc-v372-env-prefix-and-thread-exit-audit-for-id-starter` | Allocator Upgrade | `languages-apps-runtimes` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `mimalloc-v372-nov-2026-theap-exit-fixes-mi-env-prefix-and-swift-c23-abi-2026-refresh`, `rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet` | `Refs #20785` | Starter spec for `mimalloc v3.7.2` upgrade + `MI_ENV_PREFIX` plugin isolation | Pending `libmimalloc-sys` bump |

## Newly Queued Next-Batch Candidates (Lane 3)

1. `llvm-mempgo-profile-guided-memory-optimization-and-tcmalloc-2026` — LLVM MemPGO heap-layout optimization and allocator-hint co-design.
2. `android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026` — Android 17 WebView GPU pipeline and UniFFI async Kotlin coroutine FFI overhead.
3. `elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026` — ELF symbol version scripts, `RTLD_LOCAL`/`RTLD_DEEPBIND`, and `dlmopen` namespace limits.
4. `openblas-033x-jul-2026-omatcopy-apple-m-ssyrk-and-llvm-avx512-fixes-2026` — Follow-up on OpenBLAS July 2026 kernel/miscompilation fixes across Apple M & Windows LLVM AVX-512.
