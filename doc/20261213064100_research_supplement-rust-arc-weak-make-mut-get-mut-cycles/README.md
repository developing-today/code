# Research Supplement: Rust `std::sync::Arc` & `Weak` -- `make_mut`, `get_mut`, Backing-Store Retention & Cycle Breaking

- **Batch**: `21513-b98` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D127`-`D129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes shared atomic ownership and weak-pointer lifecycle semantics from [Rust std::sync::Arc](https://doc.rust-lang.org/std/sync/struct.Arc.html) and [Rust std::sync::Weak](https://doc.rust-lang.org/beta/std/sync/struct.Weak.html). It details thread-safety bounds, `Arc::make_mut` clone-on-write vs `Arc::get_mut` unique-access rules, and why outstanding `Weak` pointers keep the heap backing store allocated even after the inner value drops.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Thread Safety, Platform Availability & `Rc` Trade-off

- **`Arc<T>` vs `Rc<T>`**: `Arc<T>` ("Atomically Reference Counted") uses atomic reference-count operations for cross-thread shared ownership, whereas `Rc<T>` avoids atomic overhead for single-threaded sharing.
- **No Automatic Interior Thread Safety**: `Arc<T>` implements `Send` and `Sync` **only when `T: Send + Sync`**. Wrapping a non-`Sync` type like `RefCell<T>` in `Arc` does not make it thread-safe; interior mutation across threads requires `Mutex`, `RwLock`, or atomic types.
- **Target Availability**: `Arc` requires atomic pointer loads/stores (`#[cfg(target_has_atomic = "ptr")]`), available on all `std` targets but not every `alloc`-only embedded target.

### 2.2 Mutating Through `Arc`: `get_mut` vs `make_mut`

Shared references disallow mutation by default, but `Arc` provides two lock-free unique-owner mutation helpers:

- **`Arc::get_mut(&mut Arc<T>) -> Option<&mut T>`**: Returns `Some(&mut T)` **only** if there is exactly **1 strong reference and 0 weak references**, giving direct mutable access with zero cloning.
- **`Arc::make_mut(&mut Arc<T>) -> &mut T` (Clone-on-Write)**: If there are other `Arc` or `Weak` pointers to the same allocation, allocates a fresh `Arc` and clones the inner `T` to guarantee unique ownership before returning `&mut T`. When no other strong/weak pointers exist, mutates in place with zero cloning.

### 2.3 `Weak<T>` Cycle Breaking & Backing-Store Retention

- **Non-Owning References**: Obtained via `Arc::downgrade`, a `Weak<T>` does not prevent `T` from being dropped when the last strong `Arc<T>` is destroyed. Calling `Weak::upgrade` returns `Option<Arc<T>>` (`None` once `T` has been dropped).
- **Breaking Cycles**: Mutual strong `Arc` cycles leak memory indefinitely. Trees/graphs break cycles by holding strong `Arc` links parent-to-child and `Weak` back-references child-to-parent.
- **Backing-Store Retention**: Even after the last strong `Arc` drops `T` (running `T::drop`), **any surviving `Weak<T>` prevents the heap allocation (the backing store) itself from being deallocated** until all `Weak` pointers are also dropped. `Weak::new()` (const since Rust 1.73.0) constructs a dangling `Weak` without allocating memory.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                                       | Guardrail                                                                                                                                   |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Unexpected memory retention after dropping large `Arc<T>` | Long-lived `Weak<T>` references keep the heap allocation (`sizeof(ArcInner<T>)`) alive even after `T` is dropped | Evict dead `Weak` entries from caches/registries periodically (or use `Box` inside `Arc` if large payload memory must be freed immediately) |
| Unexpected deep clones on `Arc::make_mut`                 | Lingering `Weak` pointers force `make_mut` to clone `T` even when `strong_count == 1`                            | Drop or avoid `Weak` handles on structures mutated via `Arc::make_mut`, or audit with `Arc::weak_count`                                     |
| Unnecessary atomic contention in single-threaded code     | Defaulting to `Arc<T>` where data never crosses threads                                                          | Prefer `Rc<T>` inside single-threaded event loops/executors to avoid atomic cache-line bouncing                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Arc in std::sync -- Rust Documentation](https://doc.rust-lang.org/std/sync/struct.Arc.html)
- [Weak in std::sync -- Rust Documentation](https://doc.rust-lang.org/beta/std/sync/struct.Weak.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Unexpected deep clones on `Arc::make_mut` | Lingering `Weak` pointers force `make_mut` to clone `T` even when `strong_count == 1` | Drop or avoid `Weak` handles on structures mutated via `Arc::make_mut`, or audit with `Arc::weak_count` |
  | Unnecessary atomic contention in single-threaded code | Defaulting to `Arc<T>` where data never crosses threads | Prefer `Rc<T>` inside single-threaded event loops/executors to avoid atomic cache-line bouncing |
