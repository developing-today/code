# Research Supplement: Rust `std::collections::BinaryHeap` -- Max-Heap Invariants, `PeekMut` & `Reverse<T>`

- **Batch**: `21513-b107` (`code-producer-seat`)
- **Track / Cells**: Track D (`D139`-`D141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the structural invariants, mutable-peek RAII behavior, and safety preconditions of `std::collections::BinaryHeap` from the [Rust Standard Library Documentation: `std::collections::binary_heap::BinaryHeap`](https://doc.rust-lang.org/std/collections/binary_heap/struct.BinaryHeap.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Max-Heap Storage Invariant

`BinaryHeap<T>` is a priority queue implemented over a contiguous `Vec<T>` maintaining the **max-heap invariant**:

- For every element index `0 < i < vec.len()`, `vec[(i - 1) / 2] >= vec[i]` according to `T: Ord`.
- **Min-Heap Idiom**: Because `BinaryHeap` is a max-heap by default, min-heap priority queues wrap elements in `std::cmp::Reverse<T>` (or implement a custom reversed `Ord`), avoiding negation hacks that overflow on signed integer minimums.
- **Zero-Capacity Allocation**: Calling `BinaryHeap::with_capacity(0)` (or `with_capacity_in(0, alloc)`) does not allocate heap memory.

### 2.2 `PeekMut` RAII Guard & Leak Safety

- **`peek_mut(&mut self) -> Option<PeekMut<'_, T>>`**: Returns a smart-pointer guard providing mutable access to the greatest element in the heap.
- **Deferred Sift-Down**: Modifying the top element through `PeekMut` avoids the extra `pop()` + `push()` sift-up/sift-down cycle; when `PeekMut` is dropped, it restores the max-heap invariant in place.
- **Leak Guarantee**: If a `PeekMut` value is leaked (e.g., via `std::mem::forget`), some heap elements may be leaked along with it, **but the remaining elements in the `BinaryHeap` are guaranteed to stay a valid heap** (no undefined behavior or corrupted ordering).

### 2.3 `into_vec()` vs Unsafe `from_raw_vec()` (Nightly)

`into_vec()` extracts the backing `Vec<T>` in arbitrary heap order (not sorted order). Reconstructing a heap without rebuilding via nightly `unsafe fn from_raw_vec(vec)` requires the caller to uphold the exact max-heap invariant `vec[(i - 1) / 2] >= vec[i]` for all `0 < i < vec.len()`.

## 3. Architecture & Operational Guardrails

| Hazard                                 | Root Cause                                                                                          | Guardrail                                                                                                   |
| -------------------------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Unsorted iteration surprises callers   | Iterating `&BinaryHeap` (`iter()`) yields elements in backing-array heap order, not sorted order    | Use `into_sorted_vec()` or repeated `pop()` when descending sorted order is required                        |
| Priority-update churn (`pop` + `push`) | Performing two `O(log n)` heap operations to replace or decrement the top priority item             | Use `peek_mut()` to mutate the root element in place with a single drop-time sift-down                      |
| Interior mutability breaks `Ord`       | Mutating a key field via `Cell`/`RefCell` while inside the heap violates the parent-child invariant | Ensure `Ord` depends only on immutable priority keys; treat interior-mutable fields as non-ordering payload |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::collections::binary_heap::BinaryHeap` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/collections/binary_heap/struct.BinaryHeap.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Unsorted iteration surprises callers | Iterating `&BinaryHeap` (`iter()`) yields elements in backing-array heap order, not sorted order | Use `into_sorted_vec()` or repeated `pop()` when descending sorted order is required |
  | Priority-update churn (`pop` + `push`) | Performing two `O(log n)` heap operations to replace or decrement the top priority item | Use `peek_mut()` to mutate the root element in place with a single drop-time sift-down |
  | Interior mutability breaks `Ord` | Mutating a key field via `Cell`/`RefCell` while inside the heap violates the parent-child invariant | Ensure `Ord` depends only on immutable priority keys; treat interior-mutable fields as non-ordering payload |
