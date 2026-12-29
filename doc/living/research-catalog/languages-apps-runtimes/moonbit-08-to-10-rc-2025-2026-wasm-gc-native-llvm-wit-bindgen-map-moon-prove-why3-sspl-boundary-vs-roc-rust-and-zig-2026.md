# MoonBit 0.8 → 1.0 RC (2025–2026): Wasm-GC, Native/LLVM, `wit-bindgen` `map<K,V>`, `moon prove` (Why3 SMT) & SSPL Boundary vs. Roc, Rust & Zig

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Status**: Researched (2026-12-26)
- **Refs**: `#20785`
- **Applies To**: Roc compiler/toolchain design, Rust/Zig Wasm Component Model plugins, `id`, `launchpad`, Nix/hermetic open-source licensing boundaries

## 1. Executive Summary

On **November 26, 2026**, the MoonBit team released the **MoonBit `1.0` Release Candidate**, declaring the compiler stable (bug-fixes only) ahead of a targeted **February 18, 2027** `1.0` GA release with a stabilized core library ([MoonBit 1.0 RC Announcement, Nov 26, 2026](https://www.moonbitlang.com/blog/tags/moon-bit); [About MoonBit](https://www.moonbitlang.com/about-us/)). Across 2025–2026 (`Beta` June 18, 2025 → `0.8.0` Feb 9, 2026 → `0.10` mid-2026 → `1.0 RC` Nov 26, 2026), MoonBit evolved into a multi-backend, garbage-collected, strongly typed language targeting **`wasm`**, **`wasm-gc`**, **`js`**, and **`native` (C + LLVM)** from a single unified compiler and IDE codebase.

For `developing-today/code`, MoonBit is a high-signal **architectural foil**—not an adoption target:

1. **Hard Licensing Boundary (SSPL)**: MoonBit's compiler source code was released in December 2024 under the **Server Side Public License (SSPL)** ([About MoonBit](https://www.moonbitlang.com/about-us/)). Because SSPL is **not** an OSI-approved open-source license, adopting MoonBit as a core toolchain dependency would introduce unacceptable copyleft/service-disclosure friction for `id`, `fleet`, `launchpad`, and Nix binary caches compared to **Roc** (UPL-1.0), **Rust** (MIT/Apache-2.0), and **Zig** (MIT).
2. **Design Patterns Worth Borrowing**: MoonBit's **5-rung built-in verification ladder** (assertions -> `inspect`/`json_inspect` snapshots -> `moon cram test` CLI transcripts -> QuickCheck property testing -> `moon prove` lowering `.mbtp` specifications to **Why3 + SMT solvers**), its early **`wit-bindgen` Component Model `map<K,V>`** support (`PR #1584`, April 14, 2026), and its `wasm-gc` binary-size advantage offer concrete engineering benchmarks for our Roc, Rust, and `launchpad` plugin toolchains.

## 2. Release Evolution & Architecture (2025–2026)

| Milestone                       | Date                    | Verified Capabilities                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Public Launch / Compiler Source | 2023-08-18 / 2024-12    | Launched with unified compiler/IDE architecture (`moon`, `mooncakes.io`); compiler source published under **SSPL** in December 2024 ([About MoonBit](https://www.moonbitlang.com/about-us/)).                                                                                                                                                                                                                       |
| Beta & `1.0` Roadmap            | 2025-06-18 / 2025-07-24 | Stabilized core syntax; previewed `#valtype` opt-in value types, structured concurrency with task cancellation, `defer` resource cleanup, regex/view pattern matching, and stdlib cleanup ([MoonBit 1.0 Roadmap](https://www.moonbitlang.com/blog/roadmap)).                                                                                                                                                        |
| `0.8.0`                         | 2026-02-09              | Added direct `FuncRef[_]` calls (for dynamic symbol loading / native JIT), debug panic backtraces across `wasm-gc`, `native`, and `LLVM` (excluding Windows native/LLVM at release), `declare` keyword (including `declare impl`), enum-style `suberror`, `struct` constructors, and reversed range loops (`4>..0`, `4>=..0`) ([MoonBit 0.8.0 Release](https://www.moonbitlang.com/updates/moonbit-0-8-0-release)). |
| Component Model `map<K,V>`      | 2026-04-14              | Merged `wit-bindgen` `map<K,V>` support (`#1584`) for MoonBit alongside Rust/Go/C/C++ ahead of WASI `0.3.x` adoption ([WASI Issue #943](https://github.com/WebAssembly/WASI/issues/943)).                                                                                                                                                                                                                           |
| `0.10` & `moon bench`           | 2026-07                 | Added `V128` 128-bit SIMD vector type and integrated `moon bench` measuring ops/sec, peak memory, allocations, and build size ([MoonBit Pearls Blog, Jul 2026](https://www.moonbitlang.com/pearls/)).                                                                                                                                                                                                               |
| Native/Wasm FFI ABI Update      | 2026-11-05              | Switched `Unit`-returning FFI functions (`extern "C"`) on `native`/`wasm`/`wasm-gc` to a no-return ABI ([MoonBit Updates](https://www.moonbitlang.com/updates/)).                                                                                                                                                                                                                                                   |
| **`1.0` Release Candidate**     | 2026-11-26              | Compiler declared stable (bug-fixes only), targeting **February 18, 2027** for full `1.0` + stable core library; highlighted `moonx` sandboxed single-file `.mbtx` scripts and `moon prove` Why3 SMT verification ([MoonBit 1.0 RC](https://www.moonbitlang.com/blog/tags/moon-bit)).                                                                                                                               |

### Multi-Backend Strategy & FFI/ABI Surface

- **Four Targets from One Package Graph**: A single workspace can emit `wasm` (linear memory), `wasm-gc` (delegating object allocation/collection to the host WasmGC runtime), `js`, and `native` (C + LLVM) binaries while sharing domain-model packages ([MoonBit 1.0 RC](https://www.moonbitlang.com/blog/tags/moon-bit)).
- **FFI & Dynamic Linking**: Native `extern "C"` functions, `FuncRef[_]` function pointers for dynamic symbol loading (`0.8.0`), and `wit-bindgen` guest codegen for Wasm Component Model interfaces. Unlike Rust/Zig, MoonBit is garbage-collected by default, relying on opt-in `#valtype` structs to avoid heap allocation in hot loops.
- **5-Rung Built-In Verification Ladder**: Rather than bolting on third-party runners, `moon` ships five native verification tiers: (1) `test` assertions, (2) `inspect` / `json_inspect` snapshot updates (`moon test --update`), (3) `moon cram test` CLI stdout/stderr/exit-code transcripts, (4) QuickCheck (`derive(Arbitrary)` / `derive(Shrink)`), and (5) `moon prove` lowering `.mbtp` predicates + loop invariants to **Why3 + SMT solvers** ([MoonBit 1.0 RC](https://www.moonbitlang.com/blog/tags/moon-bit)).

## 3. Benchmarks, Performance & Vendor Claims vs. Verified Facts

- **Verified Core Optimization Data (`moon bench`, July 2026)**: Public PR benchmarks on `moonbitlang/core#3620` illustrate backend performance ratios on the same workload after optimization: `native` **20.0 ms** (down from 48.9 ms, -59.1%), `wasm-gc` **25.2 ms** (down from 93.5 ms, -73.0%), `js` **22.3 ms**, and linear-memory `wasm` **80.2 ms** (down from 255.1 ms, -68.6%). Sorting improvements (`core#3711`) cut `sort n=1000` from 52.8 µs to 8.6 µs (6.1x) ([MoonBit Pearls, Jul 2026](https://www.moonbitlang.com/pearls/)).
- **Vendor-Reported Claims (Treat with Caution)**: MoonBit team publications report Wasm-GC outputs roughly an order of magnitude smaller than Rust linear-memory Wasm binaries (expected when omitting a bundled allocator/GC runtime) and up to 15x faster numeric loops than Java on the LLVM backend ([Deep Engineering Interview, Jun 2025](https://medium.com/deep-engineering/deep-engineering-3-designing-for-ai-and-humans-with-moonbit-core-contributor-zihang-ye-1145dfe1692d)), plus a prototype `moonxi-net` training loop claiming ~2x PyTorch GPU speed with acknowledged convergence/accuracy and second-order-gradient shortcomings ([MoonBit Pearls, Jul 2026](https://www.moonbitlang.com/pearls/)). None of these vendor claims have been independently reproduced on our `id`/`fleet` workloads.

## 4. Comparison: MoonBit `1.0 RC` vs. Roc, Rust & Zig

| Dimension               | MoonBit (`1.0 RC`, Nov 2026)                          | Roc (Zig-hosted compiler)                      | Rust (`1.95`–`1.100`)                                               | Zig (`0.16`–`0.17`)                 |
| ----------------------- | ----------------------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------- |
| Compiler license        | **SSPL** (non-OSI; redistribution risk)               | UPL-1.0 (OSI permissive)                       | MIT / Apache-2.0                                                    | MIT                                 |
| Memory model            | GC + WasmGC + opt-in `#valtype`                       | Automatic RC + opportunistic in-place mutation | Ownership/borrow checker (no GC)                                    | Manual + explicit `Allocator`       |
| Wasm & Component Model  | `wasm`, `wasm-gc`, `wit-bindgen` (`map<K,V>`)         | Linear Wasm + platform/host ABI                | Linear Wasm, `wasm32-wasip2`/`p3`, `wit-bindgen`                    | Linear Wasm, freestanding/WASI      |
| Formal verification     | Built-in `moon prove` (Why3 + SMT)                    | None built-in                                  | External (`Verus`, `Kani`, `Miri`)                                  | Comptime assertions / safety checks |
| Unified CLI & snapshots | `moon` (test, snapshot, cram, bench, prove) + `moonx` | `roc` (`test`, `check`, `dev`, `build`)        | `cargo` + external crates (`nextest`, `insta`, `proptest`, `divan`) | `zig build` / `zig test`            |

## 5. Concrete Takeaways for `developing-today/code`

1. **Maintain a Strict No-SSPL Toolchain Gate**: Do not introduce MoonBit into `developing-today/code`, Nix flakes, or `launchpad` production builds while the compiler remains under SSPL.
2. **Adopt the 5-Rung Verification Ladder Across Rust & Roc CI**: MoonBit's biggest DX insight is making snapshot (`insta`), CLI transcript (cram-style golden tests), property (`proptest`), and SMT proof (`verus`) tiers frictionless and uniform. Wire a clean standard test ladder into `id` and Roc platform repos so both humans and coding agents get fast, deterministic feedback.
3. **Track Wasm-GC vs. Linear-Memory Component Budgets**: For `launchpad` browser/edge plugins, watch how WasmGC runtimes (and Component Model `map<K,V>` in WASI `0.3.x`) shrink cold-start bundle sizes relative to Rust/Roc linear-memory modules, while keeping linear-memory Rust/Roc + `wasmtime` as our OSI-licensed production baseline.

## 6. Cross-References in `doc/living/research-catalog/languages-apps-runtimes/`

- [wit-bindgen 0.51–0.64: WASI P3 Async Rust, Zig & Kotlin Component Bindings (2026)](./wit-bindgen-051-to-064-wasip3-async-rust-zig-and-kotlin-component-bindings-2026.md)
- [WASI 0.3.3 Cooperative Threading, HTTP Filter World & Rust 1.100 Tier-2 `wasm32-wasip3` (2026)](./wasi-033-cooperative-threading-http-filter-world-and-rust-1100-tier2-wasm32-wasip3-2026.md)
- [Wasmtime 52 & Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel & WASI 0.3 (2026)](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
- [Verus (2025–2026): Rust SMT Deductive Verification, Ghost/Tracked, Z3 & RefinedRust](./verus-2025-2026-rust-smt-deductive-verification-ghost-tracked-z3-kverus-and-refinedrust-2026.md)
- [Gleam 1.16–1.19: Erlang Abstract Forms, TS FFI & Wasm Compiler API (2026)](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)
- [Rust Wasm Component Targets (`wasm32-none-component`, `wasm32-webp2`) vs. `wasm-bindgen` for `id` & Roc (2026)](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)
- [Zig 0.16–0.17 (Oct 2026): `std.Io`, Evented Type Resolution, `zig pkg` & ELF Linker (2026)](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md)

## 7. Primary Sources

- [MoonBit — The MoonBit 1.0 Compiler Is Stable (2026-11-26)](https://www.moonbitlang.com/blog/tags/moon-bit)
- [MoonBit — About Us & SSPL Compiler Source History](https://www.moonbitlang.com/about-us/)
- [MoonBit — `0.8.0` Release Notes (2026-02-09)](https://www.moonbitlang.com/updates/moonbit-0-8-0-release)
- [MoonBit — `1.0` Roadmap Preview (2025-07-24)](https://www.moonbitlang.com/blog/roadmap)
- [MoonBit — Pearls Blog: `moon bench` & `V128` SIMD Benchmarks (2026-07)](https://www.moonbitlang.com/pearls/)
- [MoonBit — Updates: `Unit` FFI No-Return ABI (2026-11-05)](https://www.moonbitlang.com/updates/)
- [WebAssembly/WASI Issue #943 — Component Model `map<K,V>` & `wit-bindgen` MoonBit PR #1584 (2026-07-23)](https://github.com/WebAssembly/WASI/issues/943)
- [Deep Engineering #3 — Designing for AI and Humans with MoonBit (2025-06-05)](https://medium.com/deep-engineering/deep-engineering-3-designing-for-ai-and-humans-with-moonbit-core-contributor-zihang-ye-1145dfe1692d)
