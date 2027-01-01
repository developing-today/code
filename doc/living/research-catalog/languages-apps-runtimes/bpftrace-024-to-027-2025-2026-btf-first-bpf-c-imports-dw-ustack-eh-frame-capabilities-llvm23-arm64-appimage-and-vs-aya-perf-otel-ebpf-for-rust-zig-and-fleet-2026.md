# bpftrace 0.24 to 0.27 (2025–2026): BTF-First Pipeline, `.bpf.c` Imports, `dw_ustack()` `.eh_frame` Unwinding, Linux Capabilities, LLVM 23, ARM64 AppImage, and Decision Boundaries vs. Aya, `perf`, and OTel eBPF Profiler

- **Category**: `languages-apps-runtimes` (Research Library Lane 3)
- **Status**: `completed`
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-03-30`
- **Issue Reference**: `Refs #20785`
- **Applies To**: `Fleet`, `id`, `Launchpad`, `Super`, Rust/Zig/Roc Linux performance engineering, Nix/Cloudflare CI

## 1. Executive Summary

Between 2025 and late 2026, `bpftrace` (Apache-2.0, hosted under `bpftrace/bpftrace`) evolved across four major releases—**0.24**, **0.25** (March 2026, 397 commits), **0.26** (mid-2026), and **0.27** (September–October 2026)—from a single-file ad-hoc DTrace-inspired one-liner tool into a modular, BTF-first, capability-scoped dynamic tracing language. The most consequential architectural shifts for Rust, Zig, and Roc systems engineering are:

1. **BTF-first kernel type resolution & DWARF slimming**: Kernel tracepoint `args` and rawtracepoints now require kernel BTF (`#3944`, `#4864`), while most non-uprobe DWARF code was removed (`#3921`, `#3950`), cutting startup overhead and dependency complexity.
2. **Composable `.bt`, `.h`, and `.bpf.c` imports (0.26)**: Scripts can now `import` reusable `.bt` modules, C headers (`.h`), and compiled BPF C subprograms (`.bpf.c`) linked directly into the generated BPF object.
3. **Experimental DWARF `.eh_frame` userspace unwinding (`dw_ustack()`, 0.26) & `build_id` stack mode (0.25)**: Enables userspace stack traces on x86_64 binaries compiled without frame pointers (via `-p`, `-c`, or `--dwarf-pid`), alongside `build_id` + offset emission (`#4912`) and optional `blazesym` symbolication for stripped Rust/Zig binaries.
4. **Least-privilege capabilities & modern toolchain support (0.25–0.27)**: Hardcoded root checks were replaced with Linux capability checks (`CAP_BPF`, `CAP_PERFMON`, `CAP_DAC_READ_SEARCH`, `CAP_DAC_OVERRIDE`, `#4773`), `uaddr` gained PIE and shared-library symbol support (`#4727`), LLVM 23 codegen bugs were fixed (`#5372`), session probes were fixed for Linux 7.0+, and `0.27` shipped the first official statically built **ARM64 AppImage** alongside x86_64 (`#5213`).

**Bottom-line fit**: Use `bpftrace 0.27` for **interactive incident triage, ad-hoc kernel/uprobe latency histograms, and short-lived diagnostic scripts** on Linux x86_64/ARM64 hosts (`Fleet` nodes, local Linux/Nix dev shells). Do **not** use `bpftrace` as a permanent production telemetry daemon (use pure-Rust [Aya](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md) or [OpenTelemetry eBPF Profiler](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md)), deterministic CI regression gating (use [Gungraun](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)), or Android app profiling (use [Perfetto](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)).

## 2. Architecture & Compilation Pipeline

`bpftrace` compiles high-level tracing scripts into Linux eBPF bytecode at runtime (or ahead-of-time via experimental AOT support) using a multi-stage pipeline:

