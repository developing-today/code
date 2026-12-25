# Tracy Profiler 0.13.1 & Rust `tracy-client` / `tracing-tracy` (2025–2026): Feature Flags, Security Boundaries, and Positioning vs. Perfetto & Samply

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Batch / Series**: `lane3-b071` (`research-library-lane3-b071-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Tracy Profiler Releases (`wolfpld/tracy`, BSD-3-Clause)](https://github.com/wolfpld/tracy/releases)
  - [FreeBSD FreshPorts `devel/tracy` release timeline (`0.13.0` → `0.13.1`)](https://www.freshports.org/devel/tracy/)
  - [`nagisa/rust_tracy_client` repository & version matrix](https://github.com/nagisa/rust_tracy_client)
  - [`tracing-tracy` v0.12.0 on crates.io](https://crates.io/crates/tracing-tracy)
  - [`tracing-tracy` API & feature-flag documentation on docs.rs](https://docs.rs/tracing-tracy/latest/tracing_tracy/index.html)
  - [`tracy-client` v0.18.5 on crates.io](https://crates.io/crates/tracy-client/range/%5E0.18)
  - [Zed `ztracing/Cargo.toml` optional `ondemand` gating pattern](https://github.com/zed-industries/zed/blob/main/crates/ztracing/Cargo.toml)

## Executive Summary

**Tracy** (`wolfpld/tracy`, BSD-3-Clause) is a real-time, nanosecond-resolution hybrid frame and sampling profiler covering CPU zones, GPU queues (OpenGL, Vulkan, Direct3D 11/12, OpenCL), memory allocations, lock contention, context switches, and frame captures. Between **v0.12.0** (June 2025), **v0.13.0** (November 26, 2025), and **v0.13.1** (January 24, 2026), Tracy added ARM64 Windows release binaries, GPU zone diffing in the trace-compare view, heuristic call-stack reconstruction for zones captured without inline stacks (when sampling is enabled), link-time macro mismatch checks, Android long-username memory-corruption fixes, and an explicit security-model section in the manual.

For Rust workspaces (`developing-today/code`, native desktop/game engines, and mixed Rust/C++/Zig binaries), the official binding stack (`tracy-client-sys` → `tracy-client` `v0.18.5` → `tracing-tracy` `v0.12.0`, published August 24, 2026; MSRV `1.70.0`) delivers low-friction frame and span profiling—but carries **three non-negotiable engineering boundaries** that distinguish it from [Perfetto v59](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md), [Samply & Bytehound](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md), and [Gungraun CI regression gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md):

1. **Strict Wire-Protocol Version Lockstep**: Tracy's client and server protocol does not guarantee cross-minor compatibility; `Cargo.toml` / `Cargo.lock` must pin `tracy-client-sys` to the exact Tracy server version used by developers.
2. **Hard Security & Exfiltration Boundary**: By default, an enabled Tracy client can transfer **source files and disassembly** over the socket (`code-transfer`) and advertise itself via **LAN UDP broadcast** (`broadcast`). Release or untrusted-network binaries must **never** ship with `TRACY_ENABLE` / `enable` active; local dev builds should pair `enable` with `only-localhost` and `ondemand`.
3. **Profiling, Not Observability**: `tracing-tracy` maps `tracing` span entry/exit cleanly, but maps events to Tracy messages (which degrade at high volume) and cannot replace `tracy-client` directly for plots, GPU zones, or allocator hooks.

## 1. Tracy `0.13.0` → `0.13.1` Technical Highlights (2025–2026)

Per the [wolfpld/tracy release notes](https://github.com/wolfpld/tracy/releases) and [FreshPorts `devel/tracy` timeline](https://www.freshports.org/devel/tracy/):

| Area | `0.13.0` / `0.13.1` Change | Operational Impact for `developing-today/code` |
| --- | --- | --- |
| **Platform & Build Coverage** | Added **ARM64 Windows** CI and release binaries; improved CMake/Meson/Python version handling; removed no-op `TRACY_DELAYED_INIT`. | Unblocks native ARM64 Windows desktop/runtime profiling without x64 emulation overhead. |
| **GPU & Trace Comparison** | Trace compare window now displays and diffs **GPU zones**; fixed D3D12 readback buffer error. | Enables apples-to-apples frame-time diffing for ROC Arcade / Vulkan / D3D12 rendering regressions. |
| **Call Stacks & Sampling** | Heuristic call-stack reconstruction for zones captured without call stacks (requires sampling); external frames hidden by default except in wait stacks; added `TRACY_NO_WAIT_STACKS` compile-time macro. | Cuts instrumentation overhead on hot Rust/Zig loops while retaining caller attribution when sampling is active. |
| **Correctness & Edge Cases** | Fixed Android memory corruption on long usernames; fixed macOS client deadlock in `getaddrinfo`; fixed profiler shutdown race; fixed wrong signature under `TRACY_DEBUGINFOD`; improved link-time macro mismatch detection; added `TRACY_HAS_CUSTOM_GETENV` and `TRACY_IGNORE_MEMORY_FAULTS`. | Safer cross-platform client behavior on Android/macOS/Linux and fewer silent ABI/macro mismatches in mixed Rust+C++ builds. |
| **Documentation & Export** | Added explicit **security model** note to manual; documented that memory-allocation reporting requires a lock, manual lifetime requires explicit shutdown, and on-demand boundary behavior; added `truncated mean` to `csvexport`. | Clearer contract for custom allocator wrappers (see [Rust allocators](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)) and automated CSV exports. |

## 2. Rust Client Stack (`rust_tracy_client`, `tracy-client` `0.18.5`, `tracing-tracy` `0.12.0`)

The [`nagisa/rust_tracy_client`](https://github.com/nagisa/rust_tracy_client) workspace exposes three layered crates:

- **`tracy-client-sys`**: Raw FFI bindings compiling Tracy's C++ client; **pins the Tracy wire protocol version**.
- **`tracy-client` (`v0.18.5`, Aug 24, 2026)**: Safe Rust API for zones, frame marks, plots, locks, GPU contexts, and custom memory-allocation hooks (`crates.io/crates/tracy-client`).
- **`tracing-tracy` (`v0.12.0`, Aug 24, 2026; MSRV `1.70.0`, 548 SLoC)**: `tracing_subscriber::Layer` adapter (`TracyLayer::default()`) bridging existing `tracing` spans into Tracy zones (`crates.io/crates/tracing-tracy`).

### Feature-Flag & Security Matrix (`tracing-tracy` / `tracy-client`)

Per [`docs.rs/tracing-tracy`](https://docs.rs/tracing-tracy/latest/tracing_tracy/index.html) and the [Zed `ztracing` Cargo gating pattern](https://github.com/zed-industries/zed/blob/main/crates/ztracing/Cargo.toml):

| Rust Feature Flag | Upstream Tracy Macro | Security / Overhead Effect | Recommended Workspace Policy |
| --- | --- | --- | --- |
| `enable` | `TRACY_ENABLE` | Activates profiling client & opens listener socket. | **Opt-in Cargo feature only** (never in default or release feature sets); gate under `cfg(not(target_family = "wasm"))`. |
| `only-localhost` | `TRACY_ONLY_LOCALHOST` | Restricts client listener to loopback (`127.0.0.1` / `::1`). | **Enable by default** inside any workspace `tracy` dev feature. |
| `ondemand` | `TRACY_ON_DEMAND` | Buffers/streams trace data only while a Tracy GUI/capture client is attached. | **Enable by default** for long-lived dev servers/editors (matches Zed's `ztracing` pattern). |
| `broadcast` (disable via `default-features = false`) | `TRACY_NO_BROADCAST` | Controls LAN UDP presence announcements. | **Disable** unless explicitly profiling a remote LAN test device. |
| `code-transfer` (disable via `default-features = false`) | `TRACY_NO_CODE_TRANSFER` | Allows connected profiler to fetch source code and disassembly from the target. | **Disable** on shared networks or staging builds containing proprietary code. |
| `fibers` | `TRACY_FIBERS` | Enables fiber/async-task span migration across OS threads. | Enable when profiling Tokio/async work-stealing runtimes. |
| `flush-on-exit` / `manual-lifetime` | `TRACY_NO_EXIT` / `TRACY_MANUAL_LIFETIME` | Ensures short-lived CLI runs flush before exit (`flush-on-exit` is incompatible with `manual-lifetime`). | Use `flush-on-exit` for short CLI benchmarks; `manual-lifetime` only when explicitly managing shutdown order. |
| `verify` | `TRACY_VERIFY` | Validates zone nesting at runtime (~50% overhead on 0-callstack spans). | Debug/CI sanity checks only; never enable during latency benchmarking. |
| `sampling`, `system-tracing`, `context-switch-tracing` | System/HW sampling flags | Captures OS context switches & sampling stacks (required for `0.13` heuristic stack reconstruction). | Enable on Linux/Windows dev boxes with appropriate `perf_event_paranoid`/ETW privileges. |

## 3. Positioning vs. Perfetto, Samply, Gungraun, and PGO/BOLT

Each profiler in the Lane 3 catalog solves a distinct part of the performance-engineering loop—using Tracy where another tool fits better creates either security exposure or noisy CI results:

| Tool / Stack | Capture Model | Best Fit | Avoid For |
| --- | --- | --- | --- |
| **Tracy `0.13.1` + `tracy-client` / `tracing-tracy`** | Compile-time instrumentation + optional OS sampling + GPU/lock/alloc hooks | Interactive frame-time debugging (games, GUIs, editors, audio/render loops), live GPU zone diffing, fine-grained Rust+C++ lock/alloc attribution | Production telemetry, untrusted networks, deterministic CI pass/fail gates |
| **[Perfetto v59](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)** | System-wide ring-buffer tracing (`ftrace`, Android HAL/atrace, Rust SDK) + PerfettoSQL | Android app + kernel + Binder + GPU full-system traces, fleet-safe production/field captures, SQL-based trace queries | Sub-microsecond interactive live frame streaming on desktop |
| **[Samply & Bytehound](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)** | Zero-instrumentation CPU sampling (`perf`/macOS DTrace/ETW → Firefox Profiler) & LD_PRELOAD heap tracking | Ad-hoc profiling of unmodified release binaries (including [PGO/BOLT](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md) builds) with zero binary/network surface | Correlating GPU queues, custom locks, or frame boundaries |
| **[Gungraun (`0.18`–`0.19`)](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)** | Deterministic Valgrind/Callgrind instruction & cache simulation | Noise-free PR/CI regression gates on pure CPU/algorithm kernels | Wall-clock I/O, GPU, async scheduling, or real-time frame pacing |

## 4. Adoption Checklist for `developing-today/code`

1. **Workspace Cargo Gate**: Mirror Zed's `ztracing` pattern—declare `tracy-client` and `tracing-tracy` as `optional = true` under `[target.'cfg(not(target_family = "wasm"))'.dependencies]` with `default-features = false` and an explicit opt-in feature `profile-tracy = ["dep:tracy-client", "dep:tracing-tracy", "tracy-client/enable", "tracy-client/ondemand", "tracy-client/only-localhost"]`.
2. **CI Release-Artifact Guard**: Add a release-build check (`cargo tree -e features` or symbol scan) asserting `tracy-client-sys` is absent from production/shipping dependency graphs so `code-transfer` and `broadcast` can never leak into distributed binaries.
3. **Version Pinning**: Document the exact Tracy GUI/capture server tag (e.g., `v0.13.1`) alongside the pinned `tracy-client-sys` version in repo dev-tooling docs; do not float `tracy-client-sys` across minor bumps without updating the team's capture binary.
4. **Allocator & Async Discipline**: If wrapping a custom global allocator (see [Rust allocators](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)) with Tracy memory hooks, obey `0.13`'s documented lock-ordering requirement for allocation reporting and avoid recursive allocations inside the hook; enable `fibers` when tracing Tokio/work-stealing async tasks.
5. **Pair with PGO/BOLT & Samply**: Keep Tracy instrumentation out of [PGO/BOLT](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md) profile-training runs; use Samply for zero-overhead validation of optimized release artifacts.
