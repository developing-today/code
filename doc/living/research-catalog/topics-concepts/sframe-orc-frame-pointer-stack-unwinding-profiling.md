# SFrame, ORC & Frame-Pointer Stack Unwinding for Low-Overhead Linux/Rust/Zig Profiling

- **Slug**: `sframe-orc-frame-pointer-stack-unwinding-profiling`
- **Category**: `topics-concepts`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [GNU SFrame Compact Stack Trace Format (`.sframe`)](../protocols-standards/gnu-sframe-compact-stack-trace-format.md)
  - [Latency Ladder & Tail Latency](../crosscutting/latency-ladder.md)
  - [Roc Programming Language & Platform Architecture](../software-tools/roc.md)

## 1. Executive Summary

Continuous production profiling (`perf`, eBPF `BPF_PROG_TYPE_PERF_EVENT`, `samply`, Parca/Pyroscope) is only as good as its **stack unwinder**. For years, Linux engineering teams faced an awkward three-way trade-off:

1. **DWARF (`.eh_frame`)**: Accurate without sacrificing a CPU register, but too complex and stateful to run safely inside the Linux kernel / NMI context—forcing `perf --call-graph dwarf` to copy 8–64 KB of raw stack memory per sample into user space.
2. **Frame Pointers (`-fno-omit-frame-pointer` / `-C force-frame-pointers=yes`)**: Trivial `O(depth)` pointer chasing inside kernel/eBPF, adopted by Fedora and Ubuntu, at the cost of dedicating `%rbp` (`x86_64`) / `x29` (`aarch64`) and ~1–2% CPU overhead (higher on register-starved loops).
3. **GNU SFrame (`.sframe`)**: The user-space spiritual successor to the Linux kernel's **ORC** unwinder—encoding compact, direct PC-to-stack-offset tables so the kernel can unwind user-space stacks reliably _without_ frame pointers and _without_ interpreting DWARF bytecode ([LWN — SFrame-Based Stack Unwinding for the Kernel](https://lwn.net/Articles/1029189/), [LWN — Reliable User-Space Stack Traces with SFrame](https://lwn.net/Articles/932209/)).

## 2. Unwinding Mechanisms Compared

| Mechanism                  | Kernel/eBPF Safe?                           | Register Cost                         | Binary Size Overhead       | Current Production Status (Dec 2026)                                          |
| -------------------------- | ------------------------------------------- | ------------------------------------- | -------------------------- | ----------------------------------------------------------------------------- |
| **Frame Pointers (`fp`)**  | Yes (trivial pointer walk)                  | Loses 1 GPR (`%rbp`/`x29`) + prologue | Tiny                       | Universal default for continuous prod profiling today                         |
| **DWARF (`.eh_frame`)**    | No (must copy raw stack to user space)      | Zero                                  | Medium–Large               | Good for offline `perf`/`samply`, heavy for continuous eBPF                   |
| **Kernel ORC**             | Yes (kernel-only)                           | Zero                                  | Compact                    | Production Linux kernel standard (used by live patching)                      |
| **GNU SFrame (`.sframe`)** | Yes (deferred kernel unwinding in progress) | Zero                                  | Compact (~2–5% of `.text`) | Binutils/GCC support shipping; kernel & SFrame v3 maturing                    |
| **Intel LBR (Hardware)**   | Yes (hardware call-stack buffer)            | Zero                                  | Zero                       | Excellent for x86 AutoFDO, limited depth (~16–32 frames) & Intel/AMD-specific |

## 3. Rust, Zig & Nix Practical Reality Today

### Rust `-C force-frame-pointers=yes` & Standard Library History

Historically, passing `RUSTFLAGS="-C force-frame-pointers=yes"` broke `perf --call-graph fp` whenever a stack passed through Rust's precompiled `std` (which omitted frame pointers and clobbered `%rbp`), forcing nightly `-Z build-std` workarounds ([rust-lang/rust#103711](https://github.com/rust-lang/rust/issues/103711), closed via `#122646` in March 2024). Even in late 2026, production Rust performance teams still explicitly enable `-C force-frame-pointers=yes` in profiling and benchmark builds ([Tag1 Goose Load Tester Analysis, Dec 2026](https://www.tag1.com/blog/goose-load-tester-slowest-cores/)).

