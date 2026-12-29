# `samply` & `bytehound` vs. Linux `perf` (2026): Cross-Platform Rust CPU/Memory Profiling Workflows

- **Slug**: `samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026`
- **Category**: Performance Engineering, Sampling Profilers & Allocation Verification
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [`samply` `profiling` Cargo Profile & `bytehound` Zero-Alloc Gate for `id` Starter](./samply-profiling-profile-and-bytehound-gate-for-id-starter.md)
  - [Perfetto v59 Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
  - [Divan & CodSpeed vs. Gungraun for `id`, `fleet` & PGO CI Gates (2026)](./divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

For day-to-day Rust performance engineering across Linux, macOS, and Windows, **`samply` (`v0.13.1`, Apache-2.0)** has emerged as the lowest-friction sampling CPU profiler—wrapping OS sampling backends (`perf` events on Linux, native samplers on macOS/Windows) and launching the **Firefox Profiler** UI against a local symbol/source server (`127.0.0.1:3000`, keeping all profile data local until explicitly uploaded) ([mstange/samply](https://github.com/mstange/samply), [Rustyard `samply` Audit — Dec 19, 2026](https://rustyard.store/apps/samply/)). Pairing `samply` (CPU) with **`bytehound`** (`LD_PRELOAD=libbytehound.so`, Linux) for heap flamegraphs and zero-allocation verification—as documented in Eclipse S-CORE's 2026 Rust workflow—covers interactive developer profiling, while **`perf`** remains indispensable for hardware counters, kernel tracepoints, and scripted CI pipelines ([eclipse-score/inc_feo — Mar 2026](https://github.com/eclipse-score/inc_feo)).

## 2. Capability & Platform Matrix

| Tool                   | Platforms & Sampling Scope                                                               | Key Strengths                                                                                                                                                                                              | Explicit Limitations                                                                                                                                                                                                                    |
| ---------------------- | ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`samply` `v0.13.1`** | macOS & Windows: **on-CPU + off-CPU** (lock-blocking visibility); Linux: **on-CPU only** | Zero-step Firefox Profiler call trees, flame graphs & source view; pre-configured Microsoft Symbol Server on Windows + `--breakpad-symbol-server` / `--windows-symbol-server`; system-wide `-a` on Windows | Missing `perf stat` HW counters, `perf trace` syscalls, and `perf script`; Firefox Profiler UI requires Firefox or Chrome (no Safari); Windows-on-ARM release still runs x64 emulated ([Rustyard](https://rustyard.store/apps/samply/)) |
| **Linux `perf`**       | Linux (x86_64, ARM64)                                                                    | Hardware PMU counters (cache/branch misses), kernel tracepoints, `perf.data` automation for AutoFDO/BOLT                                                                                                   | Manual symbolication/flamegraph plumbing; Linux-only                                                                                                                                                                                    |
| **`bytehound`**        | Linux only (`LD_PRELOAD=libbytehound.so`)                                                | Full allocation timeline, leak inspection, and **verifying hot paths are allocation-free** via local web UI (`:8080`) ([eclipse-score/inc_feo](https://github.com/eclipse-score/inc_feo))                  | Linux-only; preload overhead unsuitable for production                                                                                                                                                                                  |

## 3. Practical Rust Setup & Caveats

- **Dedicated Cargo Profile**: Compile with a `profiling` profile (`inherits = "release"`, `debug = true`) so `samply record ./target/profiling/<bin>` resolves inline Rust stacks and annotated source lines ([mstange/samply](https://github.com/mstange/samply)).
- **OS Permissions**: Linux requires `sysctl kernel.perf_event_paranoid=1` (or `-1`)—`CAP_PERFMON` has mixed reports; macOS requires running `samply setup` once per binary update to self-sign for process attachment.

## 4. Concrete Relevance to `developing-today/code`

- **Standardize `profiling` Profile Across Workspace**: Adding `[profile.profiling]` (`inherits = "release"`, `debug = true`) in `developing-today/code` gives every contributor one-command `samply record` profiling on Linux/macOS/Windows, complemented by `bytehound` on Linux to enforce zero-allocation hot loops in `id` and ROC Arcade hosts, and `perf` + `gungraun` in CI.

## 5. Primary Citations

- [mstange/samply — Command-Line Sampling Profiler (`v0.13.1`)](https://github.com/mstange/samply)
- [samply vs. Linux `perf` Capability Audit (Rustyard, checked Dec 19, 2026)](https://rustyard.store/apps/samply/)
- [eclipse-score/inc_feo — Rust `samply` + `bytehound` Profiling Workflow (Mar 2026)](https://github.com/eclipse-score/inc_feo)
