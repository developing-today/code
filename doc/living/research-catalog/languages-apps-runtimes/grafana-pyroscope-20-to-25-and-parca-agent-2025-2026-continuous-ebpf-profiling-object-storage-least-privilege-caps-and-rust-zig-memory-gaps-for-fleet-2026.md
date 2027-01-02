# Grafana Pyroscope 2.0–2.5 and Polar Signals Parca / `parca-agent` (2025–2026): Continuous eBPF Profiling, Diskless Object-Storage Architecture, Least-Privilege Capabilities, and Rust/Zig Memory Profiling Gaps

- **Category:** Languages, Apps & Runtimes (Performance Engineering, Continuous Profiling, eBPF Observability)
- **Last Verified:** 2027-01-02
- **Primary Upstream Docs, Releases & Field Reports:**
  - Grafana Pyroscope 2.0 Architecture Rewrite (May 13, 2026) — [InfoQ: Grafana's Pyroscope 2.0 Makes Continuous Profiling Practical at Scale](https://www.infoq.com/news/2026/05/pyroscope-2-profiling/)
  - Grafana Pyroscope Documentation (`v2.4` / `v2.5`, 2026) — [Pyroscope Release Notes](https://grafana.com/docs/pyroscope/latest/release-notes/), [OpenTelemetry eBPF Profiler Ingestion](https://grafana.com/docs/pyroscope/latest/configure-client/opentelemetry/ebpf-profiler/)
  - Grafana Alloy `pyroscope.ebpf` Component (Oct 1, 2026) — [Grafana Alloy `pyroscope.ebpf` Reference](https://grafana.com/docs/grafana-cloud/send-data/alloy/reference/components/pyroscope/pyroscope.ebpf/)
  - Kubernetes eBPF vs. SDK Profiling Guide (Oct 6, 2026) — [OpsTree: Grafana Pyroscope Kubernetes Practical Guide](https://opstree.com/blog/grafana-pyroscope-kubernetes/)
  - Polar Signals Parca / `parca-agent` & eBPF DWARF Unwinding (2025–2026) — [eBPF Observability 2026 Deep Dive (2026-05-15)](https://ttlab.hopto.org/blog/culture/2026-05-15-ebpf-observability-2026-pixie-parca-cilium-hubble-tetragon-beyla-deep-dive?lang=en), [DWARF-Based Stack Walking Using eBPF (2025-12-21)](https://jt26wzz.com/en/posts/0014-the-dwarf-behind-the-debugger/)

## Executive Summary

While local profilers (`samply`, `perf`, `tracy`, `uftrace`, `heaptrack`) diagnose reproducible development regressions, production performance engineering across Linux fleets requires **always-on continuous profiling** with <1% CPU overhead. In 2026, self-hosted continuous profiling centers on two open-source backends paired with eBPF node agents:

1. **Grafana Pyroscope (`v2.0` → `v2.5`, May–Oct 2026):** Re-architected in `v2.0` to eliminate 3x write-path replication by writing each profile **once** directly to S3/R2/GCS object storage as the single source of truth, making the segment writer **diskless** and removing the `store-gateway` component entirely (cutting cluster rollouts from 8–12 hours to minutes). Ingests system-wide 97 Hz CPU profiles via OTLP gRPC (`:4040`) from `opentelemetry-ebpf-profiler` or Grafana Alloy's `pyroscope.ebpf` component.
2. **Polar Signals Parca & `parca-agent`:** Runs a single per-node DaemonSet performing 99 Hz `perf_event` stack sampling across Rust, Go, C/C++, Zig, Python, Java, and Node.js with **in-eBPF DWARF stack unwinding**—profiling stripped/release Rust and Zig binaries without forcing frame pointers (`-C force-frame-pointers=yes`).

Both stacks share a critical architectural boundary for Rust/Zig/native workloads: **kernel eBPF sampling captures CPU stacks zero-touch, but cannot directly observe user-space heap allocations, lock contention, or GC pauses**—requiring complementary SDK push profiling or allocator-level tooling (`heaptrack` / `jemalloc` prof / `bytehound`) for memory leaks and allocation hot spots.

## 1. Grafana Pyroscope `2.0`–`2.5` (2026 Rewrite & OTel eBPF Ingestion)

### Diskless Object-Storage Architecture (`v2.0`, May 2026)

- **Write-Amplification Removal:** Pyroscope `v1` replicated every profile 3x on the write path; because individual profiles can span tens of megabytes, this created 3x storage amplification and slow stateful rollouts (8–12 hours). Pyroscope `v2.0` writes each profile once directly to object storage (S3/R2/GCS), requires object storage as the single source of truth for distributed deployments, makes the segment writer diskless, and removes `store-gateway`.
- **Release Cadence (`v2.4` / `v2.5`):** Grafana maintains security and bug-fix support for the latest two minor releases (`v2.4` and `v2.5` as of late 2026).

### eBPF Profiling & Least-Privilege Kubernetes Capabilities

Grafana Alloy's `pyroscope.ebpf` component embeds `grafana/opentelemetry-ebpf-profiler` (a fork of `open-telemetry/opentelemetry-ebpf-profiler`) and runs in the host PID namespace. Rather than granting blanket `securityContext.privileged: true`, operators on hardened Linux/Talos clusters can scope exact capabilities plus a read-only `/sys/kernel/tracing` mount (or `/sys/kernel/debug` on older kernels):

| Linux Capability     | Exact Purpose in `pyroscope.ebpf`                                                                              |
| -------------------- | -------------------------------------------------------------------------------------------------------------- |
| `BPF`                | Load and manage eBPF programs and maps                                                                         |
| `PERFMON`            | Attach `perf_event` probes and read hardware/software counters                                                 |
| `SYS_PTRACE`         | Inspect `/proc/<pid>/` process metadata                                                                        |
| `CHECKPOINT_RESTORE` | Follow `/proc/<pid>/map_files/*` magic links for ELF symbol reading (Linux 5.9+; `SYS_ADMIN` on older kernels) |
| `SYS_RESOURCE`       | Raise `RLIMIT_MEMLOCK` for eBPF maps                                                                           |
| `DAC_READ_SEARCH`    | Read target ELF binaries and `/proc` entries across UID boundaries                                             |
| `SYSLOG`             | Read kernel ring buffer for eBPF verifier diagnostics                                                          |

### Operational Caveats (OTLP Profiles Signal)

- **Protocol Stability:** The OpenTelemetry `profiles` signal remains under active evolution; breaking wire/schema changes occur, so `opentelemetry-ebpf-profiler`, OTel Collector, and Pyroscope versions must be pinned together.
- **Label Mapping (`service_name`):** The OTel eBPF profiler populates `process.executable.name` rather than Pyroscope's primary `service_name` label, requiring an ingestion relabeling rule in Pyroscope.
- **Symbolization Gaps:** Pyroscope renders only symbols included in the received profile; stripped Rust/Zig release binaries without accessible debuginfo or symbol servers produce unresolved hex addresses in flamegraphs.

## 2. Polar Signals Parca & `parca-agent` (eBPF DWARF Unwinding)

- **99 Hz Node-Wide Sampling:** `parca-agent` deploys as one DaemonSet per node using eBPF `perf_event` sampling at 99 Hz (prime-adjacent frequency avoiding lockstep aliasing with 100 Hz kernel/app timers).
- **DWARF Stack Walking in eBPF:** Because DWARF `.eh_frame`/`.debug_frame` sections are non-loadable metadata (`Address = 0`, zero runtime execution penalty in release binaries), `parca-agent` unwinds optimized Rust, Zig, and C/C++ stacks in eBPF using DWARF unwind tables—avoiding the register pressure and frame-pointer rebuild overhead of `-C force-frame-pointers=yes` while supporting multi-language stacks (Rust, Go, C/C++, Python, Java, Node.js).

## 3. The eBPF vs. SDK Boundary ("The Memory Trap")

A recurring production pitfall documented across both Pyroscope and Parca deployments is assuming zero-touch eBPF profiling covers all performance dimensions:

| Profiling Dimension                      | Zero-Touch eBPF (`parca-agent` / `pyroscope.ebpf`)                            | In-Process SDK / Allocator Hooks                                                           |
| ---------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| **CPU Hot Spots (Native Rust/Zig/C/Go)** | Excellent (97–99 Hz, <1% overhead, zero code changes)                         | Good (language-specific `pprof`/runtime samplers)                                          |
| **Heap Allocations & Memory Leaks**      | **Not directly captured** at kernel boundary                                  | Required (`jemalloc` prof, `heaptrack`, Go `pprof` heap, Pyroscope SDK `mem_enabled=True`) |
| **Lock Contention / App-Level Spans**    | Limited to kernel futex/scheduler events                                      | Required (Traces-to-Profiles span linking, `tracy`, `perfetto`)                            |
| **Stripped Rust/Zig Release Binaries**   | Needs `.eh_frame` + debuginfo/symbol server (or `debug = "line-tables-only"`) | Self-symbolizes or exports build-ID-indexed symbols                                        |

## 4. Actionable Relevance to `developing-today/code` (`fleet`, `id`, Rust/Zig Binaries)

1. **Preserve Unwind & Line-Table Metadata in Release Rust/Zig Builds:** For production `id`, `fleet`, and `super` Rust services built with Cargo/Nix, enable minimal debuginfo (`debug = "line-tables-only"` or split DWARF `.dwp` / separate debug artifacts uploaded to a symbol store) so continuous eBPF profilers resolve function and line numbers without bloating runtime RAM (since DWARF sections are not loaded into process memory).
2. **Object-Storage-First Deployment on `fleet` + Cloudflare R2:** Pyroscope `v2.0+` (`v2.4`/`v2.5`) eliminates 3x write replication and `store-gateway`, making it a clean fit backed by **Cloudflare R2** or self-hosted Garage S3—while **Parca** remains attractive when preferring Apache-2.0 licensing and first-class eBPF DWARF unwinding for frame-pointer-omitted Rust/Zig binaries.
3. **Least-Privilege DaemonSet on Talos Linux:** When deploying `pyroscope.ebpf` or `parca-agent` on Talos Kubernetes nodes, avoid `privileged: true` and grant only the 7 explicit Linux capabilities (`BPF`, `PERFMON`, `SYS_PTRACE`, `CHECKPOINT_RESTORE`, `SYS_RESOURCE`, `DAC_READ_SEARCH`, `SYSLOG`) plus read-only `/sys/kernel/tracing`.
4. **Close the Memory Gap Explicitly:** Do not rely on eBPF CPU profiling to catch Rust/Zig heap growth—pair continuous CPU profiling with on-demand `heaptrack` / `jemalloc` heap dumps or `samply`/`perfetto` traces when investigating RSS growth.

## 5. Related Catalog Entries

- [bpftrace 0.24 to 0.27 (2025–2026): BTF-First, `dw_ustack` `.eh_frame` Capabilities & vs. Aya/Perf/OTel eBPF](./bpftrace-024-to-027-2025-2026-btf-first-bpf-c-imports-dw-ustack-eh-frame-capabilities-llvm23-arm64-appimage-and-vs-aya-perf-otel-ebpf-for-rust-zig-and-fleet-2026.md)
- [heaptrack v1.5.0 & Linux `LD_PRELOAD` GOT Heap Profiling: Rust/Zig Allocator Caveats vs. Bytehound, DHAT & Tracy](./heaptrack-v150-and-linux-ld-preload-got-heap-profiling-libunwind-zstd-raw-sysroot-and-rust-zig-allocator-caveats-vs-bytehound-dhat-and-tracy-2026.md)
- [OpenTelemetry eBPF Profiler & Stack Unwinding (2025–2026): DWARF `.eh_frame`, SFrame v3 & Frame Pointers](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md)
- [Perfetto v59: Agent Mode, Callstack Flamecharts, Reboot Traces & OTel Profiling (2026)](./perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026.md)
- [samply & Bytehound: Rust CPU and Memory Profiling vs. `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [uftrace v0.16 to v0.18: `libmcount`, PLT Hook, Rust Nightly `-Z instrument-mcount` & QEMU 10.2 Plugin](./uftrace-v016-to-v018-2024-2026-libmcount-plthook-dynamic-patchable-entry-rust-nightly-mcount-and-qemu-102-plugin-vs-perfetto-tracy-and-bpftrace-2026.md)