1. **Frontend & Parser (rewritten in 0.26)**: Parses probe attachpoints (`kprobe`, `kretprobe`, `fentry`/`fexit`, `tracepoint`, `rawtracepoint`, `uprobe`/`uretprobe`, `usdt`, `profile`, `interval`, `hardware`, `software`), hygienic macros (`macro`), named records, map declarations (`let @m = lruhash(N);`), and `import "<path>";` directives. The 0.26 parser resolved long-standing ambiguities around C-style casts and `typeof`-style expressions (`#5092`).
2. **Type System & Metadata Resolution**:
   - **Kernel types**: Resolved primarily from `/sys/kernel/btf/vmlinux` and module BTF (`bpftrace -lv 'struct ...'` prints the defining kernel module as of 0.27). Kernel headers are no longer required for modern BTF-enabled kernels.
   - **Userspace types & symbols**: DWARF is retained specifically for `uprobe` argument parsing (including abstract origins fixed in `#5344`), statement probes (`uprobe:binary@file:line[:col]`), and `dw_ustack()` `.eh_frame` unwind tables. Symbol resolution optionally uses **`blazesym`** when present at build time (introduced in 0.24), enhancing `ustack`/`kstack` output with debug info automatically (`#3999`).
3. **Code Generation & Linking**: Emits LLVM IR (compatible with LLVM 23 as of 0.27, `#5372`), compiles to BPF ELF objects, and links any imported `.bpf.c` object subprograms alongside the script's generated BPF programs.
4. **Kernel Loading & Transport**: Links against a vendored `libbpf` submodule by default (`#4688`), checks required capabilities rather than UID 0 (`#4773`), verifies and attaches programs via `bpf(2)`, and requires **`BPF_MAP_TYPE_RINGBUF`** (`#3974`) for kernel-to-userspace event streaming (replacing legacy perf-buffer paths).

## 3. Release Evolution (0.24 to 0.27, 2025–2026)

| Release             | Window                 | Headline Capabilities & Breaking Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| :------------------ | :--------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0.24.x**          | 2025                   | Hygienic macros; `getopt()` named CLI params (`-- --key=val`); `tseries` CLI time-series map; explicit map declarations (`let @a = lruhash(100)`); range `for` loops, booleans, duration literals (`interval:1s`); `-p` applies to all probes; automatic session kprobes; error-by-default on failed probe attachment (`missing_probes`); `blazesym` symbolication support; rawtracepoint `args` require BTF; majority of non-uprobe DWARF dropped (`#3921`, `#3950`); `BPF_MAP_TYPE_RINGBUF` required (`#3974`).                    |
| **0.25.0 / 0.25.1** | Mar 2026 (397 commits) | Named Records (`(color="green", size=2)`); `--fmt` script formatter (`#4621`); `build_id` stack mode for `ustack` (`#4912`); root check replaced with `CAP_BPF` / `CAP_PERFMON` / `CAP_DAC_READ_SEARCH` / `CAP_DAC_OVERRIDE` (`#4773`); `uaddr` supports PIE & dynamic library symbols (`#4727`); vendored `libbpf` (`#4688`); macros & map declarations stabilized (`#4818`, `#5005`); `args` in tracepoints require BTF (`#4864`); **GPL-compatible script license restriction** (`#4677`); `exit()` forbidden in loops (`#4587`). |
| **0.26.0**          | Mid-2026               | Rewritten parser; **`import "<path>";`** for `.bt`, `.h`, and `.bpf.c` subprograms; address-of operator `&` (stabilized in `#5185`); **`dw_ustack()`** DWARF `.eh_frame` userspace unwinding (unstable, x86_64 only); **statement probes** (`uprobe:binary@file:line[:col]`); `write_user()` (`--unsafe`), `is_err()`, `signal_name()`, `leader_{tid,comm}`.                                                                                                                                                                         |
| **0.27.0**          | Sep–Oct 2026           | First official static **ARM64/AArch64 AppImage** alongside x86_64 (`#5213`); **Linux 7.0+ session probes fix**; **LLVM 23** large `max_strlen` BPF object fix (`#5372`); `str_concat()`, `container_of()`, `config` builtin, `reg("pc")` alias; uprobe DWARF abstract-origin arg resolution (`#5344`); `-lv` prints kernel module name; compile-time warnings routed to `stderr` so JSON output stays valid (`#5376`).                                                                                                               |

_Fact vs. Inference_: All release items, issue numbers, and breaking changes above are verified directly from the official `bpftrace` 0.24–0.27 release notes and GitHub `CHANGELOG.md`.

## 4. Design Trade-offs, Failure Modes & Security Boundaries

### 4.1 Language & Kernel Coupling Trade-offs

