# Research Supplement: Rust `slice::as_chunks` & `slice::as_rchunks` -- Zero-Copy Const Framing

- **Batch**: `21513-b183` (`code-producer-seat`)
- **Track / Cells**: Track D (`D241`-`D243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [primitive `slice`](https://doc.rust-lang.org/std/primitive.slice.html) and the `core::slice` implementation ([`core/slice/mod.rs`](https://doc.rust-lang.org/src/core/slice/mod.rs.html), [GitHub `library/core/src/slice/mod.rs`](https://github.com/rust-lang/rust/blob/master/library/core/src/slice/mod.rs)), covering `slice::as_chunks` and `slice::as_rchunks` stabilized under `slice_as_chunks` in Rust 1.88.0.

## 2. Signatures & Zero-Copy Layout (`D241`)

- **Forward framing (`as_chunks`)**: Splits a slice `&[T]` from the start into a tuple `(&[[T; N]], &[T])`, returning a contiguous slice of fixed-size arrays `[T; N]` plus the trailing remainder slice of length `< N`.
- **Reverse framing (`as_rchunks`)**: Splits from the end into `(&[T], &[[T; N]])`, returning the leading remainder slice of length `< N` first and the aligned trailing `&[[T; N]]` array chunks second.
- **Zero-copy & `const` evaluation**: Because `[T; N]` has identical alignment and contiguous layout to `N` elements of `T`, both methods perform pointer/length arithmetic with zero allocation and are `const`-stable (`#[rustc_const_stable]`).

## 3. Why `as_chunks` Beats `chunks_exact` for Constant Sizes (`D242`)

- **Compile-time element length**: `slice::chunks_exact(n)` yields dynamically sized `&[T]` slices, forcing downstream code to either index with bounds checks or call `try_into()` per chunk. `as_chunks::<N>()` yields `&[[T; N]]`, eliminating inner-loop bounds checks and enabling direct array destructuring (`for &[a, b, c, d] in chunks`) and SIMD/vectorization.
- **Mutable counterparts**: `as_chunks_mut::<N>()` and `as_rchunks_mut::<N>()` provide the same zero-copy split for `&mut [T]`, enabling in-place block transforms (checksums, byte swaps, pixel rows) without unsafe pointer casting.

## 4. Panic & Remainder Invariants (`D243`)

- **Non-zero `const N` assertion**: Passing `N == 0` panics (`assert!(N != 0)`), matching `chunks_exact(0)` behavior.
- **Exact-multiple validation**: Callers requiring an exact multiple of `N` bytes or elements can destructure `let (chunks, []) = data.as_chunks::<N>() else { return Err(...); };` in a single branch with no extra modulo check.

## 5. Actionable Engineering Takeaways

1. **Replace `chunks_exact(K)` + `try_into()` with `as_chunks::<K>()` on Rust >= 1.88**: Removes fallible per-chunk conversions and exposes fixed-width array types directly to LLVM auto-vectorization.
2. **Pattern-match `remainder.is_empty()` or `(chunks, [])` for strict protocol parsers**: Guarantees trailing garbage bytes are never silently ignored when decoding fixed-stride binary frames.
3. **Use `as_rchunks::<N>()` for right-aligned grouping**: Ideal for base-conversion, big-endian limb parsing, or formatting digit groups from the least-significant end.

## 6. References

- [Rust Standard Library Documentation: primitive `slice`](https://doc.rust-lang.org/std/primitive.slice.html)
- [Rust `core/slice/mod.rs` Source Documentation](https://doc.rust-lang.org/src/core/slice/mod.rs.html)
- [GitHub `rust-lang/rust`: `library/core/src/slice/mod.rs`](https://github.com/rust-lang/rust/blob/master/library/core/src/slice/mod.rs)
