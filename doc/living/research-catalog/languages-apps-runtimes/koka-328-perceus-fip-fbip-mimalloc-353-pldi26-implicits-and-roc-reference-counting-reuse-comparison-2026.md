# Koka v3.2.8 (Sep 2026), Perceus Reference Counting, FIP/FBIP, `mimalloc v3.5.3`, and Roc Memory-Reuse Comparison

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3`)
**Related Issues:** `#20785`
**Scope:** [`Koka`](https://koka-lang.github.io/koka/doc/book.html) (`v3.1.3`–`v3.2.8`, July 2025 – September 17, 2026), **Perceus** garbage-free reference counting with reuse specialization (PLDI 2021), **FP² Fully in-Place Functional Programming** (`fip`/`fbip`/`hole` contexts, ICFP 2023 & PLDI 2024), **ICFP'25** first-order laziness, **PLDI'26** syntactic implicits with static overloading, **`mimalloc v3.5.3`** + `std/async`, **WasmFX** stack switching (Dec 2026), and direct architectural comparison against **Roc**'s Counting Immutable Beans / Perceus reuse pipelines.

## 1. Executive Summary

[`Koka`](https://koka-lang.github.io/koka/doc/book.html) (developed by Daan Leijen and collaborators at Microsoft Research) is a strongly typed functional programming language compiling to standard **C11** with **no tracing garbage collector and no heavy runtime**, combining **algebraic effect types/handlers** with **Perceus** precise reference counting and in-place memory reuse. Its **September 17, 2026** release (**`v3.2.8`**) introduced an initial `std/async` module, conditional and relative imports, and allocator performance gains via **`mimalloc v3.5.3`**, following **`v3.2.3`** (March 17, 2026; PLDI'26 _"Syntactic Implicits with Static Overloading"_) and **`v3.1.3`–`v3.2.0`** (July 2025; ICFP'25 _"First-Order Laziness"_ lazy constructors and `hole` constructor contexts).

Koka's own documentation is candid about maturity: **Koka v3 is a research language not yet ready for production**, primarily lacking mature async libraries and package management ([Koka Book](https://koka-lang.github.io/koka/doc/book.html)). Its high strategic value for `developing-today/code`—especially **Roc**—lies in its peer-reviewed compiler algorithms: Perceus's precise ownership-passing RC, drop-guided reuse specialization, and static `fip`/`fbip` zero-allocation proofs directly inform Roc's opportunistic in-place mutation and C-ABI runtime design.

## 2. Core Architecture: Perceus, FIP/FBIP, and Algebraic Effect Handlers

### 2.1 Perceus: Garbage-Free Reference Counting with Reuse (PLDI 2021)

Unlike C++ `std::shared_ptr` or naive lexical-scope RC (which retains dead objects until the end of an enclosing block), **Perceus** ([Microsoft Research Technical Report](https://www.microsoft.com/en-us/research/wp-content/uploads/2020/11/perceus-tr-v1.pdf)) uses a linear resource calculus to emit **precise** reference counting where ownership is passed down into callees and objects are freed immediately upon their last use:

- **Drop-Reuse Analysis (`drop-reuse`):** Before emitting standard RC decrements, Perceus pairs consumed pattern-matched constructors with newly allocated constructors of compatible size on the same control-flow path. If `is-unique(x)` holds at runtime, `drop-reuse` drops `x`'s children and returns a **reuse token (`&x`)** so the new constructor overwrites the existing cell in place with zero `free`/`malloc` traffic.
- **Reuse Specialization:** When a constructor is rebuilt from a reuse token (`Node@ru(...)`), unchanged fields are skipped entirely—turning purely functional red-black tree balancing or in-order Morris traversals into pointer-mutating C11 loops when inputs are uniquely owned.
- **Zero-Runtime C11 Compilation:** Because Perceus emits plain C11 paired with `mimalloc`, compiled Koka binaries link directly with C/C++ libraries without a tracing GC pause or foreign-thread registration barrier.

### 2.2 Fully in-Place Functional Programming (`fip` / `fbip` & `hole` Contexts)

Building on Perceus, **FP² (ICFP 2023)** ([Microsoft Research PDF](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)) and **The Functional Essence of Imperative Binary Search Trees (PLDI 2024)** ([Edinburgh PDF](https://homepages.inf.ed.ac.uk/slindley/papers/fiptree.pdf)) introduced compiler-checked **`fip`** (fully in-place, zero allocation/deallocation, constant stack space) and **`fbip`** / **`fip(n)`** (bounded allocation) annotations alongside **constructor `hole` contexts** (`v3.2.0` formalized the `hole` keyword). When inputs are uniquely owned, `fip` functions execute with **strictly zero heap allocations and constant stack**, matching imperative C performance on balanced binary search trees while preserving pure functional semantics.

### 2.3 Evidence-Translated Algebraic Effects & First-Order Laziness

Koka compiles typed algebraic effect handlers via **evidence translation** into C11, enabling exceptions, state, iterators, and cooperative concurrency (`std/async` in `v3.2.8`) without baking them into the runtime. In `v3.1.3` (July 2025), Koka added **lazy constructors** from _"First-Order Laziness"_ (ICFP'25 distinguished paper), letting strict Perceus code express lazy streams and memoized structures without adopting full call-by-need thunks ([Koka Book](https://koka-lang.github.io/koka/doc/book.html)).

## 3. Release Evolution (`v3.1.3` → `v3.2.8`, Jul 2025 – Sep 2026)

| Release                | Date            | Headline Compiler & Runtime Additions ([Koka Book](https://koka-lang.github.io/koka/doc/book.html))                                                                                                           |
| :--------------------- | :-------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v3.1.3`**           | Jul 3, 2025     | Applier syntax `.()` (`x.f.(42)`); **lazy constructors** (_First-Order Laziness_, ICFP'25 distinguished paper).                                                                                               |
| **`v3.2.0` / `3.2.2`** | Jul 17–22, 2025 | `hole` keyword for constructor contexts; `_` automatic eta-expansion; scoped unique implicit phantom parameters (replacing qualified types); aligned with two PLDI'25 distinguished papers on type inference. |
| **`v3.2.3`**           | Mar 17, 2026    | Improved implicits and static overloading (_Syntactic Implicits with Static Overloading_, accepted at **PLDI'26**).                                                                                           |
| **`v3.2.8`**           | Sep 17, 2026    | Initial **`std/async`** module; **`mimalloc v3.5.3`** allocator integration; conditional and relative imports; bug fixes.                                                                                     |

## 4. Direct Comparison: Koka Perceus vs. Roc Reference Counting & Reuse

Koka's Perceus algorithm has a direct, documented academic lineage into **Roc** ([Teeuwissen, _Reference Counting with Reuse in Roc_, Utrecht University, 2023](https://studenttheses.uu.nl/bitstream/handle/20.500.12932/44634/Reference_Counting_with_Reuse_in_Roc.pdf?sequence=1); [RC Review Dec 2026](https://github.com/HerringtonDarkholme/hd-lang/issues/2848)):

| Dimension                        | Koka (`v3.2.8`, Perceus + FP²)                                                                                                                                                                               | Roc (Counting Immutable Beans + Perceus Adaptations)                                                                                                                                                                                             |
| :------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ownership Calling Convention** | Passes parameters as **owned** by default so callees free values immediately ("garbage free" in acyclic settings).                                                                                           | Originated with Ullrich & de Moura's **Counting Immutable Beans** (borrow vs. owned parameter inference) to minimize RC ops on read-only traversals; Utrecht research extended Perceus & drop-guided reuse to Roc's join points and projections. |
| **In-Place Guarantee**           | Static `fip` / `fbip` / `fip(n)` compiler-checked annotations guarantee zero/bounded allocation when unshared.                                                                                               | Opportunistic in-place mutation (morphisms/reset-reuse) without surface-level `fip` type-checker proofs yet.                                                                                                                                     |
| **Allocator & Backend**          | C11 output linked with **`mimalloc v3.5.3`** (compare [`mimalloc v3.6.1–3.7.2`](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)). | Native LLVM / Dev backends + host-provided allocator via platform C ABI (see [LLVM 22–23 & Roc/Zig](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)).                                                                            |
| **Effect / IO Model**            | Algebraic effect types & handlers (`ev` translation + `std/async`).                                                                                                                                          | Platform/Host architecture (`Task`/hosted effects cleanly isolated outside pure application modules).                                                                                                                                            |
| **Production Readiness**         | Explicitly marked **research language** (lacking package manager & mature async ecosystem).                                                                                                                  | Active pre-1.0 language targeting real CLI/web/arcade platform hosts.                                                                                                                                                                            |

## 5. Failure Modes, Trade-Offs & Wasm/Cross-Platform Implications

1. **Cyclic References & Unbounded Destructor Cascades:** Perceus's "garbage-free" theorem applies strictly to **acyclic** graphs; reference cycles leak without a backup cycle collector or weak references, and dropping the last reference to a large nested structure can still trigger a latency spike unless teardown is budgeted ([RC Review Dec 2026](https://github.com/HerringtonDarkholme/hd-lang/issues/2848)).
2. **Reuse Requires Compatible Layouts:** Drop-reuse only fires when the dying constructor and newly allocated constructor share compatible size classes/layouts; mismatched layouts still fall back to allocator calls (making fast size-class allocators like `mimalloc` critical).
3. **Wasm & Stack Switching (`WasmFX`, Dec 2026):** Compiling Koka's multi-shot/resumable algebraic effect handlers to WebAssembly benefits heavily from native **WasmFX stack switching**; a December 5, 2026 evaluation paper (_"Evaluating Stack Switching in WebAssembly"_) benchmarks continuation-heavy workloads including Koka against Wasmtime ([WasmFX Dec 2026 Draft](https://homepages.inf.ed.ac.uk/slindley/papers/wasmfx-draft-dec2026.pdf)).
4. **Ecosystem & Tooling Gap:** Without a package manager or hardened cross-platform ABI suite, Koka itself is unsuitable as a production dependency for `id` or `Fleet`—its value is as a **compiler-design reference** alongside `MoonBit` and `Gleam` (see [MoonBit 0.8–1.0 RC](./moonbit-08-to-10-rc-2025-2026-wasm-gc-native-llvm-wit-bindgen-map-moon-prove-why3-sspl-boundary-vs-roc-rust-and-zig-2026.md) and [Gleam 1.16–1.19](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)).

## 6. Concrete Relevance to `developing-today/code` (`Roc`, `id`, `ROC Arcade`)

- **Roc Compiler & Platform Host Allocation:** Combining Roc's borrow-inference (for read-heavy traversals) with Perceus's drop-guided drop specialization and `mimalloc v3.7.2+` on native hosts directly reduces RC atomics and allocator churn in hot Roc loops (especially 60 Hz ROC Arcade game ticks).
- **Static Zero-Allocation Contracts (`fip` Inspiration):** Even without modifying Roc's type system, adopting Koka's `fip` discipline as a **testing/profiling invariant** (asserting zero host-allocator calls during steady-state per-frame update ticks) brings `fip`-style predictability to Roc platforms and Rust/Zig hosts (paired with [Cranelift 0.138](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md) and [abi-cafe C ABI verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)).

## 7. Related Catalog Entries

- [`mimalloc` v3.6.1–v3.7.2 (Oct–Nov 2026): MTE/PAC Tagging, Tiered `MI_SECURE`, `theap` Exit Fixes & WASI Footprint](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
- [LLVM 22–23: ClangIR, BOLT & Roc/Zig Compiler Milestones (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- [Cranelift 0.138: aegraph, ISLE, VeriISLE CI (OOPSLA'25) & Winch vs. LLVM for Rust, Roc & Wasmtime](./cranelift-0138-aegraph-isle-veriisle-ci-oopsla25-and-winch-vs-llvm-for-rust-roc-and-wasmtime-2026.md)
- [Gleam 1.16–1.19: Erlang Abstract Forms, TypeScript FFI & Wasm Compiler API (2026)](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)
- [MoonBit 0.8–1.0 RC (2025–2026): Wasm-GC, Native LLVM, `wit-bindgen`, `moon prove` & SSPL Boundary vs. Roc/Rust/Zig](./moonbit-08-to-10-rc-2025-2026-wasm-gc-native-llvm-wit-bindgen-map-moon-prove-why3-sspl-boundary-vs-roc-rust-and-zig-2026.md)
- [abi-cafe & libabigail `abidiff` Cross-Compiler C ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)

## 8. Primary Sources

- [The Koka Programming Language — Official Book & Release News (`v3.1.3`–`v3.2.8`, through Sep 17, 2026)](https://koka-lang.github.io/koka/doc/book.html)
- [Reinking, Xie, de Moura, & Leijen (PLDI 2021): _Perceus: Garbage Free Reference Counting with Reuse_ (Microsoft Research PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2020/11/perceus-tr-v1.pdf)
- [Lorenzen, Leijen, & Swierstra (ICFP 2023): _FP²: Fully in-Place Functional Programming_ (Microsoft Research PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)
- [Lorenzen, Leijen, Lindley, & Swierstra (PLDI 2024): _The Functional Essence of Imperative Binary Search Trees_ (PDF)](https://homepages.inf.ed.ac.uk/slindley/papers/fiptree.pdf)
- [J. Teeuwissen (Utrecht University, 2023): _Reference Counting with Reuse in Roc_ (PDF)](https://studenttheses.uu.nl/bitstream/handle/20.500.12932/44634/Reference_Counting_with_Reuse_in_Roc.pdf?sequence=1)
- [Lindley et al. (Dec 5, 2026 Draft): _Evaluating Stack Switching in WebAssembly_ (`WasmFX` PDF)](https://homepages.inf.ed.ac.uk/slindley/papers/wasmfx-draft-dec2026.pdf)
- [Reference-Counting Garbage Collection Review (Dec 6, 2026)](https://github.com/HerringtonDarkholme/hd-lang/issues/2848)
