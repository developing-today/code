# Perfetto (`v57`–`v59.1+`, 2026): Android & Linux System Tracing, Rust SDK (`perfetto-sdk`) & PerfettoSQL Trace Processor

- **Slug**: `perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md`](./perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md), [`cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md), [`cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md`](./cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Perfetto (`google/perfetto`) is the production system-wide tracing, app instrumentation, and trace-analysis suite built into Android (since Android 9 Pie) and Chromium (`chrome://tracing`), with first-class Linux `ftrace` support and cross-platform SDK/UI/Trace Processor execution on macOS and Windows ([Perfetto](https://perfetto.dev/), [google/perfetto](https://github.com/google/perfetto)). By late 2026 (`v57.2` in July 2026 through `v59.1` in October 2026+), Perfetto has matured into a unified observability hub: it pairs low-overhead C++ and Rust (`perfetto-sdk`) in-app instrumentation with `traced`/`traced_probes` system daemons, an offline browser-local multi-GB Trace Viewer, a SQLite-backed **Trace Processor** (PerfettoSQL) callable from CLI/Python/C++, and an official **Perfetto AI skill** for agent-driven trace analysis ([google/perfetto](https://github.com/google/perfetto), [Releases](https://github.com/google/perfetto/releases), [CHANGELOG](https://github.com/google/perfetto/blob/main/CHANGELOG)).

## Architecture & Component Stack

1. **System Tracing Daemons (`traced` & `traced_probes`)**:
   - `traced` acts as the central ring-buffer service managing lock-free shared-memory buffers (`SMB`) across producers so instrumented apps never block on disk I/O during hot paths.
   - `traced_probes` ingests Linux kernel `ftrace` events (scheduler switches, CPU frequency, syscalls, interrupts, custom tracepoints), Android framework `ATrace` slices, `/proc` memory/stat pollers, callstack samples, and Java/native heap profiles ([Perfetto](https://perfetto.dev/), [google/perfetto](https://github.com/google/perfetto)).
2. **In-App Instrumentation (C++ & Rust SDKs)**:
   - Applications emit strongly-typed protobuf `TrackEvent` slices and counters correlated on the exact same clock domain as kernel scheduler slices ([Perfetto](https://perfetto.dev/)).
   - **Rust Ecosystem**: Historically, Android platform docs recommended bridging the Rust `tracing` crate to `ATrace` while awaiting native Rust Perfetto SDK bindings ([Android SDV Tracing Docs](https://source.android.com/docs/automotive/sdv/workstreams/core/tracing)). In 2025–2026, `perfetto-sdk` (`v0.1.0` on crates.io, contributed by Rivos Inc.) and first-class Rust SDK support highlighted directly in `google/perfetto` allow Rust binaries to emit structured Perfetto track events natively ([perfetto-sdk on crates.io](https://crates.io/crates/perfetto-sdk/0.1.0/code), [google/perfetto](https://github.com/google/perfetto)).
3. **Multi-Format Ingestion & PerfettoSQL Trace Processor**:
   - Trace Processor parses native Perfetto protobuf traces as well as **Chrome JSON**, **Linux `perf`**, **Firefox Profiler**, **macOS Instruments**, **`pprof`**, **Android systrace**, **Fuchsia**, and **`cargo-nextest`** trace exports into relational SQLite tables with a built-in standard library for automated latency/scheduling queries ([google/perfetto](https://github.com/google/perfetto), [cargo-nextest Home](https://nexte.st/)).
   - `v57.2` (July 7, 2026) fixed Trace Processor parsing of traces embedding custom proto descriptors across wire-compatible schema changes ([Releases](https://github.com/google/perfetto/releases)); `v59.1` (October 23, 2026) shipped Linux/Android release fixes and subsequent fixes addressed a `v59.1` memory regression vs. `v58` and multi-file R8/ProGuard mapping parsing ([CHANGELOG](https://github.com/google/perfetto/blob/main/CHANGELOG)).
4. **Offline Browser-Local UI**:
   - The Perfetto UI runs completely locally in the browser (using Wasm Trace Processor) with zero trace uploads, supporting multi-GB trace exploration and interactive recording-config generation ([Perfetto](https://perfetto.dev/), [google/perfetto](https://github.com/google/perfetto)).

## Design Trade-Offs & Failure Modes

| Dimension           | Perfetto (`traced` + SDK + SQL)                                     | `samply` / `perf` / `tracy`                                                      | Trade-Off                                                                                 |
| :------------------ | :------------------------------------------------------------------ | :------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------- |
| Scope               | Whole-system (kernel `ftrace` + Android + multi-process app tracks) | Process-focused sampling (`samply`/`perf`) or real-time frame profiler (`tracy`) | Perfetto correlates app spans directly against OS scheduler preemptions and IRQ/IO stalls |
| Queryability        | SQLite/PerfettoSQL over multi-GB traces (CI-automatable)            | Interactive flamegraphs / GUI-first                                              | Enables automated p99/tail-latency regression gates in CI via Python/CLI SQL              |
| Android integration | Native platform service since Android 9 + R8/ProGuard deobfuscation | Requires NDK/root or custom build hooks                                          | Zero extra daemon install on Android devices                                              |
| Setup complexity    | Protobuf config + `traced`/`tracebox` privileges for Linux `ftrace` | Single-command `samply record`                                                   | Higher initial config overhead on Linux desktops/servers                                  |

### Key Failure Modes

- **Ring-Buffer Overruns & Dropped Packets**: Under high-frequency `ftrace` (`sched_switch` + syscalls) or verbose `TrackEvent` emission, undersized shared-memory buffers silently drop slices unless long-trace file-flushing (`write_into_file: true`) is configured.
- **Trace Processor Memory Regressions**: As seen in the `v59.1` regression vs. `v58` on certain large traces ([CHANGELOG](https://github.com/google/perfetto/blob/main/CHANGELOG)), pinning a tested Trace Processor binary version in CI prevents OOM flakes when analyzing multi-GB traces.
- **Linux `ftrace` Permissions**: Unprivileged containers or Nix shells cannot read `/sys/kernel/tracing` without `CAP_PERFMON`/`CAP_SYS_ADMIN` or a host `traced_probes` daemon; in-process SDK tracing still works without root.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - Perfetto `v57.2` shipped July 7, 2026; `v59.1` shipped October 23, 2026; `perfetto-sdk v0.1.0` (Rivos Inc.) provides Rust bindings on crates.io ([Releases](https://github.com/google/perfetto/releases), [CHANGELOG](https://github.com/google/perfetto/blob/main/CHANGELOG), [perfetto-sdk](https://crates.io/crates/perfetto-sdk/0.1.0/code)).
  - Trace Viewer runs offline in-browser and supports multi-GB traces, Chrome JSON, Linux `perf`, Firefox Profiler, macOS Instruments, `pprof`, systrace, and Fuchsia ([google/perfetto](https://github.com/google/perfetto)).
  - `cargo-nextest` natively exports Perfetto traces for CI/test bottleneck diagnosis ([cargo-nextest Home](https://nexte.st/)).
- **Claims Requiring Project-Specific Validation**:
  - Exact per-event nanosecond overhead of `perfetto-sdk` Rust macros vs. `tracing` + `ATrace` on Android ARM64 and Linux x86_64 should be measured in a dedicated microbenchmark (e.g., paired with `gungraun` instruction counts) before enabling always-on production tracing in `id` or `Roc` arcade loops.

## Cross-Platform, Wasm & Android Implications

- **Android (`id` Mobile & `Roc` Arcade)**: Because Perfetto is built into Android and supports R8/ProGuard mapping deobfuscation, native Rust/Kotlin `id` apps can correlate UI frame jank, JNI crossings, `tokio`/SQLite I/O, and Android Choreographer/SurfaceFlinger frames on one timeline without shipping a custom profiler daemon.
- **Wasm & Browser**: The Perfetto UI itself validates Wasm-hosted SQLite/Trace Processor for multi-GB client-side analytics; meanwhile, browser Wasm apps (`id-web`, `Roc` playground) can emit Chrome Trace Event JSON or use Chromium's built-in Perfetto backend (`chrome://tracing`).
- **Linux (`Fleet` & Homelab)**: Running `traced` + `traced_probes` alongside `perfetto-sdk` lets `Fleet` daemons correlate Rust async task wakeups with kernel scheduler latency, disk `io_uring`/NVMe stalls, and network interrupts.

## Relevance to `developing-today/code`

- **Single Analysis Surface Across CI, Linux & Android**: Perfetto unifies `cargo-nextest` CI run traces, `Fleet` Linux `ftrace` + Rust traces, and `id` Android app traces under one SQL-queryable format.
- **Automated Regression Queries**: PerfettoSQL scripts can assert frame-budget or startup-latency ceilings in CI without manual GUI inspection.
- **Next Action**: See starter integration plan [`perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md`](./perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md).

## Primary Sources

- [Perfetto Official Site](https://perfetto.dev/)
- [GitHub — google/perfetto](https://github.com/google/perfetto)
- [Releases · google/perfetto](https://github.com/google/perfetto/releases)
- [CHANGELOG · google/perfetto](https://github.com/google/perfetto/blob/main/CHANGELOG)
- [perfetto-sdk v0.1.0 — crates.io](https://crates.io/crates/perfetto-sdk/0.1.0/code)
- [Android SDV Tracing Documentation (Perfetto & Rust ATrace)](https://source.android.com/docs/automotive/sdv/workstreams/core/tracing)