- **Pre-1.0 language churn**: Because `bpftrace` remains `< 1.0`, every minor release between 0.24 and 0.27 introduced breaking changes (e.g., `exit()` banned in loops, `sarg` removed, `pcomm` changed to `task.real_parent.comm`, subtraction/decrement returning `int64` instead of `uint64`, `strcontains`/`has_key` returning booleans). Teams storing `.bt` runbooks in git should pin the `bpftrace` minor version in Nix or container images.
- **GPL license enforcement (`#4677`)**: Starting in 0.25, `bpftrace` restricts script licenses to GPL-compatible identifiers because BPF helpers such as `bpf_probe_read_kernel` and `fentry` kfuncs require a GPL-compatible BPF program license in the Linux kernel. Proprietary diagnostic scripts cannot bypass kernel helper licensing.
- **BTF & Ringbuf kernel floor**: Dropping legacy DWARF paths and requiring `BPF_MAP_TYPE_RINGBUF` (`#3974`) and kernel BTF simplifies maintenance and cuts memory overhead, but breaks older stripped embedded kernels lacking `CONFIG_DEBUG_INFO_BTF=y` or ringbuf support (Linux `< 5.8`).

### 4.2 Userspace Unwinding (`ustack` vs. `dw_ustack`) & PIE/DLL Boundaries

- **Frame-pointer `ustack()`**: Fast and architecture-agnostic, but truncates Rust and Zig call stacks unless compiled with `-C force-frame-pointers=yes` (Rust) or `-fno-omit-frame-pointer` (Zig/C).
- **DWARF `dw_ustack()` (0.26–0.27)**: Unwinds via `.eh_frame` without frame pointers, which is valuable for stock release binaries. However, verified limitations in 0.27 are strict:
  - **x86_64 only** (no AArch64 support yet).
  - **Unstable** (requires `config = { unstable_dw_ustack=enable }` to silence warnings).
  - **Target-scoped**: Requires `-p`, `-c`, or `--dwarf-pid` so `bpftrace` can pre-parse `.eh_frame` tables for the target process; it is not a system-wide zero-config unwinder like [OpenTelemetry eBPF Profiler](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md).
- **PIE & dynamic libraries**: `uaddr` gained PIE and shared-library symbol resolution in 0.25 (`#4727`), and `build_id` stack mode (`#4912`) lets downstream symbolizers (such as [blazesym](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)) resolve stripped `.so` frames offline via ELF `NT_GNU_BUILD_ID`.

### 4.3 Security & Operational Failure Modes

- **Least-privilege capabilities vs. `--unsafe`**: Replacing the UID 0 check with `CAP_BPF`, `CAP_PERFMON`, `CAP_DAC_READ_SEARCH`, and `CAP_DAC_OVERRIDE` (`#4773`) enables non-root debug sidecars on Kubernetes/Talos, but `CAP_BPF` + `CAP_PERFMON` still allow reading arbitrary kernel memory. Never grant `--unsafe` (which unlocks `write_user()` and `system()`) in shared or multi-tenant environments.
- **Standalone binary & packaging caveats**: Upstream issue `#5226` tracked a regression in standalone binary release assets starting in `0.25.0`, and `#5110` documented runtime test script friction with Nix flakes. Validate the exact Nix derivation or 0.27 AppImage against the target kernel before relying on it in incident response.
- **Hot-path uprobe overhead**: Attaching `uprobe`/`uretprobe` to high-frequency Rust or Zig leaf functions triggers kernel trap/breakpoint transitions (`int3`/`brk` or optimized uprobes on newer kernels) on every call, which can distort microsecond-scale latency. Prefer kernel tracepoints, `fentry`/`fexit`, USDT probes (with kernel uprobe refcounting, `#4199`), or time-based `profile:hz:99` sampling for hot paths.

## 5. Performance & Overhead Characteristics

- **Verified facts**: `bpftrace` aggregates histograms (`hist`, `lhist`, `tseries`), counters, and maps in-kernel via eBPF maps and streams only summaries or filtered events over `BPF_MAP_TYPE_RINGBUF`. Targeting a single process with `-p` caches only that process's symbols (0.24+), reducing startup latency and RSS.
- **Benchmark transparency (distinguishing claims from measurements)**: As noted in independent 2026 tool reviews (`faun.dev`), the `bpftrace` project describes in-kernel eBPF execution as low-overhead, **but publishes no standardized cross-kernel overhead benchmark suite in its README**. In practice, overhead is dominated by _probe frequency_ (e.g., 99 Hz sampling vs. 100k/s `uprobe` traps) and _unwinding method_ (`ustack` vs. `dw_ustack`), so any production attachment on `Fleet` must be validated on staging workloads first.

