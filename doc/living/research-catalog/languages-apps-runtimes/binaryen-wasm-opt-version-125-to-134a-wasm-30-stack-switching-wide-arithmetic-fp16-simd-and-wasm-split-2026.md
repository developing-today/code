# WebAssembly Binaryen & `wasm-opt` (`version_125`–`version_134.a`): Wasm 3.0, Stack Switching, Wide Arithmetic, FP16 SIMD, and `wasm-split` (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane3-b044-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Executive Summary

Between November 2025 and December 2026, WebAssembly's primary optimizer and compiler infrastructure—[Binaryen](https://github.com/webassembly/binaryen/releases)—shipped ten releases from `version_125` (November 19, 2025) through `version_134.a` (December 3, 2026). Following the completion of WebAssembly 3.0 on September 17, 2025 ([WASM 3.0 overview](https://99helpers.com/file-types/wasm)), Binaryen's 2026 cycle focused on three fronts: upgrading the C++ toolchain baseline to **C++20** (`version_129`), landing next-wave post-3.0 proposals (**Stack Switching**, **Wide Arithmetic**, **FP16 SIMD**, **Shared-Everything Threads / GC RMW**), and hardening whole-module code splitting and size optimization (`wasm-split`, `wasm-merge`, `RemoveExports`, and `wasm-opt -Oz`).

