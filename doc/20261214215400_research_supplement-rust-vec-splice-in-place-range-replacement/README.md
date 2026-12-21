# Research Supplement: Rust `std::vec::Splice` (`Vec::splice`) -- In-Place Range Replacement & `Drop` Mechanics

- **Batch**: `21513-b176` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D232`-`D234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [`Vec::splice`](https://doc.rust-lang.org/std/vec/struct.Vec.html) (stabilized in Rust 1.21.0) and its matching [`VecDeque::splice`](https://doc.rust-lang.org/beta/std/collections/struct.VecDeque.html) contract, detailing deferred replacement insertion on `Drop`, unconditional range removal vs leaking hazards, and the three conditions under which `splice` avoids temporary buffer reallocation.

## 2. Signature & Deferred `Drop`-Driven Replacement (`D232`)

- **Method signature**:
  `pub fn splice<R, I>(&mut self, range: R, replace_with: I) -> Splice<'_, I::IntoIter, A>`
  where `R: RangeBounds<usize>` and `I: IntoIterator<Item = T>`.
- **Arbitrary replacement length**: `replace_with` does not need to yield the same number of elements as `range` -- `splice` handles shrinking, exact-size replacement, and growing in one operation while yielding the removed elements from `range`.
- **When `replace_with` is actually consumed**: Unlike eager slice copy helpers, the `replace_with` iterator is **only consumed when the returned `Splice` iterator is dropped**. While iterating over `Splice`, the caller only pulls removed elements out of `range`.

## 3. Unconditional Removal & Leaking Semantics (`D233`)

- **Removed even if unconsumed**: Dropping a `Splice` iterator without iterating over it (e.g., `vec.splice(1..3, replacement);`) still removes and drops every element in `range` and inserts all items from `replace_with` -- contrasting sharply with `Vec::extract_if`, which leaves unvisited items intact on drop.
- **Leaking hazard (`mem::forget`)**: If a `Splice` value goes out of scope without running its destructor (such as via `std::mem::forget`), it is unspecified how many elements are removed from the `Vec` (and elements may be leaked, though memory safety is preserved).

## 4. The Three Performance Optimality Conditions (`D234`)

`Vec::splice` performs optimal in-place tail shifting without allocating an auxiliary staging buffer when any of the following three conditions holds:

1. **The tail (elements in the `Vec` after `range`) is empty** -- replacement simply appends at the end.
2. **`replace_with` yields fewer or equal elements than `range`'s length** -- the replacement fits inside the vacated slot and the tail shifts left once.
3. **The lower bound of `replace_with.size_hint()` is exact** -- `splice` can reserve capacity and shift the tail to its exact final offset once before writing replacement items in place.

When the tail is non-empty and `replace_with` grows beyond both `range.len()` and `size_hint().0`, `splice` must collect overflow items or perform extra tail movement on `Drop`.

## 5. Actionable Engineering Takeaways

1. **Prefer `vec.splice(range, iter)` with exact-size iterators (`ExactSizeIterator` / slices / `Vec::into_iter`)**: Satisfies the `size_hint()` optimality rule so the tail moves at most once without temporary allocations.
2. **Do not rely on `replace_with` side effects happening before `Splice` drops**: Because `replace_with` is consumed in `Drop`, exhaust or drop the `Splice` handle before expecting replacement side effects to have executed.
3. **Use `vec.splice(range, iter)` as a concise in-place edit when you don't need removed items**: Simply dropping the return value still performs the full replacement cleanly.

## 6. References

- [Rust Standard Library: `std::vec::Vec` (`splice`)](https://doc.rust-lang.org/std/vec/struct.Vec.html)
- [Rust Standard Library: `std::collections::VecDeque` (`splice` optimality & leaking contract)](https://doc.rust-lang.org/beta/std/collections/struct.VecDeque.html)
