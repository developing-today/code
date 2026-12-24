# Rust `std::hint::black_box`: Best-Effort Optimizer Barrier for Benchmarks

- **Track / Cells**: Track D (`D265`, `D266`, `D267`)
- **Batch**: `21513-b201` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Semantics and Microbenchmarking Role

`std::hint::black_box<T>(dummy: T) -> T` (re-exported from `core::hint::black_box`) is an identity function that hints to the compiler to be maximally pessimistic about what `black_box` could do with its input and return value:

- **Preventing constant folding on inputs**: Wrapping benchmark inputs (`let x = black_box(input);`) discourages the optimizer from propagating compile-time constants through the function under test.
- **Preventing dead-code elimination on outputs**: Passing a benchmark's computed result to `black_box(result)` discourages the optimizer from noticing that the return value is unused and eliding the computation altogether.
- **Passing references vs. values**: Passing a reference (`black_box(&slice)`) hints that the pointer (and reachable memory) is opaque without forcing a large by-value copy across the barrier.

## 2. Explicit Non-Guarantees and Limitations

- **Best-effort hint, not a semantic contract**: The Rust standard library explicitly specifies `black_box` as a **best-effort** optimization hint. Compiler backends, link-time optimization (LTO), or target-specific lowering may still optimize across or around it differently across toolchain versions.
- **Not for cryptographic hardening**: `black_box` MUST NOT be relied upon to enforce constant-time execution, prevent speculative side channels, or guarantee zeroization of sensitive buffers in memory (use dedicated volatile/assembly primitives or audited crates for those properties).
- **Overhead awareness**: Placing `black_box` inside an inner hot loop can force register spills or memory round-trips that distort the very microbenchmark being measured; prefer placing it at the boundary of the benchmarked iteration.

## 3. Primary Sources

- Rust Standard Library -- `std::hint::black_box`: https://doc.rust-lang.org/std/hint/fn.black_box.html
