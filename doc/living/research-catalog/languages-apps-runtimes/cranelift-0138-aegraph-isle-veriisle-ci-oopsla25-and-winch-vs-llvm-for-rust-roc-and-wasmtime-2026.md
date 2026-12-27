# Cranelift `0.138`, `aegraph`, `VeriISLE` In-Tree CI (`OOPSLA 2025`) & `Winch` vs. LLVM (`2025`–`2026`)

- **Slug**: `cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026`
- **Lane**: `languages-apps-runtimes` (`lane3-b118`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Related**:
  - [Wasmtime `v52.0.0` & December 2026 Security Wave: Pulley Opt-In, `*.cwasm` Break, Fuel & WASI `0.3` (2026)](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
  - [`rustc` 2026 Compiler Speedups, `rustc_codegen_gcc` & Cranelift Backends (2026)](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [LLVM `22` to `23`, ClangIR, BOLT & Roc/Zig Compiler Milestones (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
  - [Roc Compiler Zig Rewrite (`2025`–`2026`): 89–92% Zig Codebase & Wasm Playground (2026)](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
  - [`facet-rs` `0.31`–`0.50-rc7`: Const Reflection & Cranelift JIT vs. Serde/`rkyv` (2026)](./facet-rs-031-to-050-rc7-2025-2026-rust-const-reflection-facet-solver-cranelift-jit-and-compile-time-tradeoffs-vs-serde-rkyv-and-zerocopy-for-id-and-fleet-2026.md)
  - [Verus (`2025`–`2026`): Rust SMT Deductive Verification vs. Kani & Miri (2026)](./verus-2025-2026-rust-smt-deductive-verification-ghost-tracked-z3-kverus-and-refinedrust-2026.md)

## Executive Summary

**Cranelift** (`cranelift-codegen` `0.138.0` alongside `wasmtime-internal-core` / `pulley-interpreter` `51.0.0`, `cranelift-isle` `0.138.0`, `cranelift-assembler-x64` `0.138.0`, and `regalloc2` `0.15.2`) is the Bytecode Alliance's pure-Rust compiler backend powering Wasmtime, `rustc_codegen_cranelift`, embedded Rust JITs (such as `facet-rs` JIT), and partial-evaluation pipelines (`weval`, PLDI 2025) ([`cranelift-codegen` on Docs.rs](https://docs.rs/crate/cranelift-codegen/latest), [Chris Fallin Publications](https://cfallin.org/academics/)). Between 2025 and late 2026, Cranelift's engineering story centered on three concrete shifts: (1) maturing its **acyclic e-graph (`aegraph`)** mid-end and **ISLE** rewrite-rule architecture, (2) landing **`VeriISLE`** SMT verification directly into Wasmtime's GitHub Actions CI (`#14207`) backed by authoritative **ARM ASL** semantics (`OOPSLA 2025`), and (3) confronting a **12-advisory April 9, 2026 security wave** discovered via LLM-guided auditing—including two Critical (9.0) sandbox escapes (`CVE-2026-34987` in Winch and `CVE-2026-34971` in AArch64 Cranelift) that proved out-of-tree formal verification models rot unless gated in CI ([Wasmtime April 9, 2026 Advisories](https://bytecodealliance.org/articles/wasmtime-security-advisories), [VeriISLE README](https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/isle/veri/README.md)).

For `developing-today/code`—spanning **`id`**, **`fleet`**, **`launchpad`**, **`roc`**, and our Rust/Nix dev-build loop—Cranelift gives us a **zero-C++-LLVM, static-linking Rust backend** ideal for fast debug builds (`cg_clif`) and sandboxed Wasmtime/JIT execution, while the April 2026 CVE wave gives concrete policy rules: prefer **Cranelift over Winch** on untrusted Wasm plugins, pin **Wasmtime >= `43.0.1` / `52.0.0`**, and keep **LLVM** for release AOT builds where aggressive optimization, weak-memory atomics, and full DWARF debug info matter.

## Architecture & Compilation Pipeline (`CLIF` -> `aegraph` -> `ISLE` -> `regalloc2`)

### 1. Acyclic E-Graphs (`aegraph`) & ISLE Rewrite Rules

Instead of LLVM's traditional multi-pass peephole pipeline (which suffers from phase-ordering issues and compile-time bloat), Cranelift runs a **single-pass mid-end optimizer** over an **acyclic levelized e-graph (`aegraph`)** with union-find canonicalization and cascades-style rule application written in **ISLE** (Instruction Selection Lowering Expressions) ([Cranelift E-Graph RFC](https://github.com/bytecodealliance/rfcs/blob/main/accepted/cranelift-egraph.md)):

- **How it works**: Pure expressions are inserted into equivalence classes (`eclasses`) while control-flow/side-effecting instructions stay in the CFG skeleton; ISLE `simplify` rules saturate equivalent expressions in one pass, followed by scoped elaboration that picks the lowest-cost instruction sequence.
- **Measured RFC trade-off**: On Wasmtime's reference workloads, enabling `aegraph` cut `SpiderMonkey.wasm` runtime by **13%** at only **+1%** compile time, and improved `bz2` by **-3%** runtime while making compile time **15% faster** ([Cranelift E-Graph RFC](https://github.com/bytecodealliance/rfcs/blob/main/accepted/cranelift-egraph.md)).
- **Backend lowering & register allocation**: ISLE also drives target instruction selection (`x86_64` via `cranelift-assembler-x64`, `aarch64`, `riscv64`, `s390x`, and `pulley` bytecode), handing virtual-register VCode to **`regalloc2`** (`^0.15.2`, Ion backtracking allocator + Fastalloc mode).

### 2. In-Tree `VeriISLE` Formal Verification (`OOPSLA 2025` & Wasmtime CI `#14207`)

Building on the ASPLOS 2024 VeriISLE paper (_Lightweight, Modular Verification for WebAssembly-to-Native Instruction Selection_) and the **OOPSLA 2025** paper (_Scaling Instruction-Selection Verification against Authoritative ISA Semantics_, McLoughlin, Sheng, Fallin, Parno, Brown, VanHattum), `cranelift-isle-veri` now runs directly inside Wasmtime's main CI workflow (`#14207`, `ISLE verifier full check` triggered on `cranelift/codegen/**/*.isle` and `cranelift/isle` changes) ([VeriISLE README](https://github.com/bytecodealliance/wasmtime/blob/main/cranelift/isle/veri/README.md)):

- **Dual SMT solvers & shared CI cache**: Uses **`cvc5`** by default and **`z3`** for `solver_z3`-tagged rules (such as floating-point ops), caching SMT queries under `isle-veri-cache-v1-<hash>` and publishing `isle-veri-cache.tar.gz` on rolling dev releases so local developers verify incrementally (`./cranelift/isle/veri/verify.sh`).
- **Authoritative ARM ASL derivation**: For AArch64, VeriISLE distills vendor-provided **ARM Architecture Specification Language (ASL)** via **`ASLp`** into checked-in specs (`cranelift/codegen/src/isa/aarch64/spec/`), removing hand-written ISA-model drift.
- **Mid-end `opt` verification & `relax_nan` state modeling**: Sweeping `simplify` with `--config cranelift/isle/veri/configs/opt-fast.args` verifies **5,134 applicable type instantiations** (`1,054` in-scope expansions, **0 failures, 0 unknowns**) in ~4 minutes on a 12-core M2 MacBook. Floating-point NaN-producing ops set a `relax_nan` state flag so `(fmul (fneg x) (fneg y)) => (fmul x y)` is checked under `fp_equiv!` (allowing arithmetic NaN payload differences) while deterministic bit-ops (`fneg`, `fabs`, `fcopysign`) enforce exact bitwise equality.
- **Current coverage gaps**: `x86-64` VeriISLE coverage still trails AArch64 (targeted rules like `iadd_base_case_32_or_64_lea` pass 46 expansions, but full ISA derivation is not yet on par with ARM ASL), `simplify_skeleton` rules are not yet supported, and vector/expensive division rules remain excluded under `--default-excludes`.

### 3. `Winch` Baseline Compiler & `weval` (`PLDI 2025`)

- **Winch**: Wasmtime's single-pass baseline Wasm-to-native compiler skips IR construction (`CLIF`) and `aegraph` optimization to emit machine code in one pass for minimal compilation latency and unoptimized guest debugging ([Wasmtime & Cranelift](https://bytecodealliance.org/articles/wasmtime-and-cranelift-in-2023)).
- **`weval` (PLDI 2025)**: Chris Fallin and Maxwell Bernstein's WebAssembly partial evaluator (`Partial Evaluation, Whole-Program Compilation`, PLDI 2025) specializes dynamic-language interpreters (such as StarlingMonkey/SpiderMonkey JS) ahead of time into static Wasm modules that Cranelift then compiles cleanly to native code ([Chris Fallin Publications](https://cfallin.org/academics/)).

## April 9, 2026 Security Wave: Cranelift vs. Winch & Verification Drift

In a 3-week sprint (Mozilla, UCSD, Akamai, F5), Wasmtime maintainers ran a multi-agent LLM security harness targeting Cranelift, Winch, and `src/runtime/` `unsafe` Rust, uncovering **11 security advisories** (plus 1 user-reported Low issue, patched in Wasmtime `43.0.1`, `42.0.2`, `36.0.7`, `24.0.7`)—triple all advisories published in 2025 and doubling the project's lifetime Critical advisories ([Wasmtime April 9, 2026 Advisories](https://bytecodealliance.org/articles/wasmtime-security-advisories)):

| Advisory / CVE                           | Severity           | Component               | Root Cause & Operational Lesson                                                                                                                               |
| ---------------------------------------- | ------------------ | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CVE-2026-34987` (`GHSA-xx5w-cvp6-jv83`) | **Critical (9.0)** | **Winch**               | Linear-memory sandbox escape via crafted guest Wasm (`25.0.0`–`43.0.0`).                                                                                      |
| `CVE-2026-34971` (`GHSA-jhxm-h53p-jm7w`) | **Critical (9.0)** | **Cranelift (AArch64)** | Guest heap-access lowering bug introduced in `32.0.0`. **Updating VeriISLE immediately caught it**—proving out-of-tree verification drifts without CI gating. |
| `CVE-2026-34944` (`GHSA-qqfj-4vcm-26hv`) | Moderate (4.1)     | **Cranelift (x86-64)**  | `f64x2.splat` with SSE3 disabled loaded 8 extra bytes (segfault/unused OOB load if signal traps disabled).                                                    |
| `CVE-2026-35186` / `34946` / `34945`     | Mod–Low (6.1–2.3)  | **Winch**               | `table.grow` masking, `table.fill` host panic, and 64-bit `table.size` host data leak.                                                                        |

- **Key takeaways**: (1) **x86-64 Cranelift had zero Critical sandbox escapes**; (2) **Winch accounted for 4 of 6 compiler CVEs** despite being simpler; (3) **no continuous AArch64 fuzzing** existed because Google OSS-Fuzz lacked AArch64 runners; and (4) Component Model string transcoding (`CVE-2026-34941`, `35195`, `34942`) failed on _invalid_ inputs because fuzzers only tested valid strings.

## Design Trade-Offs vs. LLVM & Cross-Platform Implications

| Dimension                          | Cranelift (`0.138`)                                                             | Winch (Baseline)                  | LLVM (`22`–`23`)                                  |
| ---------------------------------- | ------------------------------------------------------------------------------- | --------------------------------- | ------------------------------------------------- |
| **Compile speed**                  | Fast (~5–7× faster than LLVM in typical dev/JIT loops)                          | Fastest (single-pass, no IR)      | Slowest (heavy mid/backend passes, LTO)           |
| **Generated code speed**           | Near-LLVM on Wasm/scalar code (`aegraph` closed gap); weaker loop vectorization | Unoptimized baseline              | Peak throughput, auto-vectorization, PGO/BOLT     |
| **Binary / build footprint**       | Pure Rust (`7.5 MB` crate source); easy static link, zero C++                   | Pure Rust, smallest               | Multi-hundred-MB C++ library                      |
| **Security & formal verification** | In-tree `VeriISLE` CI (AArch64 ASL + mid-end `opt`); strongest on x86-64        | Higher CVE density in 2026; newer | Broadest fuzzing, no ISLE-style SMT proof         |
| **Language / ABI limits**          | Enforces seq-cst atomics; external `gimli` DWARF; Wasmtime-first focus          | Wasm-only                         | Full C/C++/Rust/Zig ABI, weak atomics, full DWARF |

- **Cross-platform / Android / Wasm**: Cranelift compiles cleanly for Linux `x86_64`/`aarch64`, macOS Apple Silicon, Windows, and Android `aarch64` without cross-compiling C++ LLVM. On Android/iOS where runtime JIT (`W^X`) is restricted, pair Cranelift AOT (`*.cwasm` pinned to exact Wasmtime patch release) or Wasmtime's **Pulley** interpreter (`pulley-interpreter =51.0.0`).

## Verified Facts vs. Vendor Claims vs. Speculation

- **Verified primary facts**: `cranelift-codegen 0.138.0` dependency graph (`regalloc2 ^0.15.2`, `cranelift-assembler-x64 ^0.138.0`, `pulley-interpreter =51.0.0`) (`docs.rs`); `VeriISLE` CI PR `#14207`, `cvc5`/`z3` split, `ASLp` ARM ASL derivation, `relax_nan` soundness contract, and `5,134/5,134` mid-end `opt` instantiations (`github.com/bytecodealliance/wasmtime`); April 9, 2026 12-advisory disclosure including `CVE-2026-34987` (Winch) and `CVE-2026-34971` (AArch64 Cranelift) (`bytecodealliance.org`); OOPSLA 2025 and PLDI 2025 (`weval`) papers (`cfallin.org`).
- **Benchmarked / empirical claims**: `aegraph` RFC `-13%` runtime / `+1%` compile time on `SpiderMonkey.wasm` and `-3%` runtime / `-15%` compile time on `bz2` (`bytecodealliance/rfcs`); informal community JIT comparisons (~7× compile speedup, ~7% runtime gap vs. LLVM AOT) are workload-dependent and should be treated as directional rather than universal.
- **Forward-looking / architectural inference**: Timeline for full `x86-64` vendor-ISA VeriISLE parity and continuous AArch64 fuzzing runners; evaluating `cranelift-jit` for future `id` or `roc` hot-reload pipelines.

## Concrete Relevance to `developing-today/code` (`id`, `fleet`, `roc`, `launchpad`, Nix)

1. **Default to Cranelift (Never Winch) for Untrusted Wasm Plugins (`id` / `fleet`)**: Because Winch carried a Critical sandbox escape (`CVE-2026-34987`) and 3 additional table CVEs in April 2026, enforce Cranelift as the sole JIT/AOT backend for untrusted Wasmtime plugins on x86-64 and AArch64, and pin `wasmtime >= 52.0.0` (or LTS `>= 48.0.12`).
2. **Keep `rustc_codegen_cranelift` for Dev Loops, LLVM for Release**: Use `cg_clif` + `wild`/`mold` for fast local `cargo check`/`cargo test` iteration across `developing-today/code`, while keeping LLVM + PGO/BOLT for production `id` and `fleet` release binaries (especially where relaxed/acquire-release atomics and SIMD auto-vectorization matter).
3. **Adopt CI-Gated Verification Discipline**: `CVE-2026-34971` is a direct lesson for our own `Kani`/`Miri`/`Verus` checks on `id` and `roc` FFI boundaries—out-of-tree or manual verification suites silently rot across releases unless wired into PR CI with a cached artifact layer (like `isle-veri-cache`).
4. **Roc & Embedded DSL JIT Optionality**: While Roc's Zig compiler rewrite targets direct native/LLVM/Wasm codegen, `cranelift-codegen` `0.138` remains the cleanest pure-Rust embedded JIT option if `id` or `super` needs runtime-compiled query/filter expressions or `facet-rs` zero-copy deserialization JITs without dragging LLVM into Nix closures.
