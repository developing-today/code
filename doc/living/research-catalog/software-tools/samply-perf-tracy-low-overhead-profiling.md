# Low-Overhead Profiling: `samply`, Linux `perf` & Tracy for Rust, Zig & Roc

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Effective performance engineering requires low-overhead profiling on release builds with accurate inline stacks. **`samply`** ([mstange/samply](https://github.com/mstange/samply)) provides one-command sampling profiling across macOS, Linux (`perf` events via `perf_event_paranoid=1` or `CAP_PERFMON`), and Windows, opening interactive call trees and source views directly in Firefox Profiler—while **Tracy** provides nanosecond-precision instrumented frame timelines for real-time games and engines ([The Rust Performance Book: Profiling](https://nnethercote.github.io/perf-book/profiling.html)).

## Research Questions for `r2` Promotion

1. **Release Profiling Cargo Profile**: Standardize `[profile.profiling]` (`inherits = "release"`, `debug = "line-tables-only"` or `debug = true`, `-C force-frame-pointers=yes`, `-C symbol-mangling-version=v0`).
2. **On-CPU vs. Off-CPU Sampling**: Document `samply`'s on/off-CPU support on macOS/Windows vs. Linux on-CPU-only sampling and eBPF `offcputime` complements.
3. **Tracy Instrumentation Overhead**: Measure frame-budget impact of Tracy zones in 60 Hz / 120 Hz arcade loops and Android native `.so` builds.

## Related Catalog Entries

- [Linux `io_uring` & Rust Completion Runtimes](../topics-concepts/linux-io-uring-rust-runtimes-seccomp.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Initial Sources

- [mstange/samply (GitHub)](https://github.com/mstange/samply)
- [The Rust Performance Book — Profiling](https://nnethercote.github.io/perf-book/profiling.html)
