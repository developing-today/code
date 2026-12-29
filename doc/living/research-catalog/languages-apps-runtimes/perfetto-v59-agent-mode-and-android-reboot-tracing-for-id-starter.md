# Perfetto v59 Agent Mode & Android Reboot Tracing for id (Starter Draft)

- **Slug**: `perfetto-v59-agent-mode-and-android-reboot-tracing-for-id-starter`
- **Category**: Performance Engineering & CI Diagnostics
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Perfetto v55–v59.1 (2026): Trace Processor Agent Mode, Callstack Flamecharts, Reboot-Persistent Android Traces & OTel Profiling](./perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Adopt Perfetto `v59.1` workflows across `id` Android builds and CI:

1. **Agentic CI Trace Summaries**: Run `trace_processor query --agent --format markdown` over `cargo-nextest` and benchmark `.pftrace` captures.
2. **Android Reboot & Frame Triage**: Enable `persist_trace_across_reboots` for stress runs and use Callstack flamecharts colored by code mapping to isolate Rust `.so` vs. ART latency.
