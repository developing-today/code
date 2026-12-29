# QBE 1.3 (June 2026): `mgen` Instruction Selection, Windows ABI, `extern` PIC Shared Objects, and Trade-Offs vs. Cranelift and LLVM for Roc, Zig, and `id`

- **Category**: Languages, Apps & Runtimes — Compiler Backends, SSA Codegen & Dynamic Linking / ABI Boundaries
- **Status**: Living Research Note (`research-library-lane3`, `Refs #20785`)
- **Last Verified**: 2026-12-28
- **Primary Sources**:
  - [QBE 1.3 Release Notes](https://c9x.me/compile/release/qbe-1.3.html) (June 1, 2026)
  - [QBE Releases Archive](https://c9x.me/compile/releases.html) (`qbe-1.3.tar.xz`, SHA-256 `d587905d620dc5e1d2bfa7c2cc642b9b837aa89a3188c6e37b53d756cf66e320`, commit `c0818978acec60ebb6167fade60fb7012cbf20ca`)
  - [QBE Compiler Backend Overview](https://c9x.me/compile/)
  - [LWN.net Weekly Edition (July 16, 2026)](https://lwn.net/Articles/1081915/)
  - [`modernc.org/qbe` Pure-Go Port](https://pkg.go.dev/modernc.org/qbe)
  - [`lambdaclass/lean-compiler-backend`](https://github.com/lambdaclass/lean-compiler-backend)
  - [Cesium Proposal P-0004: Freestanding Targets](https://cesiumlang.org/v0.1.0/proposals/0004-freestanding-targets/)
  - [Ubuntu 26.04 `harec 0.26.0` Package](https://ubuntu.pkgs.org/26.04/ubuntu-universe-arm64/harec_0.26.0-1_arm64.deb.html)

## Executive Summary

On June 1, 2026, QBE shipped [version 1.3](https://c9x.me/compile/releases.html), its largest release since 1.0 (~7,000 lines added and ~1,500 removed in a `275 KiB` `.tar.xz` source archive). QBE's stated design target is delivering ~70% of the runtime performance of industrial optimizing compilers (`gcc -O2` / LLVM) in ~10% of the codebase size while implementing the full C ABI across `amd64`, `arm64`, and `rv64`. Version 1.3 directly addresses three long-standing blockers for real-world native toolchains and shared-library builds:

1. **Scalar & CFG optimization uplift without sacrificing streaming compilation**: Vetted GVN/GCM, loop optimization, if-elimination, and CFG simplification passes raised QBE's vanilla CoreMark score from roughly 40% of commercial compilers in QBE 1.2 to **over 63%** (and **70%** when `ee_isdigit` is inlined and `crcu8` is written branch-free), while cutting the Hare compiler test suite runtime by **33%** (`1.7s` vs. `2.6s` on `qbe-1.2`). Function inlining was deliberately kept out to preserve QBE's streaming per-function compilation model.
2. **Metaprogrammed instruction selection (`mgen`)**: A new OCaml code generator compiles Lisp-like IL pattern blocks embedded in comments directly into idiomatic C inside `isel.c` plus a compact bytecode matcher interpreted by `runmatch()`, replacing fragile hand-written Plan 9-style tree-numbering rules for associative and commutative operations.
3. **Windows ABI (`-t amd64_win`) and ELF/PIC shared-object linking (`extern` `DYNCONST`)**: QBE 1.3 upstreamed Scott Graham's Windows x64 ABI backend (emitting AT&T-syntax assembly suited for MinGW's assembler) and Michael Forney's plan for indirect global access (`extern $sym`, `DYNCONST` in the IL spec), enabling GOT-based position-independent code and `.so` / shared-object emission on most targets.

For `developing-today/code` (`id`, `Fleet`, `Launchpad`, and `Roc`), QBE 1.3 is **not** a drop-in replacement for LLVM 22/23 or Cranelift in production Rust/Wasmtime workloads (it lacks SIMD vectorization, atomic memory-ordering primitives, full DWARF debug info beyond experimental `dbgfile`/`dbgloc` directives from 1.2, and freestanding/kernel attributes). However, QBE 1.3 is now a serious reference point and candidate backend for fast-compile C/DSL/scripting frontends, cross-language C-ABI conformance harnesses, and hermetic Nix/bootstrap toolchains where a 275 KiB pure-C SSA backend dramatically outperforms multi-gigabyte LLVM builds.

## Release Timeline & Verified 1.3 Engineering Changes

| Release     | Date       | Archive Size | Key Verified Milestones                                                                                                                                                                                                                                                                                                                    |
| :---------- | :--------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **QBE 1.0** | 2022-06-22 | `238 KiB`    | Target parity across `amd64`, `arm64`, and `rv64` after 8 years of development ([Releases](https://c9x.me/compile/releases.html)).                                                                                                                                                                                                         |
| **QBE 1.1** | 2023-02-01 | `240 KiB`    | `arm64_apple` target, thread-local storage (TLS), `blit` instruction for small aggregates, `hlt` non-termination instruction, stack-slot coalescing ([Releases](https://c9x.me/compile/releases.html)).                                                                                                                                    |
| **QBE 1.2** | 2024-02-16 | `241 KiB`    | Stack-slot coalescing correctness fixes; experimental `dbgfile` and `dbgloc` directives ([Releases](https://c9x.me/compile/releases.html)).                                                                                                                                                                                                |
| **QBE 1.3** | 2026-06-01 | `275 KiB`    | ~7k LOC added / ~1.5k deleted: GVN/GCM + CFG/loop optimizations (CoreMark `>63%` vanilla / `70%` adjusted, Hare test suite `33%` faster), `mgen` OCaml IL matcher (`isel.c` / `runmatch()`), `-t amd64_win` Windows ABI, `extern` `DYNCONST` PIC/GOT shared-object support ([Release Notes](https://c9x.me/compile/release/qbe-1.3.html)). |

### 1. Optimization Pipeline & The Streaming Inlining Boundary

Upstream profiling on CoreMark showed `qbe-1.2` sitting near ~40% of `gcc -O2`, heavily dragged down by two non-idiomatic C hot functions (`ee_isdigit` and `crcu8`). Rather than adding a whole-module call graph and inliner, QBE 1.3 added a vetted subset of intra-procedural passes (including GVN/GCM, loop optimization, if-elimination, and CFG simplification) on top of its existing SSA copy elimination, sparse conditional constant propagation (SCCP), dead-instruction elimination, small stack-slot registerization, split SSA spiller, and linear register allocator with hinting ([Overview](https://c9x.me/compile/), [Release Notes](https://c9x.me/compile/release/qbe-1.3.html)).

- **Verified upstream benchmark result**: Vanilla CoreMark jumped from ~40% to **>63%** of commercial compilers; inlining `ee_isdigit` and rewriting `crcu8` branch-free brings QBE 1.3 to its **70%** target. On a realistic multi-file workload (the Hare test suite), runtime dropped **33%** (`2.6s` down to `1.7s`) ([Release Notes](https://c9x.me/compile/release/qbe-1.3.html)).
- **Architectural trade-off**: Because QBE processes one function at a time in a streaming pass, cross-function inlining remains intentionally omitted. Frontends targeting QBE that depend on heavy abstraction erasure (like Roc specialization or Rust monomorphization/trait-method inlining) must either inline hot helpers in the frontend IR before emitting QBE IL or accept function-call overhead in tight inner loops.

### 2. `mgen`: Metaprogrammed Instruction Selection Without a Heavy Build Dependency

Prior to 1.3, QBE's instruction selector used hand-written bottom-up tree numbering inspired by Ken Thompson's Plan 9 C compiler, which made handling commutative and associative arithmetic patterns error-prone. QBE 1.3 introduces `mgen`, an offline OCaml tool that parses Lisp-style IL pattern comment blocks, generates idiomatic C code inline below the comment block in `isel.c`, associates each DAG node number with a bitset of matched top-level patterns, and emits compact bytecode programs executed by `runmatch()` to extract pattern variables ([Release Notes](https://c9x.me/compile/release/qbe-1.3.html)).

- **Operational win for Nix & hermetic builds**: Because `mgen` commits its generated C directly into `isel.c`, downstream packagers and `nix` derivations building QBE 1.3 from `qbe-1.3.tar.xz` still need **only a C compiler**—OCaml is only required when modifying the instruction-selection patterns themselves.
- **Comparison with Cranelift's ISLE**: Both projects converged on declarative pattern-matching DSLs for instruction selection (`mgen` in QBE 1.3 vs. ISLE + VeriISLE formal verification in Cranelift — see [Cranelift 0.138 & VeriISLE](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)). `mgen` keeps QBE's runtime C footprint tiny and readable, whereas ISLE integrates with e-graph mid-end rewrites (`aegraph`) and SMT-backed soundness proofs.

### 3. Windows ABI (`-t amd64_win`) & Shared-Object PIC (`extern` `DYNCONST`)

Two 1.3 additions directly matter for cross-platform DLL/shared-library workflows:

- **Windows x64 ABI (`-t amd64_win`)**: Upstreamed from Scott Graham's derivative work. Note the verified caveat from the release notes: QBE continues to emit **AT&T-syntax assembly** and is best paired with the **MinGW assembler** rather than MSVC's `ml64`, and the upstream author noted they had not personally tested it on Windows ([Release Notes](https://c9x.me/compile/release/qbe-1.3.html)). Teams targeting Windows MSVC toolchains should verify COFF/MinGW object-linking compatibility before adopting `-t amd64_win`.
- **Position-Independent Code & Shared Objects (`extern` `DYNCONST`)**: Previously, QBE could not cleanly generate or link ELF shared objects because its IL lacked a representation for indirect global-symbol addressing (such as GOT loads on ELF). QBE 1.3 adds the `extern` "dynamic constant" (`DYNCONST`) flag for symbols whose runtime addresses are resolved by the dynamic linker or runtime rather than static link-time relocation:

```qbe
function w $load() {
@start
	%v =w load extern $dlvar
	ret %v
}
```

This unblocks compiling QBE-emitted code into `.so` shared libraries and calling across dynamic-linker boundaries on most supported targets ([Release Notes](https://c9x.me/compile/release/qbe-1.3.html), [LWN.net](https://lwn.net/Articles/1081915/)).

## Ecosystem Adoption & Derivative Backends (2025–2026)

QBE's compact IL (`275 KiB` reference implementation) has made it a shared substrate well beyond its original C frontend (`cproc`):

- **Hare (`harec 0.26.0`, Feb 2026)**: Remains the highest-profile production systems language built on QBE, shipping in Ubuntu 26.04 Universe (`harec_0.26.0-1`) with a ~403 KB installed compiler footprint ([Ubuntu 26.04 `harec`](https://ubuntu.pkgs.org/26.04/ubuntu-universe-arm64/harec_0.26.0-1_arm64.deb.html)) and seeing an immediate 33% test-suite speedup on QBE 1.3.
- **Pure-Go QBE port (`modernc.org/qbe`)**: Implements `amd64_sysv`, `amd64_apple`, `amd64_win`, `arm64`, `arm64_apple`, `rv64`, plus Go's `amd64_goabi0` and `arm64_goabi0` calling conventions with byte-for-byte output parity against upstream C QBE on the test corpus and safe concurrent `Main(...)` invocation ([`modernc.org/qbe`](https://pkg.go.dev/modernc.org/qbe)).
- **Formally-audited / Lean-based QBE-compatible backend (`lambdaclass/lean-compiler-backend`)**: Uses QBE 1.3 as its primary IL, backend, and ABI baseline, compiling `qbe`, `cproc`, `zlib`, `libyaml`, `LZ4`, and 30/33 units of Lua on Linux ARM64/x86-64 while explicitly deferring Windows AMD64 ([`lean-compiler-backend`](https://github.com/lambdaclass/lean-compiler-backend)).

## Hard Limitations & Non-Goals (Verified Constraints)

Before considering QBE 1.3 for any component in `developing-today/code`, account for its deliberate non-goals:

- **No freestanding/kernel codegen attributes**: As documented in [Cesium Proposal P-0004 (updated Nov 2026)](https://cesiumlang.org/v0.1.0/proposals/0004-freestanding-targets/), QBE does not provide interrupt calling conventions, naked functions, explicit `noredzone`, custom stack-probe controls (`__chkstk`), or fine-grained per-function target-feature toggles; kernels and bare-metal firmware still require LLVM or a custom backend.
- **No auto-vectorization or portable SIMD IL**: QBE focuses on scalar integer and IEEE 32/64-bit floating-point codegen; compute-heavy numerical or audio/arcade kernels still need LLVM, Zig's `@Vector`, or Rust SIMD crates.
- **Minimal debug info**: QBE 1.2 added experimental `dbgfile` and `dbgloc` line-number directives, but full DWARF variable-location, type-table, and unwind-frame emission remains out of scope for QBE itself (frontends like Hare have had to shoulder significant DWARF work externally).
- **No cross-function inlining**: Streaming per-function compilation keeps compile times under ~2 seconds on modest hardware ([Overview](https://c9x.me/compile/)), but places all inlining responsibility on the frontend.
- **Assembly-output pipeline**: QBE emits textual assembly (`.s`) rather than in-memory ELF/Mach-O/COFF object files or JIT pages, requiring an external assembler and linker (`as`/`cc`/`lld` or MinGW `as` on Windows).

## Comparison: QBE 1.3 vs. Cranelift, LLVM 22/23, and Zig/Roc Dev Backends

| Dimension                               | QBE 1.3 (Jun 2026)                                                       | Cranelift (`0.138+`)                                          | LLVM (`22–23`)                                             | Roc / Zig Self-Hosted Dev Backends                                               |
| :-------------------------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------ | :--------------------------------------------------------- | :------------------------------------------------------------------------------- |
| **Source Footprint & Build Speed**      | `275 KiB` `.tar.xz` pure C; builds in seconds                            | Rust crate workspace; fast incremental builds                 | Multi-million LOC C++; heavy build & cache cost            | Integrated directly in compiler binary (no external C++ lib)                     |
| **Targets**                             | `amd64_sysv`, `amd64_apple`, `amd64_win`, `arm64`, `arm64_apple`, `rv64` | `x86_64`, `aarch64`, `riscv64`, `s390x`                       | Broadest (x86, ARM, RISC-V, Wasm, GPU/SPIR-V, embedded)    | Native x86_64/aarch64/Wasm (expanding rapidly)                                   |
| **Optimization Ceiling**                | ~63%–70% of `gcc -O2` (scalar/CFG; no inlining or SIMD)                  | Fast mid-end (`aegraph` + ISLE); strong JIT/dev perf          | Peak AOT optimization (LTO, PGO, BOLT, auto-vectorization) | Fast debug/dev iteration; delegates peak release opts to LLVM (or custom passes) |
| **Output & Linking Model**              | Textual `.s` assembly; ELF/PIC `.so` via `extern` `DYNCONST`             | In-memory JIT + object emission (`cranelift-object`)          | Object files, bitcode, LTO, full DWARF/CodeView            | Direct machine-code / object emission (skips textual assembler)                  |
| **C ABI & Shared-Object Fit**           | Full C ABI + 1.3 `extern` GOT/PIC; MinGW `as` for Win64                  | C ABI support; primarily Wasmtime / `rustc_codegen_cranelift` | Reference C/C++ ABI + CFI/sanitizers                       | Custom host ABI / C ABI boundary                                                 |
| **Best Fit in `developing-today/code`** | Lightweight C/DSL compilers, bootstrap tools, ABI fuzz targets           | `id`/`Fleet` Wasmtime JIT, fast Rust debug codegen            | Production release builds (`id`, `Fleet`, `OpenBLAS`/SIMD) | Rapid `Roc` & `Zig` dev-loop compilation                                         |

## Relevance & Actionable Takeaways for `developing-today/code`

1. **Roc & Zig dev-backend benchmark baseline**: As Roc's Zig rewrite ([Roc 0.1.0 Zig compiler](./roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026.md), [Roc Zig rewrite](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)) iterates on fast native dev backends alongside [LLVM 22–23](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md), QBE 1.3's `mgen` pattern-matcher and streaming GVN/GCM passes provide a concrete, auditable reference for achieving ~65%–70% of `gcc -O2` without whole-module inlining or LLVM's compile-time overhead.
2. **Cross-compiler C-ABI & PIC verification**: With QBE 1.3 now supporting `extern` `DYNCONST` shared-object linking and `-t amd64_win`, QBE + `cproc` can serve as a tiny, fast third-party C-ABI oracle alongside GCC/Clang in ABI boundary verification suites (see [abi-cafe & libabigail C-ABI verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md) and [ELF `DT_VERDEF` & `dlmopen` plugin isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)).
3. **Do not adopt QBE 1.3 for `id` or `Fleet` runtime hot paths**: Keep LLVM (for release builds, SIMD, PGO/BOLT, and full DWARF) and Cranelift (for Wasmtime JIT and fast Rust debug builds) as the primary backends; revisit QBE only for embedded scripting/DSL compilation or hermetic bootstrap utilities where a 275 KiB pure-C dependency is a decisive advantage.

## Related Catalog Entries

- [Cranelift 0.138 (`aegraph`, ISLE, VeriISLE) & Winch vs. LLVM](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [LLVM 22 to 23, ClangIR, BOLT, and Roc/Zig Compiler Milestones (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- [Roc 0.1.0 Official Release: Zig Compiler, Wasm Modules & Benchmarks](./roc-010-official-release-zig-compiler-wasm-modules-and-benchmarks-2026.md)
- [Roc Compiler Zig Rewrite (2025–2026): 89%–92% Zig Codebase & Playground Wasm](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning and `dlmopen` Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [`abi-cafe` and `libabigail` (`abidiff`) Cross-Compiler C-ABI Verification for Rust, Zig, and Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