## 6. Cross-Platform, Android, Wasm & Nix Implications

- **Linux-only boundary**: `bpftrace` depends directly on the Linux eBPF subsystem, `libbpf`, and kernel BTF; it does not run natively on macOS, Windows, or WebAssembly/Cloudflare Workers.
- **Android / AArch64**: Upstream RFC `#5310` (_Support building bpftrace for Android/AArch64_, opened August 2026) explores cross-compiling `bpftrace` and pushing it via `adb push` to rooted/debug Android devices. Until Android NDK/Bionic builds stabilize—and because production Android devices restrict `CAP_BPF`—**Perfetto** remains the primary tracing stack for `id` on Android, with `bpftrace` reserved for rooted kernel/AOSP debugging.
- **ARM64 Linux & Talos/Nix**: The 0.27 static **ARM64 AppImage** (`#5213`) simplifies ad-hoc debugging on ARM64 Linux servers and homelab nodes. On **Nix**, `bpftrace` should be pinned via nixpkgs (accounting for LLVM 23 compatibility in 0.27 and verifying `blazesym` linkage for Rust symbolication).

## 7. Comparison Matrix: `bpftrace 0.27` vs. Adjacent Tracing & Profiling Tools

| Tool                                                                                                                                                                              | Primary Role                                               | Overhead Profile                                    | Unwinding Without FP                               | Language / Ecosystem                         | Best Fit in `developing-today/code`                                             |
| :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :-------------------------------------------------- | :------------------------------------------------- | :------------------------------------------- | :------------------------------------------------------------------------------ |
| **`bpftrace 0.27`**                                                                                                                                                               | Interactive ad-hoc kernel + userspace tracing & histograms | Low for sampling/tracepoints; high on hot `uprobe`s | `dw_ustack()` (x86_64 only, unstable, per-PID)     | `.bt` DSL + `.h`/`.bpf.c` imports (C++/LLVM) | Incident triage, live syscall/io/lock latency histograms on `Fleet` Linux nodes |
| **[Aya 0.16](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md)**                                                                                            | Permanent, type-safe custom eBPF agents & TC/XDP programs  | Very low (compiled Rust eBPF, zero runtime LLVM)    | Custom / userspace helper                          | Pure Rust (no C/LLVM runtime on host)        | Long-running `Fleet` telemetry agents, network/TC policy, Talos daemons         |
| **[OTel eBPF Profiler](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md)** | Always-on fleet-wide continuous CPU profiling              | Very low (~1–2% CPU at ~19–97 Hz)                   | Native DWARF `.eh_frame`, SFrame v3, JIT unwinders | Go/C eBPF DaemonSet (OTLP Profiles)          | Continuous production CPU flamegraphs across `Fleet` & `Launchpad` clusters     |
| **[`samply`](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md) / `perf`**                                                                                         | Developer local CPU/off-CPU profiling                      | Low (PMU sampling)                                  | DWARF / FP via `perf_event_open`                   | Rust (`samply`) / C (`perf`)                 | Local Rust/Zig/Roc hot-loop profiling on developer workstations                 |
| **[Perfetto v59](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)**                                                                                         | Timeline tracing (Android + Linux + Rust SDK)              | Low–moderate (ring buffer)                          | Android unwinder / atrace                          | C++ / Rust SDK / PerfettoSQL                 | `id` Android app startup, UI frame pacing, and `roc-arcade` traces              |
| **[Tracy 0.13.1](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)**                                             | Nanosecond instrumented frame & zone profiling             | Low when compiled-in for dev builds                 | Frame/zone instrumentation                         | C++ / `tracy-client` (Rust)                  | Real-time `roc-arcade` frame-budget debugging (never ship enabled in prod)      |

## 8. Concrete Relevance & Actionable Recommendations

