# Perfetto v55–v59.1 (2026): Trace Processor Agent Mode, Callstack Flamecharts, Reboot-Persistent Android Traces & OTel Profiling

- **Slug**: `perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026`
- **Category**: Performance Engineering, Android/Linux Profiling & Agentic Diagnostics
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Perfetto v59 Agent Mode & Android Reboot Tracing for id Starter](./perfetto-v59-agent-mode-and-android-reboot-tracing-for-id-starter.md)
  - [Perfetto v59: Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
  - [Perfetto Rust SDK & Android ATrace for id & ROC Arcade](./perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across **Perfetto `v55.1` (May 2026)** through **`v59.1` (late 2026)**, Google's local-first Android and Linux tracing suite evolved from a timeline flamegraph viewer into an **agent-queryable, reboot-resilient systems profiler** ([Releases · google/perfetto](https://github.com/google/perfetto/releases), [Perfetto Blog](https://perfetto.dev/blog/)). Headline additions include **Trace Processor CLI Agent Mode** (`--agent`, auto-detecting `CLAUDECODE`/`AI_AGENT` with non-TTY stdout to emit compact Markdown tables and single-line JSON errors plus `rustc`-style SQL diagnostics), **Callstack flamechart** timeline tracks alongside shared-filter **Flamegraph / Call Tree / Functions** tabs, **reboot-persistent Android traces** (`persist_trace_across_reboots`), **ART heap dump → pprof export with R8 merged-class flags**, and **native Linux heap + kernel-assisted `traced_perf` stack sampling**. In parallel, **OpenTelemetry Profiling** entered **public alpha in March 2026**, clarifying the split between local deep-dive tracing (Perfetto) and fleet-wide continuous profiling ([Best Trace Analysis Tools 2026](https://struct.ai/articles/best-trace-analysis-tools-2026/)).

## 2. Key `v55`–`v59.1` Capabilities & Workflows

| Capability                                        | Release & Details                                                                                                                                                                                                                                                                                                                                  | Performance Engineering Impact                                                                         |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| **Trace Processor Agent Mode (`--agent`)**        | Auto-enables when `CLAUDECODE`/`AI_AGENT` is set and stdout is non-TTY; outputs `--format markdown` tables (`--max-rows`, `--max-bytes`, `--max-cell-width`), single-line JSON errors, and `rustc`-style `--> source:line:col` SQL diagnostics (`v59`) ([Perfetto Releases](https://github.com/google/perfetto/releases))                          | Lets automated CI & coding agents query `.pftrace` files directly without brittle CSV scraping         |
| **Flamegraph, Call Tree, Functions & Flamechart** | Shared-filter tabs (no query re-run on switch) with top-down/bottom-up self & total cost (recursion not double-counted) + per-thread **Callstack flamechart** timeline track colored by function or library (`v59`) ([Perfetto Releases](https://github.com/google/perfetto/releases))                                                             | Distinguishes steady hot loops from transient frame spikes in Android/Rust/Zig game loops              |
| **Reboot-Persistent Android Traces**              | `TraceConfig.persist_trace_across_reboots` retains in-flight traces on disk across mid-trace reboots and recovers them via `perfetto --upload-after-reboot` with `trace_recovery_reason` metadata (`v59`) ([Perfetto Releases](https://github.com/google/perfetto/releases))                                                                       | Captures thermal-reboot, watchdog, and kernel-panic precursors on Android test devices                 |
| **Native Linux & Android Heap Tooling**           | GPU-accelerated trace rendering, native Linux heap profiling & multi-GPU analysis (`v55.1`); kernel-assisted stack sampling in `traced_perf` (`v56.0`); ART heap dumps exportable as `pprof` with R8 merged-class warnings (`v59`) ([Perfetto Blog](https://perfetto.dev/blog/), [Perfetto Releases](https://github.com/google/perfetto/releases)) | Unifies Rust/Zig Linux native heap analysis and Android ART/R8 memory audits in one offline browser UI |
| **Dense Flow Graph Guard**                        | Optional **Show only direct flows** setting shows 1-hop dependencies instead of traversing entire build-system flow chains (`#1004`, `v59`) ([Perfetto Releases](https://github.com/google/perfetto/releases))                                                                                                                                     | Stops UI hangs when inspecting `cargo-nextest` or Nix/Bazel build dependency traces                    |

## 3. Trade-Offs & Failure Modes

- **Local Offline Depth vs. Fleet Continuity**: Perfetto requires zero backend server and runs offline in the browser, making it ideal for deep Android/desktop/CI trace inspection—whereas fleet-wide always-on profiling across `fleet` Linux nodes still leans on OpenTelemetry (whose Profiling signal entered public alpha in March 2026) or Pyroscope ([Trace Analysis Tools 2026](https://struct.ai/articles/best-trace-analysis-tools-2026/)).
- **R8 Class-Merging Attribution Skew**: On release Android builds, R8 class merging can collapse unrelated Kotlin/Java classes into one heap bucket—Perfetto `v59` Heap Dump Explorer now flags potentially merged classes, but engineers still need mapping files to avoid misattributing allocations.

## 4. Concrete Relevance to `developing-today/code` (`id`, `roc-arcade` & CI)

- **Agent-Driven CI Trace Triage**: Pair `cargo-nextest`'s Perfetto export with `trace_processor query --agent --format markdown` in CI so automated performance regression bots can summarize top slow tests and frame-budget spikes cleanly.
- **Android `id` & ROC Arcade Frame/Crash Profiling**: Use `v59`'s per-thread **Callstack flamechart** (colored by code mapping to separate Rust `.so` vs. ART frames) and `persist_trace_across_reboots` when debugging Android 16/17 stalls.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Perfetto `v55.1` (May 13, 2026: GPU-accelerated rendering, Heap Dump Explorer, native Linux heap profiling, multi-GPU analysis), `v56.0` (June 3, 2026: kernel-assisted stack sampling in `traced_perf`, multi-machine traces), `v59`/`v59.1` (`persist_trace_across_reboots`, `--upload-after-reboot`, `trace_recovery_reason`, Flamegraph/Call Tree/Functions tabs, Callstack flamechart track, ART heap dump `pprof` export & R8 merged-class flags, Show only direct flows `#1004`, `rustc`-style SQL errors, `--format markdown`, `--agent` mode detecting `CLAUDECODE`/`AI_AGENT`), and OpenTelemetry Profiling public alpha (March 2026) are verified from `github.com/google/perfetto/releases`, `perfetto.dev/blog`, and `struct.ai`.
