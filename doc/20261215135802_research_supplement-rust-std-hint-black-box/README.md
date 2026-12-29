# Rust `std::hint::black_box`: Best-Effort Optimization Barrier, Input/Output Placement, and Non-Cryptographic Limits

- **Batch**: `21513-b208` (Track D, items `D274`-`D276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Rust Standard Library -- `std::hint::black_box`](https://doc.rust-lang.org/beta/std/hint/fn.black_box.html)
  - [Rust RFC 2360 -- `bench_black_box`](https://rust-lang.github.io/rfcs/2360-bench-black-box.html)

## 1. Signature, Stabilization, and Semantics (`D274`)

`pub const fn black_box<T>(dummy: T) -> T` (stabilized in Rust `1.66.0`; `const fn` in Rust `1.86.0`) is an identity function that hints to the compiler to be maximally pessimistic about what `black_box` could read, write, or return.

- **Two core effects**:
  1. Prevents the optimizer from assuming properties about the value **returned** by `black_box`.
  2. Forces the value **passed** to `black_box` to be computed and materialized, even when the return value is discarded.
- **Constant evaluation**: During compile-time `const` evaluation, `black_box` is treated strictly as a no-op.
- **Large-value caveat**: Passing large structs by value can force an unwanted stack copy or `memcpy` in hot benchmark loops; passing `&T` or `&mut T` avoids distorting measurement overhead.

## 2. Input vs. Output Wrapping in Microbenchmarks (`D275`)

`black_box` blocks optimizations **across** its boundary, not **inside** the argument expression evaluated prior to calling it:

- `black_box(5 * 10)` lowers conceptually to `let _0 = 5 * 10; black_box(_0);` -- the compiler can still constant-fold `5 * 10` into `50` before the barrier.
- Wrapping **both** inputs and outputs -- for example, `black_box(contains(black_box(&haystack), black_box(needle)))` or `black_box(black_box(5) * black_box(10))` -- prevents both constant-propagation/loop-invariant hoisting of inputs and dead-code elimination of pure return values.

## 3. Best-Effort Guarantee and Non-Cryptographic Boundary (`D276`)

- **Advisory only**: `black_box` is a best-effort compiler hint whose effectiveness depends on target architecture and codegen backend; programs must never rely on `black_box` for functional correctness or memory ordering.
- **Not for constant-time cryptography**: The Rust standard library explicitly documents that `black_box` cannot provide constant-time execution guarantees (and neither Rust nor LLVM currently exposes a language-level mechanism sufficient for constant-time cryptographic side-channel resistance).
- **Assembly inspection**: For sensitive microbenchmarks, inspect emitted assembly (`RUSTFLAGS="--emit=asm"`) to confirm the intended computation was neither hoisted nor dead-code eliminated.

## 4. Benchmark Authoring Checklist

- Wrap both benchmark inputs and return values with `std::hint::black_box`, passing large buffers by reference (`&T` / `&mut T`).
- Never substitute `black_box` for atomic fences, volatile I/O, or side-channel-hardened cryptographic primitives.