1. **`Fleet` & Homelab Linux Debugging**: Package `bpftrace 0.27` (with `blazesym` enabled and LLVM 23 fixes) in a dedicated debug container/Nix devShell using `CAP_BPF`, `CAP_PERFMON`, `CAP_DAC_READ_SEARCH`, and `CAP_DAC_OVERRIDE`—never `--unsafe`—for live kernel, disk, and network triage.
2. **Rust, Zig & Roc Binary Hygiene**: Preserve `-C force-frame-pointers=yes` (or ship `.eh_frame` + split DWARF + ELF `build_id`) in staging/release profiles so both `ustack(build_id)` and `dw_ustack()` produce actionable symbolicated stacks via `blazesym` without rebuilding.
3. **Reusable `.bt` + `.bpf.c` Runbooks**: Leverage `0.26` `import` support and `0.25` `--fmt` + `getopt()` to keep version-pinned, modular `.bt` diagnostic scripts for `Fleet` latency investigations, while routing any always-on metric collection to `Aya` or `OpenTelemetry eBPF Profiler` (avoiding `bpftrace` as a daemon).
4. **LLVM 23 & Linux 7.0 Readiness**: Because `developing-today/code` tracks [LLVM 22–23](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md) for Roc/Zig/Rust toolchains, floor any Nix `bpftrace` pin at **>= 0.27.0** to include the LLVM 23 `max_strlen` fix (`#5372`), ARM64 AppImage support (`#5213`), and Linux 7.0+ session probe fixes.

## 9. Primary Sources & Related Catalog Entries

### Primary Sources

- [bpftrace 0.27 Release Notes](https://bpftrace.org/release-027-notes) — ARM64 static AppImage, Linux 7.0+ session probes, `str_concat()`, `container_of()`, `config`, `-lv` module names.
- [bpftrace 0.26 Release Notes](https://bpftrace.org/release-026-notes) — New parser, `.bt`/`.h`/`.bpf.c` imports, `&` address-of, `dw_ustack()` DWARF `.eh_frame` unwinding, statement probes, `write_user()`.
- [bpftrace 0.25 Release Notes](https://bpftrace.org/release-025-notes) — 397 commits, Records, `--fmt`, `build_id` stack mode, capability checks, stabilized macros & map declarations.
- [bpftrace 0.24 Release Notes](https://bpftrace.org/release-024-notes) — Hygienic macros, `getopt()`, `tseries`, map declarations, automatic session kprobes, BTF rawtracepoints.
- [bpftrace Standard Library (0.27)](https://bpftrace.org/docs/release_027/stdlib) — `dw_ustack` x86_64/flag constraints, `is_err`, `getopt`, `cgroup_path`.
- [bpftrace/bpftrace CHANGELOG.md](https://github.com/bpftrace/bpftrace/blob/master/CHANGELOG.md) — PR-level history (`#3921`, `#3974`, `#4677`, `#4727`, `#4773`, `#4864`, `#5213`, `#5344`, `#5372`, `#5376`).
- [bpftrace/bpftrace Issues](https://github.com/bpftrace/bpftrace/issues) & [RFC #5310 (Android/AArch64)](https://github.com/bpftrace/bpftrace/issues/5310) — Open RFCs (`#4902` `eh_frame`, `#5110` Nix flake tests, `#5226` standalone binary asset, `#5310` Android/AArch64).
- [FAUN.dev: bpftrace vs sysdig (2026)](https://faun.dev/toolbox/bpftrace-vs-sysdig/) — Release cadence verification (0.25–0.27 Mar–Sep 2026) and explicit note on absence of README overhead benchmarks.

### Related Catalog Entries

- [Aya 0.16 Pure-Rust eBPF, BTF CO-RE, Map Pinning & Type-Safe TC](./aya-016-pure-rust-ebpf-btf-core-map-pinning-and-type-safe-tc-2026.md)
- [OpenTelemetry eBPF Profiler & Stack Unwinding (DWARF `.eh_frame`, SFrame v3, Frame Pointers, GCS/CET)](./opentelemetry-ebpf-profiler-and-stack-unwinding-2025-2026-dwarf-eh-frame-sframe-v3-frame-pointers-and-hardware-gcs-cet-for-rust-zig-and-fleet-2026.md)
- [Blazesym 0.2.7 Split DWARF, DWP Limits, GSYM & Nix Debuginfod Symbolication](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)
- [Perfetto v59 Android/Linux Tracing, Rust SDK & PerfettoSQL](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- [Samply & Bytehound Rust CPU/Memory Profiling vs. `perf`](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [Tracy 0.13.1 & `tracy-client` Security Boundaries vs. Perfetto & Samply](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
- [LLVM 22 to 23, ClangIR, BOLT & Roc/Zig Compiler Late 2026](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- [Gungraun 0.18–0.19 Deterministic Valgrind/Callgrind, Linux `perf` & CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
