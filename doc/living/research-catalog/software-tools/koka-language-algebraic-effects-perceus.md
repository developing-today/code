# Koka Language — Algebraic Effect Handlers, Perceus Reuse & C Backend

- **Slug**: `koka-language-algebraic-effects-perceus`
- **Category**: `software-tools`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Perceus Reference Counting, FBIP & Roc's Memory Model](../topics-concepts/perceus-reference-counting-fbip-roc-memory.md)
  - [Roc Programming Language & Platform Architecture](./roc.md)

## 1. Executive Summary

**Koka** (developed by Daan Leijen and collaborators at Microsoft Research; latest release **`v3.2.9`**, Sep 17, 2026) is a strongly typed functional research language uniting **row-polymorphic algebraic effect handlers**, **generalized evidence-passing compilation**, **Perceus reference counting**, and **FP² (`fip`/`fbip`)** static in-place reuse verification—compiling directly to standard C without a garbage collector or heavy runtime system ([Koka GitHub](https://github.com/koka-lang/koka), [Koka Homepage](https://koka-lang.github.io/), [FP² Paper — ICFP '23](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)). While Microsoft Research explicitly notes that Koka v3 is a **research language not yet ready for production use**, its compiler architecture serves as the premier design lab for functional systems languages—especially **Roc** (`developing-today/code`'s target functional language).

## 2. History & Evolution

1. **Row-Typed Algebraic Effects (`POPL '17`)**: Daan Leijen formalized type-directed compilation of row-polymorphic algebraic effects, tracking exact side effects (`exn`, `div`, `io`, custom effects) directly in function types ([Koka GitHub](https://github.com/koka-lang/koka)).
2. **Perceus Reference Counting (`PLDI '21` Distinguished Paper) & Generalized Evidence Passing (`ICFP '21`)**: Perceus introduced precise, garbage-free reference counting with reuse analysis (turning functional tree/ADT updates into in-place mutations when refcount == 1), while Generalized Evidence Passing enabled compiling effect handlers directly to fast C ([Koka Homepage](https://koka-lang.github.io/), [Generalized Evidence Passing — ICFP '21](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf)).
3. **FP² `fip`/`fbip` (`v2.4.2`, Jul 2023) → Koka `v3.2.9` (Sep 2026)**: Added static `fip` (fully in-place) and `fbip` (functional but in-place) annotations verified by the compiler, plus GCC/Clang/Linux `perf` profiling (`--fprofile`) and ongoing `v3` compiler optimizations (borrowing analysis, inline specialization, join-point sharing) ([Koka GitHub](https://github.com/koka-lang/koka)).

## 3. Architecture & Compilation Mechanics

### 3.1 Generalized Evidence Passing to Standard C

Naive algebraic effect implementations walk the call stack on every `perform` operation and capture expensive delimited continuations. Koka's **Evidence Passing Semantics (EPS)** eliminates stack walking by passing a canonical **evidence vector** of active handler prompts down to each effectful function ([Generalized Evidence Passing — ICFP '21](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf)):

- **Localized `perform`**: Looking up a handler is an `O(1)` index into the evidence vector rather than a dynamic stack search.
- **Tail-Resumptive Fast Path**: Most practical effects (reader, state, logging, deterministic RNG, mocks) are **tail-resumptive** (the handler clause invokes its resumption `k` in tail position). Koka evaluates tail-resumptive clauses **in-place** under an `under l` frame without allocating or capturing a continuation at all—compiling to near-direct C function calls ([Generalized Evidence Passing — ICFP '21](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf)).
- **Zero-GC C Emission**: Combined with Perceus drop/dup insertion, Koka emits portable C with canonical evidence vectors, short-cut resumptions, bind-inlining, and join-point sharing.

### 3.2 Perceus Reuse & `fip`/`fbip` Static Verification

Perceus inserts drop operations as soon as a value's last use finishes and pairs a `drop` with a same-sized constructor allocation (`reuse`). When a value is uniquely owned at runtime (refcount `1`), the allocation reuses the exact memory slot in place with zero heap traffic—allowing functional red-black tree updates (`rbtree`) to match C++ speeds in Koka's benchmarks ([Koka Homepage](https://koka-lang.github.io/)). The `fip(n)` / `fbip` keywords let authors statically prove that a function allocates at most `n` (or zero) heap cells along every path ([FP² Paper](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)).

### 3.3 Koka Algebraic Effects vs. Roc Platform-Managed Effects

| Dimension                              | Koka (`v3.2.9` Algebraic Effects)                                                                                   | Roc (Platform / Host + Pure App)                                                                                                  |
| :------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------- |
| **Effect Boundary**                    | First-class user-definable effect rows & composable handlers anywhere in application code                           | Strict split: pure Roc application code communicates with an external Rust/C **platform host** via typed `Task` / host primitives |
| **Control-Flow Power**                 | Supports arbitrary non-linear/multi-shot resumptions (backtracking, coroutines, probabilistic search)               | Deterministic, single-shot host-managed execution (simpler mental model for games & services)                                     |
| **Memory Model**                       | Perceus RC + `fip`/`fbip` static reuse analysis                                                                     | Reference counting + in-place mutation optimization (inspired by Perceus/FBIP, without user-facing `fip` annotations)             |
| **Deterministic Simulation / Testing** | Swap any effect handler (`clock`, `rng`, `net`) inline in pure tests                                                | Swap the platform host (e.g., headless deterministic CI host vs. native/Wasm host)                                                |
| **Production Readiness**               | Research language (`v3.2.9`); lacks package manager, mature parallel work-stealing runtime, and native Wasm backend | Active systems/app ecosystem with Rust host interop, Wasm, and native targets                                                     |

## 4. Trade-Offs, Failure Modes & Cross-Platform Implications

- **Imperative Array / Vector Gap**: Upstream candidly notes that while Koka excels on algebraic datatypes (trees, ASTs), it **lags on imperative array algorithms** because faster in-place vector reference counting, local mutable references, and mutable constructor fields (needed for optimal B-trees) are still open compiler work ([Koka GitHub](https://github.com/koka-lang/koka)).
- **Local State Under Multi-Shot Resumptions**: Compiling local state directly to unboxed C stack variables without heap allocation is notoriously subtle when a handler may resume a continuation multiple times ([Koka GitHub](https://github.com/koka-lang/koka)).
- **Code Bloat & Build Ergonomics**: Effectful Koka code can generate many C join-points; the compiler currently re-analyzes module dependencies without parallel build orchestration, and lacks a package manager.
- **Wasm & Android Status**: Compiling Koka to WebAssembly via Emscripten on the C backend remains an open roadmap item rather than a turnkey target; Android deployment similarly requires custom C cross-compilation.

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - Koka `v3.2.9` (Sep 17, 2026) is explicitly labeled a research language not yet ready for production use; Perceus + evidence passing compiles to C without a GC; known gaps include array/mutable-ref performance, local state under multi-shot resumptions, basic parallel task support, Emscripten Wasm compilation, package management, and `--fprofile` support for GCC/Clang/`perf` ([Koka GitHub](https://github.com/koka-lang/koka)).
  - Evidence Passing Semantics (canonical evidence vectors, in-place tail-resumptive evaluation under `under l`, bind-inlining, join-point sharing) is verified from [Generalized Evidence Passing — ICFP '21](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf).
  - Perceus (`PLDI '21` Distinguished Paper) and `fip`/`fbip` (`v2.4.2`, `ICFP '23`) are verified from [Koka Homepage](https://koka-lang.github.io/) and [FP² Paper](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf).
- **Vendor / Author Claims**:
  - The Koka homepage notes that improved TRMC and Perceus reuse in `v2.3.1+` made the `rbtree` benchmark "as fast as C++" ([Koka Homepage](https://koka-lang.github.io/)).
- **Speculation / Open Benchmarks**:
  - Head-to-head tree/graph transformation benchmarks comparing Koka `v3.2.9` (C backend) vs. Roc vs. Rust on identical `developing-today/code` workloads have not yet been executed in-repo.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **Roc & ROC Arcade (`#28437`)**: Keep **Roc** (not Koka) as the production functional language because Roc's platform/host boundary avoids Koka's multi-shot resumption complexity and ships native/Wasm targets today—while borrowing Koka's **FBIP / `fip(0)` discipline** (structuring pure Roc game-loop `Model` updates so uniquely owned records/lists mutate in place with zero per-frame allocations).
- **`id`, `Launchpad`, `Super` & `Fleet`**: Koka's tail-resumptive handler testing pattern validates how `id` and `Launchpad` should inject deterministic clocks, PRNGs, and storage fakes via thin Rust traits / Roc host interfaces rather than heavyweight mock frameworks.

## 7. Primary Citations & Links

- [GitHub — `koka-lang/koka` (`v3.2.9`, Roadmap & Architecture)](https://github.com/koka-lang/koka)
- [The Koka Programming Language Homepage](https://koka-lang.github.io/)
- [Generalized Evidence Passing for Effect Handlers — Xie & Leijen (ICFP '21 PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2021/08/genev-icfp21.pdf)
- [FP²: Fully in-Place Functional Programming — Lorenzen, Leijen & Swierstra (ICFP '23 PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2023/05/fbip.pdf)
