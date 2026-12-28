# Research Supplement: Rust `slice::chunk_by` (`std::slice::ChunkBy`) -- Zero-Allocation Predicate Runs

- **Batch**: `21513-b179` (`code-producer-seat`)
- **Track / Cells**: Track D (`D235`-`D237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official Rust standard library documentation for [`slice::chunk_by`](https://doc.rust-lang.org/std/primitive.slice.html), [`std::slice::ChunkBy`](https://doc.rust-lang.org/std/slice/struct.ChunkBy.html), and [`core/src/slice/mod.rs`](https://github.com/rust-lang/rust/blob/master/library/core/src/slice/mod.rs), detailing binary adjacency-predicate chunking, `DoubleEndedIterator` traversal, and how standard-library `slice::chunk_by` differs from `itertools::Itertools::chunk_by`.

## 2. Binary Adjacency Predicate Semantics (`D235`)

- **Method signatures**:
  - `pub fn chunk_by<F>(&self, pred: F) -> ChunkBy<'_, T, F> where F: FnMut(&T, &T) -> bool`
  - `pub fn chunk_by_mut<F>(&mut self, pred: F) -> ChunkByMut<'_, T, F> where F: FnMut(&T, &T) -> bool`
- **Run-splitting rule**: `chunk_by` yields non-overlapping sub-slices by evaluating `pred(a, b)` on consecutive elements and starting a new chunk wherever `pred` returns `false`.
  - Monotonic runs: `[1, 1, 2, 3, 2, 3, 2, 3, 4].chunk_by(|a, b| a <= b)` yields `&[1, 1, 2, 3]`, `&[2, 3]`, and `&[2, 3, 4]`.
  - Equality grouping: `slice.chunk_by(|a, b| a == b)` groups consecutive equal elements in sorted or run-length-encoded data with zero heap allocation.

## 3. Iterator Capabilities & Contrast with `itertools` (`D236`)

- **Double-ended traversal**: `std::slice::ChunkBy` implements `DoubleEndedIterator`, allowing callers to peel predicate-delimited runs from either the front (`next`) or back (`next_back`) of a slice.
- **Standard library vs `itertools::chunk_by`**: `itertools` takes a unary key extractor `F: FnMut(&Self::Item) -> K` (`K: PartialEq`) over arbitrary iterators and must buffer or coordinate group lifetimes, whereas `std::slice::chunk_by` operates directly on contiguous `&[T]` / `&mut [T]` slices with a binary adjacency predicate `(&T, &T) -> bool` and returns plain borrowed sub-slices.

## 4. Operational & Correctness Guardrails (`D237`)

- **Only groups _adjacent_ elements**: Like `uniq`, `chunk_by(|a, b| a == b)` groups consecutive runs; sort the slice first if global grouping by key is required.
- **Avoid asymmetric predicates with `next_back`**: When consuming a `ChunkBy` iterator from the back via `DoubleEndedIterator`, ensure the predicate's boundary condition matches the intended left-to-right element ordering `(a, b)`.

## 5. Actionable Engineering Takeaways

1. **Use `slice::chunk_by` / `chunk_by_mut` for zero-allocation run-length grouping and in-place batch mutations**: Replaces manual index-tracking loops over sorted slices.
2. **Sort before calling `chunk_by(|a, b| a.key == b.key)` when global equivalence classes are needed**: Prevents split groups when identical keys are non-adjacent.
3. **Prefer `std::slice::chunk_by` over `itertools::chunk_by` whenever data is already a slice**: Eliminates external crate overhead and yields direct `&[T]` / `&mut [T]` views.

## 6. References

- [Rust Documentation: `primitive::slice` (`chunk_by` / `chunk_by_mut`)](https://doc.rust-lang.org/std/primitive.slice.html)
- [Rust Documentation: `std::slice::ChunkBy`](https://doc.rust-lang.org/std/slice/struct.ChunkBy.html)
- [Rust Standard Library Source: `library/core/src/slice/mod.rs`](https://github.com/rust-lang/rust/blob/master/library/core/src/slice/mod.rs)
- **Only groups _adjacent_ elements**: Like `uniq`, `chunk_by(|a, b| a == b)` groups consecutive runs; sort the slice first if global grouping by key is required.