For `developing-today/code`—especially the Roc WebAssembly playground, browser-hosted demos, and Rust/Zig Wasm modules—Binaryen is the final binary-size and throughput gate before deployment. One operational caveat at the tip of the 2026 release train: **`version_134.a` (December 3, 2026) is missing its Node.js build artifact** due to a CI build error; workflows requiring the `node` package must pin `version_133` (September 21, 2026) until a follow-up patch restores it ([WebAssembly/binaryen Releases](https://github.com/webassembly/binaryen/releases)).

## Release Cadence (`version_125` – `version_134.a`)

| Release         | Date       | Notable Highlights & Operational Impact                                                                                                                                                                                                         |
| :-------------- | :--------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `version_125`   | 2025-11-19 | Post-Wasm 3.0 baseline release                                                                                                                                                                                                                  |
| `version_126`   | 2026-02-13 | Early 2026 optimizer and GC pass refinements                                                                                                                                                                                                    |
| `version_127`   | 2026-03-10 | Pre-C++20 stabilization release                                                                                                                                                                                                                 |
| `version_128`   | 2026-03-13 | Rapid point release following `version_127`                                                                                                                                                                                                     |
| `version_129`   | 2026-04-01 | **C++17 -> C++20 upgrade** (`#8218`); Stack Switching (`cont.bind`, subtyping, validation); `wasm-split` exclusive moves & transitive globals; `wasm-merge` split-manifest output; multibyte array load/store; Shared-Everything Threads GC RMW |
| `version_130`   | 2026-06-01 | **Wide Arithmetic** (`i64.add128`/`sub128`, `i64.mul_wide_s`/`u`); **FP16 SIMD**; `RemoveExports` pass; Fuzz-against-JS mode; compiler speedups (~4% empty-task skip, O(N^2) `CodeFolding` fix); Alpine 8 MB stack                              |
| `version_131`   | 2026-07-15 | Mid-2026 maintenance and pass stability                                                                                                                                                                                                         |
| `version_132`   | 2026-08-12 | Late-summer optimizer release                                                                                                                                                                                                                   |
| `version_133`   | 2026-09-21 | Last 2026 release with complete `node` build artifact                                                                                                                                                                                           |
| `version_134.a` | 2026-12-03 | Latest 2026 release; **`node` build omitted due to CI build error**                                                                                                                                                                             |

Source: [WebAssembly/binaryen Releases](https://github.com/webassembly/binaryen/releases).

## Key Architectural & Language-Proposal Milestones

### 1. Toolchain Baseline: C++20 & Compiler Performance

- **C++20 Migration (`version_129`, `#8218`)**: Binaryen upgraded its codebase from C++17 to C++20 and landed GCC 16 compatibility fixes (`#8559`). Downstream Nix or source builds must ensure a C++20-capable host compiler.
- **Optimizer Throughput (`version_130`)**: Skipping empty pass tasks saved ~4% runtime (`#8571`), optimizing leaf visitors added ~1.5% (`#8581`), `CodeFolding` eliminated an $O(N^2)$ bottleneck (`#8599`), and `SimplifyLocals` / `DuplicateFunctionElimination` moved to `unordered_set` (`#8600`).
- **Alpine / musl Stability (`version_130`, `#8595`)**: Raised the default thread stack size on Alpine builds to **8 MB**, preventing deep-IR recursion overflows in containerized CI pipelines.

### 2. Stack Switching & Continuation Subtyping (`version_129`)

- Added `cont.bind` partial argument binding (`#8464`), continuation subtyping (`#8463`), stack-switching validation (`#8467`), and trap-on-null-continuation semantics (`#8477`).
- Directly relevant to effect-based runtimes, async/fiber schedulers, and future Zig/Roc Wasm targets that model cooperative concurrency without Asyncify's code-size overhead.

### 3. Wide Arithmetic & FP16 SIMD (`version_130`)

- **Wide Arithmetic**: Implemented `i64.add128` / `i64.sub128` (`#8638`), `i64.mul_wide_s` / `i64.mul_wide_u` (`#8652`), dedicated feature flag (`#8639`), and C + JS API bindings (`#8660`). Crucial for 128-bit cryptographic arithmetic (e.g., Poly1305, ChaCha/X25519, BLAKE3 helpers) and big-integer math in Rust/Zig Wasm builds.
- **FP16 SIMD**: Added `f32x4.promote_low_f16x8` (`#8578`) and `f16x8.demote_{f64x2,f32x4}_zero` (`#8580`), plus Relaxed SIMD and relaxed atomics fuzzing coverage (`#8673`, `#8676`).

### 4. Shared-Everything Threads & GC RMW (`version_129`)

- Added `atomic.wait` and `struct.wait` traps on unshared allocations (`#8497`, `#8498`), multibyte array load/store (`#8059`, `#8504`), and `Heap2Local` support for `StructCmpxchg` and `ArrayCmpxchg`.

### 5. Code Splitting, Export Pruning & Fuzzing (`version_129`–`version_130`)

- **`wasm-split` (`version_129`)**: Moves exclusive items (`#8441`), splits transitive globals (`#8442`), removes unnecessary `ref.func` trampolines (`#8443`), and cleans dead globals (`#8505`).
- **`wasm-merge` (`version_129`, `#8534`)**: Emits split-manifest output to coordinate multi-module bundling.
- **Export Hygiene**: `MinifyImportsAndExports` handles name collisions (`#8550`); `RemoveExports` (`version_130`, `#8670`, `#8674`) supports comma-separated lists and response files; `PreserveImportsExportsJS` (`#8592`) protects JS host-boundary symbols during aggressive `-Oz` shrinking.
- **Differential Verification (`version_130`)**: New **Fuzz against JavaScript** mode (`#8655`) and `wasm-reduce` delta-debugging improvements for empty functions (`#8640`).

## Relevance to `developing-today/code`

1. **Roc Playground & Browser Wasm Bundles**: Pairing Roc's Zig-rewritten Wasm output with `wasm-opt -Oz` and `wasm-split` reduces cold-load transfer sizes without hand-editing host glue. See [Roc Compiler Zig Rewrite (2025–2026)](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md).
2. **Containerized CI Builds**: When packaging `wasm-opt` in Alpine/musl containers, prefer `version_130+` for the 8 MB stack fix (`#8595`), and pin `version_133` if Node-based JS wrappers are required until `version_134.a`'s Node artifact gap is resolved.
3. **Component-Model Pipeline**: Coordinate `wasm-opt` with `wasm-tools` validation and `wasm-smith` fuzzing before targeting Wasmtime or browser runtimes. See [Wasm-Tools, Wasm-Smith & Wasmtime Component Model Linker Pipeline (r1 Starter)](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md).

## Related Research

- **Companion `r1` Starter**: [Wasm-Tools, Wasm-Smith & Wasmtime Component Model Linker Pipeline (2026)](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md)
- **Existing Lane 3 Cross-Links**:
  - [Roc Compiler Zig Rewrite (2025–2026): 89%–92% Zig Codebase, Roc Playground Wasm & Headerless Echo Platform](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
  - [Zig 0.16.0 (2026): Io as an Interface, io_uring Fibers, New ELF Linker & LLVM 21](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
