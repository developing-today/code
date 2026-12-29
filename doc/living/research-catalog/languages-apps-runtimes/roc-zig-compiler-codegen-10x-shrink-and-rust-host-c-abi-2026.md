# Roc Zig Compiler Rewrite (2026 Refresh): 10× Codegen Shrink, Canonical IR & Rust-Host C-ABI Boundary

- **Slug**: `roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026`
- **Category**: Functional Compilers, Zig Codegen & C-ABI Host/Platform Boundaries
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Roc Pure-App + Rust-Host C-ABI Boundary Prototype for `id` & Arcade Starter](./roc-pure-app-rust-host-c-abi-boundary-for-id-and-arcade-starter.md)
  - [Roc New Zig Compiler `ReleaseSafe` & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
  - [Zig 0.16 → 0.17.0 (Oct 2026) `std.Io.Evented`, Type Resolution & ELF Linker](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Mid-to-late 2026 engineering evaluations confirm that **Roc's Zig compiler rewrite** remains pre-`0.1` yet architecturally striking: rewriting the LLVM codegen layer from Rust into Zig shrunk the implementation roughly **10×**—from **~18,000 lines of Rust to ~1,700 lines of Zig** using Zig `comptime`—while shifting the pipeline from Mono IR toward **Canonical IR** (pre-monomorphization) ([Getting Started with Roc — asopi.tech, July 3, 2026](https://asopi.tech/en/blog/20260703_2/)). Crucially, Roc intentionally decouples _compiler implementation language_ (Zig, tested against **Zig 0.16.0** in upstream compiler-tree checks) from _platform host language_ (Rust, e.g., `basic-webserver v0.13.1` on `hyper` + `tokio`, and `basic-cli v0.20.0`), binding pure Roc applications to effectful hosts across a clean **C-ABI boundary** (`roc_app_main`, etc.) ([asopi.tech](https://asopi.tech/en/blog/20260703_2/), [roc-lang/roc#10317](https://github.com/roc-lang/roc/issues/10317)).

## 2. Rewrite Architecture, Platforms & Benchmarks (2026)

| Dimension                                   | Verified 2026 State                                                                                                                                  | Notes & Caveats                                                                                                                                                                                           |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compiler Codegen Shrink**                 | **~18,000 LoC Rust → ~1,700 LoC Zig** (10× shrink)                                                                                                   | Driven by Zig `comptime`; transitions Mono IR → Canonical IR ([asopi.tech](https://asopi.tech/en/blog/20260703_2/))                                                                                       |
| **Incomplete Rewrite Surface (Mid-2026)**   | Match expressions, lambdas, complex unions, refcounting, debug info; top priority: builtins (`#9596`)                                                | Confirms Roc is still pre-`0.1` and not yet feature-complete for arbitrary production apps                                                                                                                |
| **Reference Platforms**                     | **`basic-cli v0.20.0`** (files, HTTP, TCP, CLI args); **`basic-webserver v0.13.1`** (Jan 2026, Rust `hyper` + `tokio`)                               | All side effects live in the Rust host; Roc app compiles to pure C-ABI exports                                                                                                                            |
| **Build vs. Test Speed (Parser Prototype)** | Roc: **1,049 LoC**, **4.7 s** release build, **0.8 s** dev build, **0.3 s** tests vs. Rust: **2,964 LoC**, **165 s** release build, **0.01 s** tests | Single-project benchmark (`asopi.tech`); Roc compiles ~35× faster in release, while Rust unit-test execution is ~30× faster                                                                               |
| **Native + Wasm Verification Matrix**       | Tested on macOS arm64 (and x86-64 via Rosetta 2) + **Node.js 26.4.0 Wasm host** (`release-fast-afef9119`, July 21, 2026)                             | Upstream `roc-lang/roc#10317` caught a `SpecConstr` phantom-root-argument miscompilation on loop-carried values across native & Wasm ([roc-lang/roc#10317](https://github.com/roc-lang/roc/issues/10317)) |

## 3. Trade-Offs & Failure Modes

- **Optimizer Correctness Edge Cases**: `roc-lang/roc#10317` shows that aggressive specialization passes (`SpecConstr`) can still introduce subtle ABI/argument-shape bugs on loop-carried values across both native and Wasm targets—reinforcing the need for differential native-vs-Wasm test matrices.
- **Pre-`0.1` Churn & Missing Debug Info**: Until refcounting, complex unions, and DWARF/PDB debug info land in the new Zig backend, diagnosing performance or memory bugs inside Roc modules requires relying on host-side instrumentation and small, pure functional boundaries.
- **Zig Version Coupling**: Because the compiler tracks recent Zig toolchains (`Zig 0.16.0` in July 2026; Zig `0.17.0` landed Oct 2026), Nix flake pinning is mandatory to keep Roc compiler builds reproducible.

## 4. Concrete Relevance to `developing-today/code`

- **Rust Storage/Runtime + Pure Roc Logic (`id` & ROC Arcade)**: The `"Rust host + Roc pure app over C ABI"` boundary maps directly to `developing-today/code`'s architecture—keeping networking (`iroh`, `quinn`), storage, and OS/Android/Wasm I/O in Rust while isolating pure game/protocol/parser logic in fast-compiling Roc modules.
- **Cross-Platform / Wasm Parity**: Running every Roc module through a dual native + Node/Wasm CI test matrix (mirroring `roc-lang/roc#10317`) catches `SpecConstr` and ABI regressions before they reach browser or Arcade builds.

## 5. Primary Citations

- [Getting Started with Roc: A Pure Functional Language Meant to Ride Alongside Rust (asopi.tech, July 3, 2026)](https://asopi.tech/en/blog/20260703_2/)
- [`SpecConstr` adds a phantom root argument after loop-carried values — roc-lang/roc#10317 (July 22, 2026)](https://github.com/roc-lang/roc/issues/10317)
