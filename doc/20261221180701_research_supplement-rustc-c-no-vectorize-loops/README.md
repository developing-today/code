# Research Supplement: `rustc` Codegen Options -- `-C no-vectorize-loops` and `-C no-vectorize-slp`

- **Batch**: `21513-b502` (`code-producer-seat`, Track I `I664-I666`)
- **Primary Sources**:
  - _The `rustc` Book -- Codegen Options (`no-vectorize-loops`, `no-vectorize-slp`)_ ([doc.rust-lang.org](https://doc.rust-lang.org/rustc/codegen-options/index.html)).
  - `rustc(1)` Manual Page ([Ubuntu Manpages](https://manpages.ubuntu.com/manpages/resolute/man1/rustc.1.html)).

## 1. Purpose and Distinction

At higher optimization levels (`-C opt-level=2`, `3`), LLVM automatically runs two distinct SIMD vectorization passes:

- **Loop Vectorizer (`LoopVectorize`)**: Combines multiple iterations of an inner loop into parallel SIMD vector instructions (e.g., SSE/AVX/NEON) while inserting runtime alias checks and scalar epilogues when trip counts are unknown.
- **Superword-Level Parallelism Vectorizer (`SLPVectorizer`)**: Combines independent isomorphic scalar operations within a single basic block (straight-line code, unrolled loops, or struct field arithmetic) into SIMD vector operations.

`rustc` exposes two independent boolean codegen flags to suppress these passes regardless of optimization level:

- `-C no-vectorize-loops`: Disables the LLVM loop vectorization pass.
- `-C no-vectorize-slp`: Disables the LLVM SLP vectorization pass.

## 2. Usage

Pass directly to `rustc` or via `RUSTFLAGS`:

```bash
RUSTFLAGS="-C no-vectorize-loops" cargo build --release
RUSTFLAGS="-C no-vectorize-loops -C no-vectorize-slp" cargo build --release
```

Note that disabling auto-vectorization does **not** disable explicit SIMD intrinsics (`core::arch::*`) or portable SIMD types; it only suppresses LLVM's automatic scalar-to-vector transformation passes.

## 3. Practical Engineering Use Cases

1. **Performance regression bisection**: When an `-O2`/`-O3` microbenchmark slows down unexpectedly (e.g., due to short-trip-count loop epilogue overhead, misaligned memory accesses, or AVX-512 frequency throttling), toggling `-C no-vectorize-loops` and `-C no-vectorize-slp` independently isolates whether LoopVectorize or SLPVectorizer caused the regression.
2. **Code size and compile-time reduction**: Loop vectorization often duplicates loop bodies (vector body + scalar remainder + pointer-overlap fallback), inflating `.text` size and LLVM optimization time; disabling it can shrink binaries on size-constrained targets when `-C opt-level=s/z` is insufficient or undesirable.
3. **LLVM miscompilation triage**: When investigating suspected backend codegen bugs, bisecting with `-C no-vectorize-loops` / `-C no-vectorize-slp` narrows down whether the bug originates in vectorization lowering.
4. **Kernel / bare-metal environments**: Combined with target features that restrict floating-point/SIMD register usage (`-C target-feature=-sse,-sse2`), disabling auto-vectorization avoids unintended SIMD register spills in interrupt handlers or `no_std` kernels.

## 4. References

1. _The `rustc` Book -- Codegen Options_: https://doc.rust-lang.org/rustc/codegen-options/index.html
2. _`rustc(1)` Manual Page_: https://manpages.ubuntu.com/manpages/resolute/man1/rustc.1.html
