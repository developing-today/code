# `uftrace` (`v0.16`–`v0.18`, 2024–2026): `libmcount` / `plthook` Function-Graph Tracing, Patchable Entries, Rust Nightly `-Z instrument-mcount`, and QEMU `10.2` Plugin Integration vs. Perfetto, `Tracy` & `bpftrace`

- **Category:** Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Lane / Series:** Research Library Lane 3 — `research-library-lane3-b240-v1`
- **Researched:** 2027-01-02 (covers `uftrace` `v0.16`–`v0.18` and QEMU `10.2.4` `contrib/plugins/uftrace.c`)
- **Tracking:** `Refs #20785`

## Executive Summary

[`uftrace`](https://github.com/namhyung/uftrace) (authored by Namhyung Kim; [`v0.16`–`v0.17` in `NEWS`](https://github.com/namhyung/uftrace/blob/master/NEWS), `v0.18` in active use by Sep 2026 per [arXiv 2609.17179v1](https://arxiv.org/html/2609.17179v1)) is an exact Linux userspace **function-graph tracer** modeled after the Linux kernel's `ftrace`. Unlike sampling profilers (`perf`, `samply`) that statistically sample stacks at fixed intervals, `uftrace` intercepts every instrumented function entry and exit—plus dynamic-library PLT calls (`plthook`) and optional Linux kernel `ftrace` events (`-k`)—recording microsecond-resolution call trees, exact call counts, and DWARF-typed arguments/return values (`-a`).

For `developing-today/code` (`id`, `fleet`, `launchpad`, and native Roc/Rust/Zig runtimes), `uftrace` fills the gap between low-overhead statistical sampling (`samply`/`perf`) and manual source-level span instrumentation (`Tracy`/Perfetto SDK). Its ability to export Chrome/Perfetto timelines (`uftrace dump --chrome` -> `https://ui.perfetto.dev/`), run Python/LuaJIT post-processing scripts (`uftrace script`), and consume traces from **QEMU `10.2`'s `libuftrace.so` plugin** without recompiling target binaries makes it especially useful for deep execution-flow mapping and cross-architecture (`aarch64`/`x86_64`) performance debugging.

## Core Architecture & Dynamic-Linking Mechanics

1. **`LD_PRELOAD` `libmcount.so` & Compiler Entry Hooks:** When recording (`uftrace record`), `uftrace` injects `libmcount.so` into the target process via `LD_PRELOAD` ([`NOProbe`, IEEE 2026](https://www.computer.org/csdl/journal/tq/2026/02/11283063/2ckbPwYjUfm); [Fedora review](https://bugzilla.redhat.com/show_bug.cgi?id=2180989)). `libmcount` intercepts compiler-emitted prologue hooks:
   - Classic `-pg` (`mcount@plt`) or `-finstrument-functions` (`__cyg_profile_func_enter` / `__cyg_profile_func_exit`).
   - Low-overhead NOP prologues: `-fpatchable-function-entry=5` on `x86_64` (`=2` on `aarch64`), or GCC `-pg -mfentry -mnop-mcount` (5-byte NOPs), which `uftrace record -P <pattern>` selectively patches back into `mcount` calls at runtime ([`uftrace-record.md`](https://github.com/namhyung/uftrace/blob/master/doc/uftrace-record.md)).
   - Experimental full dynamic tracing (`-P .`) on `x86_64` and `AArch64` patches uninstrumented binaries without recompilation.
2. **PLT Library Call Hooking (`plthook`):** Even without recompiling glibc or third-party shared libraries, `libmcount` hooks Procedure Linkage Table (PLT) entries so calls into dynamic libraries (e.g., `getpid@plt`, allocator/I/O calls) appear seamlessly inside the call graph (disable via `--no-libcall` to cut trace volume).
3. **Trace Pipeline & Analysis Commands:** `uftrace` stores binary trace files in `uftrace.data/` (or streams over the network to `uftrace recv`) and provides `replay` (colored nested call tree), `report` (self/total time and call-count tables), `graph` (caller/callee graph), `tui` (interactive terminal UI), `script` (Python 3 / LuaJIT trace hooks), and `dump --chrome` (Perfetto/Chrome Trace Event JSON).
4. **Data-Volume Controls:** Exact tracing generates massive streams on hot loops; `uftrace` mitigates this with record/replay filters: `-t <duration>` (time threshold), `-D <depth>` (call-depth cap), `-F`/`-N` (include/exclude function subtrees), `--no-libcall`, and separate-debug-file support (`v0.16`) plus global watchpoints (`v0.17`).

## Rust Instrumentation & Cross-Platform / QEMU Workflows

- **Rust requires Nightly `-Z instrument-mcount`:** As verified through `rustc 1.95` ([Rust `uftrace` instrumentation guide](https://gist.github.com/captivus/0a14be7e9ba65a7305f95d6ac0b8b6c7)), `-Z instrument-mcount` remains an unstable nightly flag (`-C instrument-mcount` is rejected on stable). A dedicated Cargo profile (`debug = "full"`, `strip = false`, `lto = "off"`) built into an isolated `CARGO_TARGET_DIR=target-uftrace` keeps normal release builds clean.
- **Verification gotcha on glibc Rust binaries:** Instrumented glibc Rust binaries import versioned `U mcount@GLIBC_X.Y.Z` (not bare `U mcount`) and contain tens of thousands of `call.*<mcount@plt>` sites—checking `objdump -d` prevents wasting runs on silently uninstrumented binaries.
- **QEMU `10.2.4` `libuftrace.so` Plugin (Zero-Recompile Cross-Arch Tracing):** [QEMU `10.2.4`](https://qemu.readthedocs.io/en/stable-10.2/about/emulation.html) ships `contrib/plugins/uftrace.c`, which emits `uftrace`-compatible binary traces for both `aarch64` and `x64` in **user mode and full-system boot mode** (`5x–15x` TCG overhead, relying on frame pointers). Traces pipe directly through `uftrace --time-range=start~end` and `uftrace dump --chrome | gzip` into `https://ui.perfetto.dev/`—enabling full-boot or cross-compiled binary call-graph inspection without `-pg` or nightly `rustc`.

## Failure Modes & Limitations

1. **Inlined & closure frames disappear:** Compiler inlining hides helper and Rust closure boundaries (`lto = "off"` mitigates cross-crate inlining, but intra-crate inlining still collapses tiny functions).
2. **ARMv7 Rust exit-hook bug (`#1996`):** On `armv7-unknown-linux-gnueabihf` with `RUSTFLAGS="-Z instrument-mcount -C passes=ee-instrument<post-inline>"`, [`uftrace` `v0.17` issue #1996 (Apr 2025)](https://github.com/namhyung/uftrace/issues/1996) documented that `uftrace` records Rust function entries but fails to detect function exits (leaving scopes unclosed), whereas `x86_64` works cleanly.
3. **Zygote / FD-closing & `LD_PRELOAD`-stripping processes (`#642`):** Sandboxed multi-process apps (e.g., Chromium/WebView zygotes) that strip `LD_PRELOAD` or close inherited file descriptors can break `libmcount`'s internal pipe fd or trigger `plthook_exit` assertions ([issue #642](https://github.com/namhyung/uftrace/issues/642)).
4. **Linux-only & hot-loop overhead:** Native `uftrace` is Linux-only (x86_64, AArch64, ARM, etc.) and unsuitable for always-on production services without strict `-t` / `-P` filtering.

## Comparison Against Lane 3 Tracers & Profilers

| Tool                            | Capture Mechanism                                                             | Exact Call Counts & Full Graph   | Kernel + Userspace Correlation | Rust Requirement                                         | Primary Sweet Spot                                                              |
| :------------------------------ | :---------------------------------------------------------------------------- | :------------------------------- | :----------------------------- | :------------------------------------------------------- | :------------------------------------------------------------------------------ |
| **`uftrace` (`v0.16`–`v0.18`)** | `LD_PRELOAD` `libmcount` + `plthook` / `-P` NOP patch (or QEMU `10.2` plugin) | **Yes** (every entry/exit + PLT) | Yes (`-k` ftrace, root)        | Nightly `-Z instrument-mcount` (or `-P .` / QEMU plugin) | Deep local execution-flow mapping, DWARF args/returns, Perfetto timeline export |
| **`samply` / `perf`**           | Statistical PMU/timer stack sampling                                          | No (sampled)                     | Yes (`perf`)                   | Stable + DWARF / frame pointers                          | Low-overhead CPU hotspot profiling in dev & staging                             |
| **`Tracy` (`tracy-client`)**    | Manual/macro source spans + sampling                                          | Only instrumented spans          | Context switches               | Stable crate (`tracy-client`)                            | Real-time 60+ FPS frame timelines & game/UI profiling                           |
| **Perfetto (`v59`)**            | System daemon + Rust SDK track events                                         | Instrumented spans / atrace      | Yes (Android & Linux)          | Stable SDK                                               | Production Android (`id`) + Linux system-wide tracing                           |
| **`bpftrace` (`0.24`–`0.27`)**  | eBPF `uprobe`/`kprobe`/tracepoints                                            | Targeted probes only             | Yes (native eBPF)              | None (DWARF/BTF)                                         | Production-safe ad-hoc kernel/user latency & syscall probes                     |

## Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`, Roc)

- **Opt-in Cargo `uftrace` profile for Rust execution-flow debugging:** Keep a non-default Cargo profile (`debug = "full"`, `lto = "off"`, `strip = false`) and run `CARGO_TARGET_DIR=target-uftrace RUSTFLAGS="-Z instrument-mcount" cargo +nightly build` when mapping unexpected call paths or latency spikes in `fleet`/`launchpad` services, then filter with `uftrace record --no-libcall -t 100us` and inspect in `ui.perfetto.dev`.
- **QEMU `10.2` `libuftrace.so` for AArch64 / Roc / Zig cross-arch tracing:** Use QEMU's `libuftrace.so` plugin with frame pointers enabled to capture exact `aarch64` call graphs of Roc/Zig/Rust Linux binaries without needing nightly `-Z instrument-mcount` or target hardware.
- **Avoid for Android (`id`) and production daemons:** Keep Android tracing on Perfetto and production Linux probing on `bpftrace` / `perf`.

## Related Research Catalog Entries

- [`bpftrace` `0.24`–`0.27` (2025–2026): BTF-First BPF, C Imports, `dw_ustack`, `.eh_frame`, LLVM 23 & ARM64 vs. Aya, `perf` & OTel eBPF](./bpftrace-024-to-027-2025-2026-btf-first-bpf-c-imports-dw-ustack-eh-frame-capabilities-llvm23-arm64-appimage-and-vs-aya-perf-otel-ebpf-for-rust-zig-and-fleet-2026.md)
- [Perfetto `v59`: Android/Linux Tracing, Rust SDK & PerfettoSQL](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- [`samply` and `bytehound`: Rust CPU & Memory Profiling vs. `perf`](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [`Tracy` `0.13.1` & Rust `tracy-client`: Tracing Feature Flags & Security Boundaries vs. Perfetto and `samply`](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
- [`Tracy` `0.14.0`–`0.15.1` (Dec 2026), `motiejus/zig1c`, `wild` `0.11.0` & Kotlin `2.5.0` Refresh](./tracy-0140-to-0151-dec-2026-motiejus-zig1c-and-wild-0110-kotlin-250-refresh-2026.md)
- [`wild` Linker & `libwild` (2025–2026): Rust Linker Default, Wasm, Linker-Plugin LTO & vs. `mold`/`lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