### SFrame Evolution (v2 → v3)

Per Jonathan Corbet's LWN coverage ([LWN 1029189](https://lwn.net/Articles/1029189/)), SFrame's kernel integration drove a format revision adding:

- Better flexibility for locating the top frame and **signal frames**,
- Elimination of unaligned data fields (simplifying safe kernel reads),
- Expanded architecture support (`x86_64`, `aarch64`, `s390x`).

Until SFrame kernel unwinding and LLVM/Rust `.sframe` emission reach universal rollout across all `Fleet` kernels and Nixpkgs toolchains, **frame pointers remain the most reliable zero-config baseline**, with SFrame positioned to reclaim `%rbp` once kernel + LLVM support stabilizes.

## 4. Failure Modes & Profiling Gotchas

1. **Missing Leaf or C-Library Frame Pointers**: If a Rust binary enables frame pointers but dynamically links an OpenBLAS, SQLite, or glibc build compiled with `-fomit-frame-pointer`, `perf --call-graph fp` silently truncates stacks at the C boundary. In Nix, ensure profiling overlays propagate `-fno-omit-frame-pointer` (or `-mno-omit-leaf-frame-pointer`) to critical native dependencies.
2. **Broken DWARF Copy Truncation**: `perf record --call-graph dwarf,8192` truncates deep async Rust (`tokio` / `Future` state-machine) stacks whose frames exceed 8 KB, yielding misleading flat profiles.
3. **Inline Frame Loss Without Debug Info**: Frame pointers and SFrame unwind _physical_ call frames; resolving inlined Rust/Zig functions still requires `-C debuginfo=line-tables-only` (or split `.dwp`/`.debug` symbols).

## 5. Cross-Platform, Wasm & Android Implications

- **Android ARM64 (`aarch64`)**: Android's NDK and `simpleperf` rely on `x29` frame pointers or `.eh_frame` (with `unwindstack`); keeping frame pointers enabled on `aarch64` has minimal register-pressure cost because ARM64 has 31 general-purpose registers (vs. x86_64's 16).
- **Wasm**: WebAssembly maintains a separate, engine-managed call stack outside linear memory, so host engines (V8/`workerd`, Wasmtime) unwind frames directly via engine metadata rather than FP/SFrame.

## 6. Concrete Relevance to `developing-today/code`

- **Fleet & Nix Profiling Profile**: Standardize a `release-profiled` Cargo/Nix build profile with `-C force-frame-pointers=yes` + `-C debuginfo=line-tables-only` (matching `Cargo.toml` / `flake.nix`) so `perf`, `samply`, and eBPF continuous profilers produce complete Rust + C stacks on `Fleet` bare-metal nodes today.
- **Track SFrame + LLVM Emission**: Monitor Linux kernel deferred SFrame unwinding and LLVM/rustc `.sframe` section emission as a future replacement for `-C force-frame-pointers=yes` on register-bound x86_64 hot loops.

## 7. Primary Citations

- LWN.net (Jonathan Corbet, Jul 11, 2025), [SFrame-Based Stack Unwinding for the Kernel](https://lwn.net/Articles/1029189/)
- LWN.net (May 22, 2023), [Reliable User-Space Stack Traces with SFrame](https://lwn.net/Articles/932209/)
- GitHub (`rust-lang/rust`), [Issue #103711 — `force-frame-pointers` Flag & `std` Unwinding Resolution (`#122646`)](https://github.com/rust-lang/rust/issues/103711)
- Tag1 Consulting (Dec 16, 2026), [Linux Gave My Load Tester the Slowest Cores — Rust `perf` & `-C force-frame-pointers=yes`](https://www.tag1.com/blog/goose-load-tester-slowest-cores/)
