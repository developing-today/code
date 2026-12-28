# Research Supplement: Rust `std::slice::ChunksExact` -- Exact Chunking & `remainder()`

- **Batch**: `21513-b170` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D223`-`D225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Rust Standard Library Documentation: `std::slice::ChunksExact`](https://doc.rust-lang.org/std/slice/struct.ChunksExact.html) and [`primitive.slice::chunks_exact`](https://doc.rust-lang.org/core/primitive.slice.html) (stabilized in Rust 1.31.0), covering non-overlapping fixed-length slice iteration, trailing-element retrieval via `remainder()`, and iterator trait guarantees that enable bounds-check elision and vectorization.

## 2. Exact Chunking Semantics & `remainder()` (`D223`)

- **Fixed-length non-overlapping chunks**: Created via `slice.chunks_exact(chunk_size)`, `ChunksExact<'a, T>` yields non-overlapping sub-slices of _exactly_ `chunk_size` elements starting from the front of the slice.
- **Explicit tail handling via `remainder()`**: When `slice.len()` is not evenly divisible by `chunk_size`, the final `0..chunk_size` (at most `chunk_size - 1`) elements are omitted from iteration and exposed directly through `pub fn remainder(&self) -> &'a [T]`. Notably, `remainder()` may be called at any point -- before, during, or after iteration -- and always returns the same trailing slice.

## 3. Trait Implementations & Random-Access Properties (`D224`)

- **Rich standard iterator contracts**: `ChunksExact<'a, T>` implements `Clone`, `Debug`, `Iterator`, `DoubleEndedIterator`, `ExactSizeIterator`, `FusedIterator`, and `TrustedLen`, along with `O(1)` `nth()` and `nth_back()` indexing over full chunks.
- **Contrast with `chunks()`**: Whereas `slice.chunks(n)` may return a shorter final slice (requiring a length branch on every iteration or inside the loop body), `chunks_exact(n)` guarantees `chunk.len() == chunk_size` for every yielded item, letting LLVM elide repeated per-chunk length checks and unlock SIMD/unrolled inner loops for parsers, checksums, and binary codecs.

## 4. Handling Silent Tail Truncation (`D225`)

- **Forgetting `remainder()` silently drops trailing data**: Because `ChunksExact` never yields the trailing elements, iterating with `for chunk in data.chunks_exact(n)` without inspecting `iter.remainder()` will silently ignore up to `n - 1` tail elements.
- **Defensive pattern**: Bind the iterator to a local variable (`let mut chunks = data.chunks_exact(n);`), iterate via `for chunk in &mut chunks` (or `chunks.by_ref()`), and explicitly handle or assert `chunks.remainder().is_empty()` afterward.

## 5. Actionable Engineering Takeaways

1. **Prefer `chunks_exact(N)` over `chunks(N)` in hot loops**: Eliminates variable-length tail checks inside the inner loop while keeping tail handling explicit and clean.
2. **Always bind the iterator and process or assert `remainder()`**: Prevents silent data loss when input buffers are not multiples of the block size.
3. **Leverage `ExactSizeIterator` and `DoubleEndedIterator` for preallocation and reverse scans**: Exact chunk counts are known up front in `O(1)` without scanning the slice.

## 6. References

- [Rust Standard Library: `std::slice::ChunksExact`](https://doc.rust-lang.org/std/slice/struct.ChunksExact.html)
- [Rust Core Library: `primitive::slice`](https://doc.rust-lang.org/core/primitive.slice.html)
- **Fixed-length non-overlapping chunks**: Created via `slice.chunks_exact(chunk_size)`, `ChunksExact<'a, T>` yields non-overlapping sub-slices of _exactly_ `chunk_size` elements starting from the front of the slice.
