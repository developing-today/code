# Research Supplement: Rust `std::collections::VecDeque` -- Ring Buffer & `make_contiguous`

- **Batch**: `21513-b104` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D136`-`D138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust standard-library double-ended ring buffer mechanics, non-contiguous slice representation, and `make_contiguous` rotation behavior from [Rust std::collections::vec_deque::VecDeque](https://doc.rust-lang.org/std/collections/vec_deque/struct.VecDeque.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Growable Ring Buffer & Queue Idioms

`VecDeque<T>` is a double-ended queue backed by a **growable ring buffer**:

- **Canonical FIFO Queue Idiom**: Use `push_back` to enqueue and `pop_front` to dequeue (both amortized `O(1)` without shifting remaining elements, unlike `Vec::remove(0)` which is `O(n)`). `extend` and `append` push onto the back, and iteration proceeds front-to-back.
- **Non-Contiguous Memory Wrapping**: Because head and tail indices wrap around the backing allocation, elements are **not guaranteed to occupy a single contiguous slice** in memory. Two slices (`as_slices` / `as_mut_slices`) represent the front and wrapped back segments with zero copying.

### 2.2 `make_contiguous` & In-Place Rotation Cost

When an API requires a single contiguous `&mut [T]` slice (for example, sorting via `slice::sort` or passing a single buffer to an FFI/hashing function), `VecDeque::make_contiguous(&mut self) -> &mut [T]` rearranges the internal ring buffer in place so elements no longer wrap, returning a mutable slice over the entire sequence. Calling `make_contiguous` repeatedly inside a hot push/pop loop can degrade `O(1)` queue operations into `O(n)` rotations.

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                 | Guardrail                                                                                                                                                                 |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `O(n)` quadratic latency in FIFO queues           | Using `Vec::remove(0)` instead of `VecDeque::pop_front`                                    | Use `VecDeque` (`push_back` / `pop_front`) for all FIFO queues and sliding windows                                                                                        |
| Unnecessary `O(n)` rotations during streaming I/O | Calling `make_contiguous()` on every write/hash step instead of consuming both ring halves | Prefer `as_slices()` with vectored I/O (`write_vectored`) or incremental hashing over both slices; call `make_contiguous()` only when a single slice is strictly required |
| Retained peak memory after bursty queue drains    | `VecDeque` does not automatically shrink its backing ring buffer after `pop_front`         | Call `shrink_to` / `shrink_to_fit` explicitly after draining large transient bursts if memory footprint is bounded                                                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [VecDeque in std::collections::vec_deque -- Rust Documentation](https://doc.rust-lang.org/std/collections/vec_deque/struct.VecDeque.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `O(n)` quadratic latency in FIFO queues | Using `Vec::remove(0)` instead of `VecDeque::pop_front` | Use `VecDeque` (`push_back` / `pop_front`) for all FIFO queues and sliding windows |
  | Retained peak memory after bursty queue drains | `VecDeque` does not automatically shrink its backing ring buffer after `pop_front` | Call `shrink_to` / `shrink_to_fit` explicitly after draining large transient bursts if memory footprint is bounded |
