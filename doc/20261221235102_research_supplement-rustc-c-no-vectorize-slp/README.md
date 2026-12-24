# Research Supplement: `rustc -C no-vectorize-slp` Codegen Option

- **Primary source**: The `rustc` Book, Chapter "Codegen Options" -- `no-vectorize-slp`.
- **Canonical URL**: `https://doc.rust-lang.org/rustc/codegen-options/index.html#no-vectorize-slp`
- **Track / Batch**: Track I (`I679-I681`) / `21513-b513`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. What SLP Vectorization Does

LLVM's **Superword-Level Parallelism (SLP) vectorizer** combines independent, isomorphic scalar operations _within straight-line basic blocks_ (not loops) into SIMD vector instructions -- for example, packing four consecutive `f32` additions on struct fields (`a.x + b.x`, `a.y + b.y`, `a.z + b.z`, `a.w + b.w`) or unrolled scalar expressions into a single 128-bit `addps` / `fadd.4s` instruction.

Passing `-C no-vectorize-slp` disables LLVM's SLP vectorization pass while leaving **loop vectorization** (controlled independently by `-C no-vectorize-loops`) and explicit portable/arch SIMD intrinsics (`core::arch::*`) untouched.

## 2. Contrast with `-C no-vectorize-loops`

| Codegen Flag            | Disabled LLVM Pass  | Scope of Effect                                                                                               |
| ----------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------- |
| `-C no-vectorize-slp`   | `SLPVectorizerPass` | Straight-line scalar bundles (unrolled arithmetic, struct/array element ops, reductions inside basic blocks). |
| `-C no-vectorize-loops` | `LoopVectorizePass` | Counted loops operating across consecutive iterations.                                                        |

Neither flag disables explicit `std::arch` / `core::arch` intrinsics or target-ABI vector register usage for passing/returning SIMD types.

## 3. When `-C no-vectorize-slp` Is Useful

1. **Diagnosing codegen regressions and LLVM bugs**: When a microbenchmark regresses after a Rust/LLVM upgrade -- or when an LLVM SLP cost-model misestimate inserts expensive shuffle/extract sequences (`pinsrd`/`pextrd`) that are slower than scalar ALU ops -- toggling `-C no-vectorize-slp` isolates SLP in one build.
2. **Reducing compile times on auto-generated straight-line code**: Large generated state machines, parser tables, or unrolled crypto/math functions can trigger quadratic-feeling SLP tree searches; disabling SLP can measurably cut LLVM backend time during investigation.
3. **Deterministic scalar-only / constrained-FPU targets**: Embedded or kernel environments that restrict vector register usage (often paired with `-C target-feature=-sse,-avx` or `-C no-vectorize-loops`) use `-C no-vectorize-slp` to ensure no unexpected straight-line vectorization is emitted.

## 4. Operational Caveats

- **Crate-wide hammer**: `-C no-vectorize-slp` applies to the entire crate (or workspace via `RUSTFLAGS`), which can hurt genuine straight-line SIMD wins in geometry, audio, or color-space math. Prefer using it as a diagnostic bisection lever or scoping it to specific crates via Cargo per-package profile overrides rather than globally disabling it in release builds.
