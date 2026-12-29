# `rustc_codegen_gcc` (`cg_gcc`) 2025–2026: `libgccjit` AOT Backend, Nightly `rustup` Distribution, AArch64 Bootstrap, Cross-Language LTO, GPLv3+ Boundary, and vs. Cranelift & `gccrs` for `fleet` and Nix

- **Category**: Languages, Apps & Runtimes (`research-library-lane3`)
- **Status**: Completed (2026-12-28)
- **Next Refresh**: 2027-06-28
- **Refs**: `#20785`
- **Primary Targets**: `developing-today/code` (`fleet`, `id`, Nix/Crane toolchains, C/Rust FFI & LTO boundaries)

## Executive Summary

Between October 2025 and November 2026, `rustc_codegen_gcc` (`cg_gcc`, [rust-lang/rustc_codegen_gcc](https://github.com/rust-lang/rustc_codegen_gcc)) crossed three operational thresholds that move it from a custom-fork research experiment to an installable nightly alternative backend for `rustc`:

1. **Official `rustup` distribution (Jan 22–23, 2026)**: Landed via [rust-lang/rust#151156](https://github.com/rust-lang/rust/pull/151156) as two nightly-only preview components for Linux `x86_64` hosts (`rustc-codegen-gcc-preview` and `gcc-x86_64-unknown-linux-gnu-preview`), enabling `RUSTFLAGS="-Zcodegen-backend=gcc" cargo +nightly build` with zero manual GCC compilation.
2. **Full `rustc` bootstrap on AArch64 and 99.79% UI test pass rate (Nov 3, 2026)**: In [Progress Report #44](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-44), maintainer Antoni Boucher (`antoyo`) achieved a full AArch64 `rustc` bootstrap and pushed UI tests from **6,676 passed / 47 failed** (Oct 2025, [Progress Report #38](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-38)) to **7,958 passed / 17 failed** (99.79%), while migrating subtree syncs to `josh-sync` and fixing high-memory array codegen via `gcc_jit_context_new_array_from_bytes`.
3. **Working full LTO and cross-language LTO with GCC-compiled C**: Landed in Oct 2025 ([Progress Report #38](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-38)) and refined through late 2026 (`-fno-lto` guard when linker-plugin LTO is off), unlocking cross-language inlining between GCC-built C libraries (or Linux kernel subsystems) and `rustc`-checked Rust crates.

For `developing-today/code`, `cg_gcc` is **not** a replacement for LLVM on WebAssembly, Android, or macOS/Windows (GCC lacks an in-tree Wasm backend, non-`x86_64` SIMD in `cg_gcc` is still at 0%, debug info is at 20%, and ThinLTO is at 5%). Its immediate value is as an **optional Linux `x86_64` nightly CI/differential-testing lane** (`fleet` / ABI parity verification) and a future **cross-language LTO bridge** where Rust links against GCC-compiled C/Fortran/OpenBLAS objects—while strictly respecting the **GPLv3+ toolchain distribution boundary** in Nix/R2 caches.

---

## Architecture & Compilation Pipeline

`rustc_codegen_gcc` plugs directly into `rustc_codegen_ssa`—the same backend interface used by `rustc_codegen_llvm` and `rustc_codegen_cranelift`—so the official `rustc` frontend handles parsing, macro expansion, name resolution, trait solving, borrow checking, MIR optimization, and monomorphization. Only final MIR-to-machine-code lowering is delegated to `libgccjit` in ahead-of-time (AOT) mode (`gcc_jit_context_compile_to_file`).

Key architectural facts (verified against [rust-lang/rustc_codegen_gcc](https://github.com/rust-lang/rustc_codegen_gcc) and [Progress Report #44](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-44)):

- **Patched `libgccjit` requirement**: Although `libgccjit` lives upstream in GCC, `cg_gcc` still depends on a rolling set of upstreaming patches in `antoyo`'s GCC fork (bundled automatically inside `gcc-x86_64-unknown-linux-gnu-preview`). Late-2026 additions include:
  - `gcc_jit_function_set_indirect_return` and `gcc_jit_function_type_set_indirect_return` (`sret` ABI parity required for AArch64 bootstrap).
  - `gcc_jit_function_set_named_return_value` and `gcc_jit_rvalue_set_bool_return_slot_optimization`.
  - `gcc_jit_context_new_array_from_bytes` (replacing per-element `RValue` construction and integer packing workarounds that previously caused severe RAM spikes on large static byte arrays).
  - Upstream-merged `libgccjit` + `c-family` common attribute handling and CPU feature discovery (`libgccjit: Add ability to get CPU features`).
- **Linker-plugin LTO**: Rather than emitting LLVM bitcode, `cg_gcc` emits GCC GIMPLE LTO streams into object files and passes GCC's LTO linker plugin flags (with leading dash fixes and `-fno-lto` guards when LTO is disabled) so `ld`/`lld` invokes GCC's WPA/LTRANS passes across both Rust and GCC-compiled C objects.
- **Diagnostic & IR inspection knobs**: `cg_gcc` exposes fine-grained dump variables (`CG_GCCJIT_DUMP_GIMPLE`, `CG_GCCJIT_DUMP_TREE_ALL`, `CG_GCCJIT_DUMP_IPA_ALL`, `CG_GCCJIT_DUMP_RTL`, `CG_GCCJIT_DUMP_CODE`, `CG_GCCJIT_DUMP_ALL_MODULES`) useful for differential miscompilation triage against LLVM.

---

## 2025–2026 Evolution & Maturity Scorecard

The table below tracks verified completion metrics reported directly in [Progress Report #38 (Oct 12, 2025)](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-38) and [Progress Report #44 (Nov 3, 2026)](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-44):

| Capability                       | Oct 2025 (#38)      | Nov 2026 (#44)      | Operational Implication                                         |
| :------------------------------- | :------------------ | :------------------ | :-------------------------------------------------------------- |
| Rustc UI tests (passed / failed) | 6,676 / 47 (99.30%) | 7,958 / 17 (99.79%) | High frontend/codegen fidelity on Linux `x86_64`                |
| `rustup` distribution            | 40%                 | **Done** (Jan 2026) | Nightly Linux `x86_64` host only (`-preview`); no cross yet     |
| Unwinding (`panic=unwind`)       | 80%                 | **Done**            | Full panic unwinding works; no longer forced to `-Cpanic=abort` |
| Full LTO & cross-language LTO    | 100%                | **Done**            | Supports Rust + GCC C cross-language inlining                   |
| AArch64 `rustc` bootstrap        | Not achieved        | **Done** (Nov 2026) | Stage-2/3 parity validated on AArch64 after `sret` refactor     |
| Target features detection        | 82%                 | 82%                 | Solid on `x86_64`; lagging on non-`x86_64`                      |
| Rust CI integration              | 60%                 | 80%                 | Nightly `rustup` CI active; `josh-sync` adopted                 |
| Function & variable attributes   | 22%                 | 60%                 | Significant upstream `c-family` attribute merge progress        |
| Pre-crater fixes & tests         | 0%                  | 16%                 | Ecosystem-wide Crater run is the next major gate                |
| Debug info (DWARF)               | 20%                 | 20%                 | **Not production-ready** for debugger/profiler workflows        |
| ThinLTO                          | 5%                  | 5%                  | Only full LTO works; slow link times for large workspaces       |
| Non-`x86_64` SIMD                | 0%                  | 0%                  | AArch64 NEON / SVE / RISC-V RVV SIMD intrinsics unmapped        |

---

## Comparison: `cg_llvm` vs. `cg_gcc` vs. `cg_clif` vs. `gccrs`

| Dimension            | `rustc_codegen_llvm` (`cg_llvm`)                   | `rustc_codegen_gcc` (`cg_gcc`)                         | `rustc_codegen_cranelift` (`cg_clif`)     | `gccrs` (GCC Rust frontend)                                                                                        |
| :------------------- | :------------------------------------------------- | :----------------------------------------------------- | :---------------------------------------- | :----------------------------------------------------------------------------------------------------------------- |
| Frontend             | Official `rustc` (100% Rust 2024)                  | Official `rustc` (100% Rust 2024)                      | Official `rustc` (100% Rust 2024)         | Independent C++ frontend in GCC                                                                                    |
| Primary goal         | Default production AOT optimizer                   | GCC-only targets, GCC C LTO, Linux kernel              | Fast debug/incremental compile times      | Clean-room non-`rustc` compiler for GCC                                                                            |
| Toolchain license    | `MIT OR Apache-2.0` (LLVM Apache-2.0 w/ exception) | Crate `MIT/Apache-2.0`; links `libgccjit` (**GPLv3+**) | `MIT OR Apache-2.0`                       | **GPLv3+** (GCC runtime exception)                                                                                 |
| Cross-language LTO   | Clang/LLVM C/C++                                   | **GCC C/C++/Fortran**                                  | None                                      | GCC C/C++ (future)                                                                                                 |
| Wasm / Android / iOS | Tier 1 / Tier 2 production                         | **No Wasm backend in GCC**; no Android `rustup`        | Limited (no full AOT mobile/Wasm release) | No Wasm; experimental Linux/kernel focus                                                                           |
| 2026 maturity        | Production standard                                | 99.79% UI tests; nightly `rustup` (`x86_64` Linux)     | Nightly `rustup` preview; fast dev builds | Compiling `libcore` & kernel experiments ([Cauldron 2026](https://conf.gnu-tools-cauldron.org/prg26/talk/KDPJHR/)) |

Distinction between verified facts and claims/speculation:

- **Verified facts**: `rustup` nightly availability on Linux `x86_64` ([rust-lang/rust#151156](https://github.com/rust-lang/rust/pull/151156)), 7,958/7,975 UI tests passing and AArch64 bootstrap ([Progress Report #44](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-44)), GPLv3+ toolchain linkage ([GitHub README](https://github.com/rust-lang/rustc_codegen_gcc)), and `gccrs` still targeting `libcore`/kernel experiments as of GNU Tools Cauldron Oct 2026 ([pretalx](https://conf.gnu-tools-cauldron.org/prg26/talk/KDPJHR/)) and its [August/November 2026 reports](https://gcc.gnu.org/pipermail/gcc-rust/2026-September/004703.html).
- **Unverified / open performance claims**: Maintainers explicitly withhold blanket runtime benchmark claims vs. LLVM because remaining bugs, unmapped non-`x86_64` SIMD, and missing ThinLTO/PGO/BOLT parity make aggregate comparisons premature. While GCC 15/16 occasionally beats Clang/LLVM on specific C microbenchmarks, any `cg_gcc` runtime win on Rust crates must be measured per-crate once Crater passes.

---

## Failure Modes, Risks & Licensing Boundaries

1. **GPLv3+ Toolchain Distribution Boundary (Critical for Nix & Cloudflare R2)**:
   - Per the [upstream README](https://github.com/rust-lang/rustc_codegen_gcc), while `rustc_codegen_gcc` itself is dual-licensed `MIT OR Apache-2.0`, it links against `libgccjit` (`GPLv3+`). Consequently, **any redistributed toolchain artifact** bundling `rustc` + `cg_gcc` + `libgccjit` triggers GPLv3+ source-offer obligations if mirrored publicly (e.g., on a public Nix binary cache / Cloudflare R2 bucket).
   - **Compiled output binaries** (e.g., `fleet` or `id` executables built by `cg_gcc`) do **not** inherit GPLv3+ merely from being compiled with `cg_gcc`.
2. **Binutils & LLVM `FileCheck` Sync Skew**:
   - Progress Report #44 and Sept 2026 maintainer notes document recurring CI breaks when `rust-lang/rust` bumps LLVM (`FileCheck` assembly test tooling) or when host `binutils` versions drift from the bundled GCC LTO plugin. Pinning exact nightly dates in `rust-toolchain.toml` is mandatory for reproducible CI.
3. **Debug Info (20%) & Profiling Blind Spots**:
   - Incomplete DWARF emission makes `cg_gcc` binaries unsuitable for `samply`, `perf`, or `lldb`/`gdb` debugging workflows compared to `cg_llvm`.
4. **No WebAssembly or Mobile Targets**:
   - GCC has no in-tree WebAssembly backend, and `cg_gcc`'s `rustup` distribution is currently Linux `x86_64` host-only without cross-compilation payloads. Android (`aarch64-linux-android` 16 KB ELF alignment), iOS, and `wasm32-*` workloads remain strictly on LLVM.
5. **No ThinLTO (5%) or BOLT/PGO Ecosystem Parity**:
   - Full GCC LTO increases link memory and wall time on large Rust workspaces; production release optimization for `id` and `fleet` still belongs to LLVM PGO + BOLT.

---

## Concrete Relevance & Recommendations for `developing-today/code`

1. **Adopt as an Opt-In Nightly Differential-Testing & ABI Parity Lane (Linux `x86_64`)**:
   - Keep default dev/release builds on `cg_llvm` (and evaluate `cg_clif` for fast local dev loops).
   - Add a manual/scheduled `workflow_dispatch` GitHub Actions job on `ubuntu` `x86_64` that installs `rustc-codegen-gcc-preview` + `gcc-x86_64-unknown-linux-gnu-preview` on a pinned nightly and runs unit/ABI tests for core pure-Rust crates (`id-core`, `fleet` control plane) to catch latent UB, inline-asm assumptions, or LLVM-specific ABI quirks early.
2. **Keep `cg_gcc` Toolchains Out of Public Nix/R2 Mirrors Until GPLv3+ Source Compliance Is Automated**:
   - If `developing-today/code` experiments with `cg_gcc` in Nix (`flake.nix` / `crane`), keep the GCC preview toolchain in an opt-in devShell or private cache rather than publishing unbundled binary closures to public R2 without matching GPLv3+ source tarballs.
3. **Watch Cross-Language LTO for Future C/Numerical FFI (`OpenBLAS`, `BLIS`, Kernel/eBPF Tooling)**:
   - Where `fleet` or numerical workloads link against GCC-compiled C libraries on Linux `x86_64`, `cg_gcc` cross-language LTO enables inlining across the C/Rust boundary without requiring a Clang rebuild of the C dependency—worth benchmarking once `cg_gcc` completes its upcoming Crater run and raises ThinLTO/non-`x86_64` SIMD maturity.
4. **Do Not Bet Mobile, Wasm, or Roc Backend Interop on `cg_gcc`**:
   - For `id` Android (`16 KB` page alignment), Cloudflare Workers/Wasm, and `roc` compiler interop, stay on LLVM 22/23 and Cranelift.

---

## Cross-Links & Related Catalog Entries

- [Cranelift 0.138, AEGraph, ISLE/VeriISLE & Winch vs. LLVM](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [LLVM 22–23, ClangIR, BOLT & Roc/Zig Compilers (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- [ABI Cafe & libabigail `abidiff` Cross-Compiler C ABI Verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Cargo PGO & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- [Crane 0.21–0.24.0 Nix Incremental Rust Builds & R2 Cache](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)
- [glibc 2.43–2.44 & Dec 2026 Dynamic Linker Breakthroughs](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)

## Primary References

- [rust-lang/rustc_codegen_gcc — GitHub Repository & README](https://github.com/rust-lang/rustc_codegen_gcc)
- [Antoyo's Blog — Progress Report #44: `rustc_codegen_gcc` can now bootstrap `rustc` on AArch64 (Nov 3, 2026)](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-44)
- [Antoyo's Blog — Progress Report #38: Cross-Language LTO & CI (Oct 12, 2025)](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-38)
- [rust-lang/rust#151156 — Nightly `rustup` distribution of `rustc-codegen-gcc-preview` (Jan 2026)](https://github.com/rust-lang/rust/pull/151156)
- [Rust for Linux — Building with `rustc_codegen_gcc`](https://rust-for-linux.com/rustc_codegen_gcc)
- [GNU Tools Cauldron 2026 — GCC Rust (`gccrs`) Update (Oct 2, 2026)](https://conf.gnu-tools-cauldron.org/prg26/talk/KDPJHR/)
- [GCC Rust Mailing List — `gccrs` August 2026 Monthly Report](https://gcc.gnu.org/pipermail/gcc-rust/2026-September/004703.html)
