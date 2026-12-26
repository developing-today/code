# Research Supplement: Rust `std::hint` -- `black_box`, `unreachable_unchecked` & `assert_unchecked`

- **Batch**: `21513-b91` (`code-producer-seat`)
- **Track / Cells**: Track D (`D118`-`D120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library `std::hint` module from [std::hint -- Rust Documentation](https://doc.rust-lang.org/std/hint/index.html), [std::hint::unreachable_unchecked](https://doc.rust-lang.org/std/hint/fn.unreachable_unchecked.html), and [std::hint::assert_unchecked](https://doc.rust-lang.org/std/hint/fn.assert_unchecked.html). It distinguishes safe optimizer/CPU hints from `unsafe` soundness promises that can trigger retroactive undefined behavior (UB) in LLVM.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Safe Optimizer & Hardware Hints

`std::hint` exposes safe functions that guide code generation or CPU execution without introducing UB if a heuristic is wrong:

- **`black_box(dummy: T) -> T`**: Identity function acting as a maximally pessimistic optimizer barrier for microbenchmarks so LLVM does not constant-fold inputs or dead-code-eliminate outputs. Crucially, `black_box` is a **best-effort optimization hint**, **NOT** a cryptographic constant-time barrier or side-channel defense.
- **`spin_loop()`**: Signals the processor that the thread is inside a busy-wait spin loop (e.g., emitting `PAUSE` on x86 or `YIELD` on ARM) to reduce power draw and pipeline contention.
- **`cold_path()`**: Marks a branch as unlikely to be executed, guiding layout and inlining decisions away from the hot path.
- **`select_unpredictable(condition: bool, true_val: T, false_val: T) -> T`**: Advises the compiler to favor branchless selection (such as `CMOV`) when branch outcomes are unpredictable and misprediction penalties dominate.

### 2.2 `unsafe` Soundness Promises (`unreachable_unchecked` & `assert_unchecked`)

Unlike safe hints, unchecked invariants make hard mathematical promises to the compiler:

- **`unsafe fn unreachable_unchecked() -> !`** (stabilized in Rust 1.27; `const` since 1.57): Asserts that control flow can never reach this point. Reaching it is immediate **Undefined Behavior**.
- **`unsafe fn assert_unchecked(cond: bool)`** (stabilized in Rust 1.81; `const` since 1.81): Asserts that `cond` is guaranteed `true` at runtime; calling `assert_unchecked(false)` is immediate **Undefined Behavior**.

### 2.3 Retroactive ("Time-Travel") UB

Because LLVM assumes UB never occurs along any valid execution path, violating `unreachable_unchecked()` or `assert_unchecked(false)` does not merely misbehave _after_ the call -- the optimizer can propagate the assumption **backward** across control flow and delete earlier bounds checks, null checks, or branches that would have led to the UB site. Prefer safe `unreachable!()` or `debug_assert!()` unless profiling proves a measurable bottleneck and the invariant is formally proven.

## 3. Engineering Guardrails

| Hazard                                            | Root Cause                                                                                           | Guardrail                                                                                                |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Silent memory corruption or deleted safety checks | Violated `unreachable_unchecked()` or `assert_unchecked(false)` enables LLVM backward UB propagation | Default to `unreachable!()` / `assert!()`; gate `unsafe` hints behind benchmarks and `// SAFETY:` proofs |
| Timing side channels in cryptographic code        | Treating `std::hint::black_box` as a constant-time guarantee                                         | Use dedicated constant-time primitives (e.g., `subtle`) rather than `black_box` for cryptographic code   |
| Microbenchmark measuring zero work                | Compiler folds constants or eliminates unused results                                                | Pass inputs through `black_box` and pass outputs to `black_box` (or return them to the harness)          |
| Branch misprediction stalls in tight loops        | Unpredictable data-dependent `if`/`else` compiled as conditional jumps                               | Evaluate `select_unpredictable` with hardware counter benchmarks rather than hand-rolled bit hacks       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Module std::hint -- Rust Standard Library](https://doc.rust-lang.org/std/hint/index.html)
- [Function std::hint::unreachable_unchecked -- Rust Standard Library](https://doc.rust-lang.org/std/hint/fn.unreachable_unchecked.html)
- [Function std::hint::assert_unchecked -- Rust Standard Library](https://doc.rust-lang.org/std/hint/fn.assert_unchecked.html)
  Because LLVM assumes UB never occurs along any valid execution path, violating `unreachable_unchecked()` or `assert_unchecked(false)` does not merely misbehave _after_ the call -- the optimizer can propagate the assumption **backward** across control flow and delete earlier bounds checks, null checks, or branches that would have led to the UB site. Prefer safe `unreachable!()` or `debug_assert!()` unless profiling proves a measurable bottleneck and the invariant is formally proven.
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Timing side channels in cryptographic code | Treating `std::hint::black_box` as a constant-time guarantee | Use dedicated constant-time primitives (e.g., `subtle`) rather than `black_box` for cryptographic code |
  | Microbenchmark measuring zero work | Compiler folds constants or eliminates unused results | Pass inputs through `black_box` and pass outputs to `black_box` (or return them to the harness) |
  | Branch misprediction stalls in tight loops | Unpredictable data-dependent `if`/`else` compiled as conditional jumps | Evaluate `select_unpredictable` with hardware counter benchmarks rather than hand-rolled bit hacks |
