# Research Supplement: Rust `std::vec::ExtractIf` (`Vec::extract_if`) -- Lazy Filtering & Backshift Semantics

- **Batch**: `21513-b174` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D229`-`D231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [`Vec::extract_if`](https://doc.rust-lang.org/std/vec/struct.Vec.html), [`std::vec::ExtractIf`](https://doc.rust-lang.org/std/vec/struct.ExtractIf.html), and the parallel collection `extract_if` contracts in [`HashMap`](https://doc.rust-lang.org/std/collections/hash_map/struct.HashMap.html) and [`HashSet`](https://doc.rust-lang.org/std/collections/struct.HashSet.html), detailing range-bounded lazy removal, in-place mutation, and partial-consumption `Drop` semantics.

## 2. Signature, Range Scoping & In-Place Mutation (`D229`)

- **Method signature**:
  `pub fn extract_if<F, R>(&mut self, range: R, filter: F) -> ExtractIf<'_, T, F, A>`
  where `F: FnMut(&mut T) -> bool` and `R: RangeBounds<usize>`.
- **Selective removal with yield**: Unlike `Vec::retain` (which drops removed items immediately) or `Vec::drain` (which unconditionally removes every item in `range`), `extract_if` evaluates `filter(&mut elem)` lazily on each element in `range`, removing and yielding owned `T` values only when the closure returns `true`.
- **In-place mutation**: Because the predicate receives `&mut T`, callers can mutate elements (for example, decrementing counters or updating timestamps) regardless of whether they choose to keep or extract the element.

## 3. Partial Consumption, Panic Safety & Bulk Backshifting (`D230`)

- **Early drop retains unvisited elements**: A critical distinction from `Drain`: if an `ExtractIf` iterator is dropped before exhaustion (for example, via `.take(n)`, `break`, or short-circuiting), all unvisited elements remain in the `Vec` -- `Drop` compacts already-created holes by backshifting the remaining tail in bulk without invoking the predicate on unvisited items.
- **Panic safety**: If `filter` returns `false` or panics on an element, that element remains in the collection and is not yielded, and `Drop` restores contiguous vector invariants so no uninitialized gaps are exposed.
- **Performance advantage over repeated `remove`**: Because `ExtractIf` shifts kept elements once in bulk rather than calling `Vec::remove(i)` inside a loop, worst-case time stays linear $O(n)$ instead of quadratic $O(n^2)$.

## 4. Choosing Between `extract_if`, `retain`, and `drain` (`D231`)

- **Use `extract_if`**: When you need owned removed items, want to inspect/mutate elements in a sub-range `R`, or plan to stop early after extracting a bounded batch (e.g., `vec.extract_if(.., pred).take(batch_size)`).
- **Use `retain` / `retain_mut`**: When you do not need the removed values and want to filter the entire `Vec` with a negated predicate.
- **Use `drain`**: When you want to unconditionally remove an entire contiguous `range` and guarantee that even unconsumed items in `range` are dropped when the iterator drops.

## 5. Actionable Engineering Takeaways

1. **Replace manual index-loop `Vec::remove` calls with `vec.extract_if(.., pred)`**: Eliminates $O(n^2)$ element shifting and off-by-one index bugs while yielding owned items.
2. **Do not ignore an `ExtractIf` return value expecting side effects**: Because iteration is lazy, dropping `extract_if` immediately does nothing; call `.for_each(drop)` if you only want range-scoped deletion without collecting.
3. **Use `.take(k)` on `extract_if` for bounded work-queue draining**: Safely extracts up to `k` matching tasks while leaving all remaining unvisited tasks untouched in the queue.

## 6. References

- [Rust Standard Library: `std::vec::Vec` (`extract_if`)](https://doc.rust-lang.org/std/vec/struct.Vec.html)
- [Rust Standard Library: `std::vec::ExtractIf`](https://doc.rust-lang.org/std/vec/struct.ExtractIf.html)
- [Rust Standard Library: `std::collections::HashMap` (`extract_if` contract)](https://doc.rust-lang.org/std/collections/hash_map/struct.HashMap.html)
