# Research Supplement: eBPF, CO-RE/BTF Portability, and Low-Overhead Kernel Observability (Track D: D40-D42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track D (D40 eBPF verifier safety model and CO-RE via BTF portability, D41 Aya pure-Rust eBPF vs. libbpf C-skeleton authoring workflows, D42 BPF ring-buffer export for syscall, page-cache, and socket latency telemetry)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

When diagnosing tail-latency spikes in ID's storage journal, `io_uring` loops, or QUIC/TLS sockets on Linux hosts, user-space application logs miss kernel queuing, page-cache eviction, and TCP/UDP drops. eBPF offers safe in-kernel instrumentation without writing kernel modules:

1. How do the eBPF verifier and BTF/CO-RE guarantee kernel safety and binary portability across heterogeneous Linux distributions?
2. How does pure-Rust eBPF authoring with Aya compare against `libbpf` C-skeletons for a Rust-first codebase like ID?
3. Why has the BPF ring buffer (`BPF_MAP_TYPE_RINGBUF`) replaced per-CPU perf buffers for high-volume event streaming?

## 2. Primary Source Findings

### 2.1 eBPF Verifier Safety and CO-RE via BTF (D40)

Before loading any eBPF bytecode, the Linux kernel verifier performs static control-flow and abstract-interpretation analysis: rejecting unbounded loops, out-of-bounds memory accesses, uninitialized register reads, and invalid pointer arithmetic (see [Linux Kernel eBPF Verifier Documentation](https://docs.kernel.org/bpf/verifier.html)).

Historically, eBPF programs had to be compiled on each target host using installed kernel headers (`bcc` + embedded LLVM). BPF Type Format (BTF) embeds compact kernel struct layouts directly in `/sys/kernel/btf/vmlinux`, enabling CO-RE (Compile Once - Run Everywhere): the user-space loader relocates struct field offsets at load time so a single precompiled ELF runs across kernel versions without shipping a C compiler to production (see [Linux Kernel BTF Documentation](https://docs.kernel.org/bpf/btf.html)).

### 2.2 Aya (Pure Rust) vs. `libbpf` C-Skeletons (D41)

Rust teams have two mature paths for shipping eBPF tooling:

- **`libbpf` + C eBPF programs**: Canonical reference loader maintained alongside the Linux kernel, with first-class CO-RE relocation support and broad kernel-developer examples (see [libbpf Repository](https://github.com/libbpf/libbpf)). Requires `clang`/`llvm` to compile the kernel-side `.bpf.c` object and FFI bindings (`libbpf-rs`) on the user-space side.
- **Aya (pure Rust eBPF)**: Compiles both the kernel-side eBPF crate (`no_std` Rust targeting `bpfel-unknown-none`) and the async user-space loader (Tokio-compatible) in Rust, sharing event structs directly via a common `#[repr(C)]` crate without `clang` or C headers at runtime (see [The Aya Book](https://aya-rs.dev/book/)).

### 2.3 BPF Ring Buffer Telemetry (D42)

Introduced in Linux 5.8, `BPF_MAP_TYPE_RINGBUF` provides a single shared multi-producer, single-consumer circular buffer across CPUs with strict cross-CPU event ordering, zero extra memory copy via `bpf_ringbuf_reserve()` + `bpf_ringbuf_submit()`, and dynamic wake-up control (`BPF_RB_NO_WAKEUP` / `BPF_RB_FORCE_WAKEUP`) (see [Linux Kernel BPF Ring Buffer Documentation](https://docs.kernel.org/bpf/ringbuf.html)).

- **Over per-CPU perf buffers**: Eliminates out-of-order timestamp sorting across CPUs and reduces wasted memory when workload bursts concentrate on a subset of cores.
- **Aggregation-first rule**: For high-frequency paths (e.g., `read`/`write` syscalls or packet drops), aggregate latency histograms inside kernel `BPF_MAP_TYPE_PERCPU_ARRAY` maps and only emit rare slow-path outlier traces over the ring buffer.

## 3. Design Implications for ID

| Dimension        | Recommended Default for ID                                                             | Trade-Off / Guardrail                                                                |
| :--------------- | :------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| Authoring stack  | Use Aya for optional ID-specific Rust probes; use `bpftrace` for ad-hoc ops debugging  | Keep eBPF tooling strictly optional and out of the core ID runtime binary            |
| Portability      | Require kernel BTF (`/sys/kernel/btf/vmlinux`) and CO-RE relocations                   | Gracefully degrade to `/proc` and user-space OpenTelemetry metrics when unprivileged |
| Privileges       | Scope production tracers to `CAP_BPF` + `CAP_PERFMON` rather than full `CAP_SYS_ADMIN` | Never require elevated privileges for normal ID node operation                       |
| Overhead control | Prefer in-kernel log2 latency histograms over per-event ring-buffer dumps              | Cap ring-buffer memory and measure dropped-event counters explicitly                 |

## 4. Open Questions and Follow-Up Hooks

- Which 3-5 kernel tracepoints (e.g., `sched:sched_switch`, `block:block_rq_issue`, `sock:inet_sock_set_state`) give the highest diagnostic leverage for ID storage-journal and relay tail-latency investigations?
- Should ID emit USDT (User Statically Defined Tracing) probes in hot Rust paths so external `bpftrace`/eBPF tools can correlate application request IDs with kernel I/O without recompiling?

## 5. Primary Sources

1. [Linux Kernel eBPF Verifier Documentation](https://docs.kernel.org/bpf/verifier.html)
2. [Linux Kernel BTF (BPF Type Format) Documentation](https://docs.kernel.org/bpf/btf.html)
3. [The Aya Book (Rust eBPF)](https://aya-rs.dev/book/)
4. [Linux Kernel BPF Ring Buffer Documentation](https://docs.kernel.org/bpf/ringbuf.html)
5. [libbpf Repository](https://github.com/libbpf/libbpf)
   | Dimension | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Authoring stack | Use Aya for optional ID-specific Rust probes; use `bpftrace` for ad-hoc ops debugging | Keep eBPF tooling strictly optional and out of the core ID runtime binary |
   | Portability | Require kernel BTF (`/sys/kernel/btf/vmlinux`) and CO-RE relocations | Gracefully degrade to `/proc` and user-space OpenTelemetry metrics when unprivileged |
   | Privileges | Scope production tracers to `CAP_BPF` + `CAP_PERFMON` rather than full `CAP_SYS_ADMIN` | Never require elevated privileges for normal ID node operation |
   | Overhead control | Prefer in-kernel log2 latency histograms over per-event ring-buffer dumps | Cap ring-buffer memory and measure dropped-event counters explicitly |
