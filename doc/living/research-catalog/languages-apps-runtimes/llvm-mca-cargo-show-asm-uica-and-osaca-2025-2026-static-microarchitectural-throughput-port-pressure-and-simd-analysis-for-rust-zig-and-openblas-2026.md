# `llvm-mca`, `cargo-show-asm`, `uiCA`, and `OSACA` (2025–2026): Static Microarchitectural Throughput, Port-Pressure & SIMD Kernel Analysis for Rust, Zig, and OpenBLAS

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Tracking issues**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `id`, `fleet`, `launchpad`, `roc-arcade`, Rust/Zig SIMD hot loops, OpenBLAS/`faer`/BLIS microkernels, and deterministic performance-engineering workflows alongside `gungraun` and `cargo-pgo`

## 1. Executive Summary

Wall-clock microbenchmarks (`divan`, `criterion`) and instruction-count gates (`gungraun` / Callgrind) tell engineers _whether_ a kernel sped up or regressed, but not _why_ an inner loop stalls on specific execution ports, register-carried dependencies, or front-end decode width. Static basic-block analyzers—**LLVM's `llvm-mca`**, **`cargo-show-asm`** (`cargo asm --mca`), **Saarland's `uiCA`**, and **RRZE's `OSACA`**—fill that diagnostic gap by simulating out-of-order execution pipelines directly on emitted machine code without needing bare-metal PMU access or noise-free benchmark runners ([LLVM `llvm-mca` Command Guide](https://llvm.org/docs/CommandGuide/llvm-mca.html), [`pacak/cargo-show-asm`](https://github.com/pacak/cargo-show-asm), [Abel & Reineke `uiCA` ICS '22](https://arxiv.org/pdf/2107.14210), [`RRZE-HPC/OSACA`](https://github.com/RRZE-HPC/OSACA)).

Understanding the exact modeling boundaries of each tool is essential before wiring them into `developing-today/code` performance workflows:

1. **`llvm-mca` + `cargo-show-asm`** offers the fastest zero-friction Rust/Zig developer loop (`cargo asm --mca --native`, `--callers-of panic`, `--context N`, plus `--disasm` for `rustc_codegen_cranelift` object inspection), but inherits LLVM scheduling-model gaps: no cache/DRAM hierarchy, no branch-misprediction modeling, no x86 front-end (DSB/LSD/decoder) or micro-fusion modeling, and no `-bottleneck-analysis` on in-order backends.
2. **`uiCA`** (grounded in empirical `uops.info` / `nanoBench` instruction tables) models Intel Core front-end decoders, DSB µop cache, LSD, renamer, ROB, and port assignment—reducing prediction error by up to an order of magnitude compared to `llvm-mca`'s `9%–36%` BHive error band—but is **Intel x86_64-only** (Sandy Bridge through Rocket Lake).
3. **`OSACA`** fills the **ARM AArch64** gap (modeling `Cortex-A72`, `Neoverse N1`, `Neoverse V2 / NVIDIA Grace`, `A64FX`, `Apple M1-Firestorm`, and `ThunderX2` alongside x86_64) with explicit critical-path and loop-carried dependency (`LCD`) graphs and custom microbenchmark DB import (`--import ibench/asmbench`).

## 2. Tool Architecture & Capability Comparison

| Dimension                      | `llvm-mca` (LLVM Machine Code Analyzer)                                                    | `cargo-show-asm` (`cargo asm`)                                                  | `uiCA` (`uops.info` Code Analyzer)                                                | `OSACA` (`RRZE-HPC/OSACA`)                                                                                |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **Primary Role**               | Static out-of-order pipeline & port-pressure simulator using LLVM scheduling models        | Rust Cargo front-end for Assembly, LLVM-IR, MIR, Wasm, and `llvm-mca` (`--mca`) | High-accuracy Intel Core basic-block throughput & timeline simulator              | Cross-ISA innermost-loop kernel throughput, critical-path & LCD analyzer                                  |
| **Supported ISAs / CPUs**      | All LLVM targets with scheduling models (`x86_64`, `aarch64`, `riscv64`, etc. via `-mcpu`) | `x86`, `x86_64`, `aarch64`, `wasm32`, cross-compilation targets                 | **Intel Core x86_64 only** (Sandy Bridge through Rocket Lake)                     | **x86_64 + ARM AArch64** (`Cortex-A72`, `Neoverse N1/V2`, `A64FX`, `Apple M1-Firestorm`, `TX2`, `TSV110`) |
| **Front-End & Micro-Fusion**   | **Not modeled** (no DSB µop cache, LSD, decoder, or micro-fusion)                          | Delegates to `llvm-mca` (`-M` / `--mca-arg`)                                    | **Modeled** (decoders, DSB, LSD, IDQ, renamer, ROB, empirical `uops.info` tables) | Analytical port-pressure + critical-path + loop-carried dependency (`LCD`) model                          |
| **Cache / Memory Model**       | Assumes L1D hits; no cache miss or branch-misprediction simulation                         | Static inspection only (no runtime memory simulation)                           | Assumes L1D hits (compute-bound steady-state basic blocks)                        | Assumes L1D hits; focuses on core pipeline & loop-carried dependencies                                    |
| **Region Markers & Filtering** | `# LLVM-MCA-BEGIN` / `# LLVM-MCA-END` comments                                             | Monomorphized symbol lookup, `--callers-of <regex>`, `--context N`, `--disasm`  | Binary/assembly basic-block extraction (IACA-style markers / ELF)                 | IACA / OSACA AArch64 byte markers (`--insert-marker` via Kerncraft) or `--lines`                          |
| **Key Diagnostic Outputs**     | `-timeline`, `-bottleneck-analysis` (OoO only), `-dispatch-stats`, resource pressure table | Interleaved Rust + ASM/IR/MIR/Wasm, panic-call-graph audit, piped `llvm-mca`    | Cycle-by-cycle timeline + actual port-usage table (≥500 cycles, ≥10 iters)        | Optimal vs. `--fixed` port pressure, critical path, `LCD`, `.dot` dependency graph                        |

Sources: [LLVM `llvm-mca` Command Guide](https://llvm.org/docs/CommandGuide/llvm-mca.html), [`pacak/cargo-show-asm`](https://github.com/pacak/cargo-show-asm), [`cargo-show-asm` Cranelift discussion #287](https://github.com/pacak/cargo-show-asm/discussions/287), [Abel & Reineke `uiCA` (arXiv:2107.14210)](https://arxiv.org/pdf/2107.14210), [OpenReview `llvm-mca` parameter baseline](https://openreview.net/pdf?id=dw4evoj6AE), and [`RRZE-HPC/OSACA`](https://github.com/RRZE-HPC/OSACA).

## 3. Deep Dive: Accuracy, Modeling Limits & Failure Modes

### 3.1 `llvm-mca` Modeling Blind Spots (Verified Academic Findings)

- **BHive benchmark error band (`9%–36%` MAPE)**: Across the **287,639** real-world basic blocks in the BHive dataset (spanning numerical computation, databases, compilers, ML, and cryptography), empirical evaluations by Abel & Reineke found that existing static throughput predictors (`IACA`, `llvm-mca`, `OSACA`, `CQA`, `Ithemal`) exhibit average errors between **`9%` and `36%`** relative to real hardware counters ([`uiCA` arXiv:2107.14210](https://arxiv.org/pdf/2107.14210), [OpenReview baseline](https://openreview.net/pdf?id=dw4evoj6AE)).
- **Why `llvm-mca` drifts from silicon**:
  1. **No front-end or micro-fusion modeling**: `llvm-mca` does not model x86 micro-fusion, decoder throughput limits, or whether µops come from the Decoded Stream Buffer (DSB) vs. legacy decoders—so a loop that looks balanced on back-end execution ports can still stall in the front end.
  2. **Perfect memory & branch assumptions**: Every load/store is assumed to hit L1D, and branches are assumed perfectly predicted. Memory-bandwidth-bound or pointer-chasing workloads (e.g., B-tree traversals or graph walks) will show artificially optimistic IPC.
  3. **In-order backend gaps**: `-bottleneck-analysis` is explicitly unsupported for processors with an in-order LLVM scheduling backend ([LLVM `llvm-mca` Command Guide](https://llvm.org/docs/CommandGuide/llvm-mca.html)), limiting its usefulness on small in-order ARM/RISC-V cores.

### 3.2 `cargo-show-asm` Pitfalls & Power Features for Rust

- **Monomorphization & inlining invisibility**: `rustc` only emits assembly for concrete, non-inlined functions. Generic SIMD helpers or tiny inner functions disappear from `cargo asm --lib` unless wrapped in a `pub` monomorphic shim marked `#[inline(never)]` ([`cargo-show-asm` README](https://github.com/pacak/cargo-show-asm/blob/master/README.tpl)).
- **Panic & unwind call-graph auditing**: Beyond microarchitectural tuning, `cargo asm --lib --callers-of panic` provides an immediate static audit of which hot-path functions still pull in bounds-check or integer-overflow panic branches—a common hidden blocker to LLVM auto-vectorization and code-size reduction.
- **Cranelift & object-file inspection**: Because `rustc_codegen_cranelift` does not emit `.s` text assembly files, standard `cargo asm` fails on Cranelift profiles; compiling `cargo-show-asm` with the `disasm` feature and passing `--disasm` (or `--file <obj/rlib>`) enables side-by-side LLVM vs. Cranelift codegen comparison ([`cargo-show-asm` discussion #287](https://github.com/pacak/cargo-show-asm/discussions/287)).

### 3.3 `uiCA` vs. `OSACA` for Cross-ISA SIMD & OpenBLAS / `faer` Microkernels

- **When to use `uiCA`**: When hand-tuning AVX2/AVX-512 GEMM, hashing (BLAKE3), or parser kernels on Intel x86_64 servers/workstations, `uiCA`'s reverse-engineered front-end + port-assignment simulator (`≥500` cycles, `≥10` iterations) catches DSB/decoder and port-2/3 load-balancing bottlenecks that `llvm-mca` misses.
- **When to use `OSACA`**: For ARM64 servers (`Neoverse N1`/`V2`, `NVIDIA Grace`), Apple Silicon (`M1-Firestorm`), and Android-adjacent ARMv8/v9 kernels, `OSACA` provides open-source port-utilization and loop-carried dependency (`LCD`) graphs (exportable to Graphviz `.dot`) and lets teams import new silicon measurements directly via `--import ibench` / `--import asmbench` ([`RRZE-HPC/OSACA`](https://github.com/RRZE-HPC/OSACA)).

## 4. Cross-Platform, Wasm, Android & `developing-today/code` Relevance

1. **Layered performance-verification ladder (don't use static analyzers as CI pass/fail gates)**:
   - **Layer 1 (Authoring / Inner-loop design)**: Use `cargo asm --lib --native --mca` (or Zig `zig build-obj -femit-asm` piped into `llvm-mca -mcpu=... -timeline -bottleneck-analysis`) + `cargo asm --callers-of panic` to verify SIMD vectorization, eliminate accidental bounds-check panics, and spot port saturation in `id` sync/hash routines, `fleet` packet parsers, and `roc-arcade` software blitters.
   - **Layer 2 (Cross-ISA SIMD audit)**: Use `uiCA` (Intel x86_64) and `OSACA` (AArch64 `Neoverse V2` / `M1`) when validating `faer`, OpenBLAS, or `fearless_simd` microkernels—never trusting `llvm-mca`'s absolute cycle count alone.
   - **Layer 3 (Deterministic CI & runtime ground truth)**: Gate regressions in CI with `gungraun` (deterministic instruction/cache counts) and validate wall-clock + memory-hierarchy effects on real hardware with `divan`, `samply`, and `cargo-pgo`/BOLT.
2. **Wasm (`wasm32`) & Android (`aarch64-linux-android`) implications**:
   - `cargo asm --target wasm32-unknown-unknown --wasm` lets developers inspect generated Wasm SIMD128 instructions directly, though `llvm-mca` does **not** simulate Wasm engines (Cranelift/V8 TurboFan JIT lowering determines actual host port usage).
   - For Android `aarch64` NDK targets, `cargo asm --target aarch64-linux-android --target-cpu cortex-a76` paired with `llvm-mca -mtriple=aarch64-linux-android -mcpu=cortex-a76` catches NEON register spills and scalar fallbacks on Linux/macOS dev hosts without flashing a physical phone.

## 5. Related Catalog Articles

- [`cargo-pgo` & LLVM BOLT for Rust (2025–2026): Profile-Guided & Post-Link Binary Optimization, Workload Pitfalls & CI Trade-Offs](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [`gungraun` (`0.18`–`0.19`) (2025–2026): Deterministic Valgrind/Callgrind, Linux `perf`, and CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
- [`divan` and CodSpeed (2025–2026): Rust Benchmarking, CPU Instrumentation, Walltime, and CI Noise](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
- [`faer` `0.24.4` vs. OpenBLAS `0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels and Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
- [OpenBLAS `0.3.30` to `0.3.33` (2025–2026): Wasm128 Generic, Apple M4 SME, BFloat16/FP16, Dynamic Arch SVE, and Fork GEMM Race Fixes](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
- [BLIS `2.1` (Jun 2026): Plugins, Control Trees, Mixed-Precision OSDI '26 AVX-512 FP8 GEMV, and Rust Numerical Crates (`faer`, `nalgebra`, `rustfft`) for `fleet` and Nix](./blis-21-jun-2026-plugins-control-trees-mixed-precision-osdi26-avx512-fp8-gemv-and-rust-numerical-crates-faer-nalgebra-rustfft-for-fleet-and-nix-2026.md)
- [Linebender Vello Sparse Strips, `vello_cpu` `0.5.0`, `vello_gpu` Hybrid, and `fearless_simd` (2025–2026): Wasm128, `no_std`, and Android 2D Rendering for `id` and `launchpad`](./linebender-vello-sparse-strips-vello-cpu-050-vello-gpu-hybrid-and-fearless-simd-2025-2026-wasm128-no-std-and-android-2d-rendering-for-id-and-launchpad-2026.md)

## 6. Primary Sources

- LLVM Project — `llvm-mca` Machine Code Analyzer Command Guide (updated Sep 2026) — [llvm.org/docs/CommandGuide/llvm-mca.html](https://llvm.org/docs/CommandGuide/llvm-mca.html)
- `pacak/cargo-show-asm` — Repository, CLI reference, and `rustc_codegen_cranelift` `--disasm` discussion — [github.com/pacak/cargo-show-asm](https://github.com/pacak/cargo-show-asm), [README.tpl](https://github.com/pacak/cargo-show-asm/blob/master/README.tpl), and [Discussion #287](https://github.com/pacak/cargo-show-asm/discussions/287)
- Andreas Abel & Jan Reineke (Saarland Informatics Campus) — _uiCA: Accurate Throughput Prediction of Basic Blocks on Recent Intel Microarchitectures_ (ICS '22) & SC21 poster — [arxiv.org/pdf/2107.14210](https://arxiv.org/pdf/2107.14210) and [sc21.supercomputing.org poster](https://sc21.supercomputing.org/proceedings/tech_poster/poster_files/rpost121s2-file2.pdf)
- Andreas Abel — _A Simple Baseline for Evaluating Learned `llvm-mca` Parameters_ (BHive 287,639-block evaluation) — [openreview.net/pdf?id=dw4evoj6AE](https://openreview.net/pdf?id=dw4evoj6AE)
- RRZE-HPC — `OSACA` (Open Source Architecture Code Analyzer, x86_64 & ARM AArch64 microarchitecture tables, `Kerncraft`, `ibench`/`asmbench` import) — [github.com/RRZE-HPC/OSACA](https://github.com/RRZE-HPC/OSACA)
