# KDE `heaptrack` (`v1.5.0` & `master`, 2023–2026): `LD_PRELOAD` / GOT Runtime Injection, `libunwind`, Offline `--raw`/`--sysroot` Interpretation, and Rust/Zig Custom-Allocator Caveats vs. `bytehound`, `dhat-rs`, and `Tracy`

- **Category:** Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Lane / Series:** Research Library Lane 3 — `research-library-lane3-b239-v1`
- **Researched:** 2027-01-02 (covers `v1.5.0` tag `b54e92e8` and KDE Invent `master` through 2026)
- **Tracking:** `Refs #20785`

## Executive Summary

[KDE `heaptrack`](https://invent.kde.org/sdk/heaptrack) (latest tagged release [`v1.5.0`, commit `b54e92e8`](https://invent.kde.org/sdk/heaptrack/-/tags/v1.5.0); mirrored at [`KDE/heaptrack`](https://github.com/KDE/heaptrack/blob/master/README.md)) is a Linux heap memory profiler that intercepts C/C++/Rust/Zig dynamic allocations without recompiling or instrumenting the target binary. Unlike Valgrind's Massif—which serializes multi-threaded execution and aggregates allocation data before writing—`heaptrack` preserves full multi-threaded concurrency, incurs overhead only on allocation/deallocation paths, and records unaggregated per-event allocation streams (`zst`-compressed) so post-hoc analysis can isolate peak consumers, leaks, allocation counts, and temporary allocations.

For `developing-today/code` (`id`, `fleet`, `launchpad`, and native Roc/Zig/Rust runtimes on Linux), `heaptrack` is strongest as a zero-code-change Linux profiling tool with offline `--raw` + `--interpret --sysroot` support for headless servers or embedded/Nix targets. However, its reliance on ELF dynamic-linker interposition (`LD_PRELOAD` and runtime GOT rewriting via `gdb`) introduces hard boundaries: statically linked `musl` binaries and Rust/Zig binaries using `#[global_allocator]` crates (`tikv-jemallocator`, `mimalloc`, `snmalloc-rs`) or direct `mmap` allocators bypass glibc `malloc` hooks unless the default system allocator is temporarily restored for profiling runs.

## Core Architecture & Dynamic-Linking Mechanics

As documented in [Milian Wolff's original architecture writeup](https://milianw.de/blog/heaptrack-a-heap-memory-profiler-for-linux.html), the [runtime-attach GOT post](https://milianw.de/blog/heaptrack-attaching-to-running-process.html), and the [Arch Linux `heaptrack 1.5.0` package layout](https://archlinux.org/packages/extra/x86_64/heaptrack/files/), `heaptrack` splits collection, symbolization, and visualization into five decoupled components:

1. **`libheaptrack_preload.so` (Launch-time `LD_PRELOAD` interposition):** Injected via the `heaptrack` wrapper script ([`heaptrack.sh.cmake`](https://github.com/KDE/heaptrack/blob/master/src/track/heaptrack.sh.cmake)). Overloads `malloc` and related C allocator symbols plus `dlopen`/`dlclose` (so dynamically loaded plugins/shared libraries trigger module-map refreshes for later DWARF address resolution). On every intercepted allocation, it captures raw instruction-pointer backtraces with `libunwind` (`unw_backtrace`) and streams deduplicated trace records into a FIFO or raw `.raw.zst` file.
2. **`libheaptrack_inject.so` (Runtime attach via `gdb` + GOT rewriting):** Attaches to an already-running Linux PID using `gdb` to load `libheaptrack_inject.so` and rewrite Global Offset Table (GOT) entries in loaded ELF objects to route allocator calls through `heaptrack` hooks. Because it hooks after startup, it only tracks allocations made after attachment (similar to forked children).
3. **`heaptrack_interpret` (Symbolization pipeline):** Reads the raw instruction-pointer stream from `libheaptrack_*.so` (either live over `mkfifo` or offline via `--interpret`), resolves DWARF debug info, and emits a self-contained compressed trace (`.zst` or `.gz`) that can be copied to another machine for analysis without needing target binaries.
4. **Timer / RSS sampler thread (`10 ms` default):** By default, `heaptrack` spawns a background thread inside the traced process that samples timestamps and RSS every `10 ms`. For single-threaded servers that assert thread count before `fork()`, `--no-timer-thread` disables the helper thread and samples timestamps/RSS inline during allocations instead ([`KDE Invent README`](https://invent.kde.org/sdk/heaptrack)).
5. **Analyzers (`heaptrack_print` and `heaptrack_gui`):** `heaptrack_print` is a minimal-dependency CLI analyzer (Boost `iostreams`/`program_options` + `libunwind`) outputting top-10 hotspots for `MOST CALLS TO ALLOCATION FUNCTIONS`, `PEAK MEMORY CONSUMERS`, and `MOST TEMPORARY ALLOCATIONS`, plus Massif format export and collapsed stacks for `flamegraph.pl`. `heaptrack_gui` (Qt 5 / KF 5) adds interactive bottom-up/top-down trees, flame graphs, time-range filtering (added in [`v1.3.0`](https://invent.kde.org/sdk/heaptrack/-/releases)), and allocation-over-time charts.

## Key Workflows: Multi-Process, Embedded/Offline & ASan

- **Child processes (`--follow-children`):** By default only the launched process is traced. Passing `--follow-children` traces `fork`/`exec` descendants, writing one trace per PID (`heaptrack.APP.PID.CHILD_PID.zst`, appending `.1` across `exec`), recorded raw during execution and interpreted on exit ([`KDE Invent README`](https://invent.kde.org/sdk/heaptrack)). Combining `--follow-children --no-timer-thread` handles prefork servers that require a single thread before forking.
- **Headless / Nix / Embedded two-stage capture (`--raw` + `--interpret`):** On production Linux hosts or NixOS/Talos debug containers without debuginfo or Qt installed, capture raw traces with `heaptrack --raw <app> [args...]`, copy `heaptrack.<app>.<pid>.raw.zst` to a workstation, and symbolize offline via `heaptrack --interpret <file.raw.zst> --sysroot /path/to/sysroot --extra-paths /path/to/sideloaded/binaries` ([`GitHub README`](https://github.com/KDE/heaptrack/blob/master/README.md)).
- **AddressSanitizer compatibility (`--asan`):** Running `heaptrack` normally on an ASan binary fails with `ASan runtime does not come first in initial library list`. Passing `--asan` adjusts preload ordering (supported for GCC builds linked against `libasan.so`).
- **Rust & D demangling:** At runtime, `heaptrack` dynamically loads optional `rustc_demangle` (and `d_demangler`) shared libraries to demangle Rust symbols. Always launch `heaptrack_gui` from the Cargo workspace root so relative source-file paths resolve cleanly ([`GitHub README`](https://github.com/KDE/heaptrack/blob/master/README.md)).

## Failure Modes & Rust/Zig/Dynamic-Linking Caveats

1. **Custom `#[global_allocator]` & Zig allocators bypass `LD_PRELOAD`:** Rust services using `tikv-jemallocator`, `mimalloc`, or `snmalloc-rs` ([`Heap Fragmentation in Rust`, Mar 2026](http://www.include.gr/writing/rust-heap-fragmentation.html)) or Zig code using `std.heap.GeneralPurposeAllocator` / `ArenaAllocator` / `PageAllocator` backed directly by `mmap` do not call glibc `malloc`/`free` for individual allocations—resulting in empty, partial, or hanging traces when profiled with `heaptrack`. Profiling with `heaptrack` requires either a Cargo feature toggle that falls back to `std::alloc::System` (on dynamically linked glibc) or Zig's `std.heap.c_allocator`.
2. **Static `musl` binaries cannot be preloaded:** `LD_PRELOAD` and GOT injection require dynamic ELF linking. Static `x86_64-unknown-linux-musl` builds (common in scratch containers and Nix static outputs) are invisible to `heaptrack`.
3. **Old `ld.gold` linker corrupts `libunwind` backtraces:** Upstream warns that binaries (or `libunwind` itself) linked with old `ld.gold` versions can record garbage backtraces that trigger OOM crashes in `heaptrack_gui`; relinking with `ld.bfd` (or modern `lld`/`mold`/`wild` with clean `.eh_frame`) avoids the failure ([`GitHub README`](https://github.com/KDE/heaptrack/blob/master/README.md)).
4. **DWARF debuginfo requirement & large trace sizes:** Stripped release binaries yield unreadable addresses; Rust release profiles need `debug = 1` or `debug = true` (or split DWARF / separate `.debug` files via `--extra-paths`). Long-running daemons can also emit multi-gigabyte traces or empty `.zst` files when killed abruptly under `timeout`—periodic restart or `heaptrack-trim` is recommended for long captures ([`GitHub README`](https://github.com/KDE/heaptrack/blob/master/README.md)).
5. **Linux-only:** `heaptrack` does not run on macOS, Windows, or Wasm; on Android, Bionic/NDK apps are better served by Perfetto `heapprofd` rather than desktop `LD_PRELOAD` workflows.

## Comparison Against Lane 3 Heap & Memory Profilers

| Profiler | Interposition / Capture | Rust Custom Allocator Support | Runtime Attach | Platforms | Primary Strength |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **KDE `heaptrack` (`v1.5.0`)** | `LD_PRELOAD` / `gdb` GOT + `libunwind` | Needs glibc `System` / `c_allocator` | Yes (`gdb` + `libheaptrack_inject.so`) | Linux (dynamic ELF) | Zero-recompile temporary-alloc & peak flamegraphs; `--raw` + `--sysroot` offline workflow |
| **`bytehound`** | `LD_PRELOAD` (`libbytehound.so`) | Needs glibc `System` (no custom allocator) | No (launch-time) | Linux (x86_64/aarch64) | Web UI timeline queries, leak grouping, fast Rust-native analysis ([Rust Perf Book](https://nnethercote.github.io/perf-book/profiling.html)) |
| **`dhat-rs`** | In-process `#[global_allocator]` wrapper | Wraps any Rust allocator | No (compile-time) | Cross-platform (Linux/macOS/Windows) | Exact deterministic heap/copy counts & CI regression assertions ([Rust Perf Book](https://nnethercote.github.io/perf-book/profiling.html)) |
| **`Tracy` (`tracy-client`)** | In-process instrumented allocator hooks | Wraps any Rust/Zig/C++ allocator | Live TCP stream | Linux/macOS/Windows/Android | Unified CPU spans + frame timeline + live memory allocations |
| **`jemalloc` `prof` (`MALLOC_CONF`)** | Sampling inside `jemalloc` | Built into `tikv-jemallocator` | Always-on low-overhead sampling | Linux/macOS | Production-safe low-overhead RSS/fragmentation profiling |
| **Perfetto (`heapprofd`)** | Android/Linux system daemon | Native Bionic + custom hooks | Yes (system-wide) | Android & Linux | Production Android profiling for `id` mobile builds |

## Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`, Roc)

- **Headless `fleet` / NixOS Linux binaries:** Add a Cargo feature gate (e.g., `system-alloc`) or dev-profile override so `fleet` and `launchpad` Rust binaries can drop `tikv-jemallocator`/`mimalloc` temporarily and run under `heaptrack --raw --no-timer-thread` on Linux staging nodes, then symbolize locally via `heaptrack --interpret --sysroot`.
- **CI/dev temporary-allocation hunting:** Pair `heaptrack_print` (top-10 `MOST TEMPORARY ALLOCATIONS` + collapsed flamegraph output) with `criterion` benchmarks to eliminate short-lived `Vec`/`String` churn in hot parsing and networking loops without adding compile-time tracing dependencies.
- **Zig / Roc native hosts:** When profiling Zig-built Roc platform hosts on Linux, temporarily swap `GeneralPurposeAllocator` for `std.heap.c_allocator` linked against glibc with DWARF symbols enabled to expose transient host-side allocations in `heaptrack`.
- **Android (`id`) boundary:** Do not attempt to port `heaptrack` to Android; keep `heaptrack` strictly for Linux desktop/server runs and use Perfetto `heapprofd` for Android and `dhat-rs` for cross-platform CI allocation gates.

## Related Research Catalog Entries

- [Rust Allocators (2026): Meta Unarchives `jemalloc`, `mimalloc` v3, `pprof`, `dhat`, and `musl`/`glibc` RSS Trade-offs](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
- [`samply` and `bytehound`: Rust CPU & Memory Profiling vs. `perf`](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [`tikv-jemallocator` `0.8`, `jemalloc` `5.4.0` (Dec 2026), and RustFS `mimalloc` v3 Allocator API Audit](./tikv-jemallocator-08-jemalloc-540-dec-2026-and-rustfs-mimalloc-v3-allocator-api-audit-2026.md)
- [`snmalloc` `0.7.0`–`0.7.6` and `snmalloc-rs` (2025–2026): Message-Passing Allocator, PAC Hardening, GWP-ASan & vs. `mimalloc`/`jemalloc`](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)
- [`Tracy` `0.13.1` & Rust `tracy-client`: Tracing Feature Flags & Security Boundaries vs. Perfetto and `samply`](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
- [Perfetto `v59`: Android/Linux Tracing, Rust SDK & PerfettoSQL](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
