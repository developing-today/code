# Rust `std::sync::atomic::AtomicPtr<T>`: Atomic Pointers, Provenance, and Reclamation

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track D (`D301`-`D303`)
- **Batch**: `21513-b228` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Type Semantics and Layout

`std::sync::atomic::AtomicPtr<T>` (re-exported from `core::sync::atomic::AtomicPtr<T>`) is a raw pointer (`*mut T`) that can be safely shared across threads with atomic memory operations. It has the same in-memory size and alignment as `*mut T` and supports `AtomicPtr::new(p)` and `AtomicPtr::from_ptr(ptr)` for zero-cost atomic views where alignment and aliasing invariants hold.

## 2. Core Atomic Operations

| Method                                                    | Semantics & Notes                                                                                                        |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `load(order)` / `store(ptr, order)`                       | Atomic read/write of `*mut T`; `load` forbids `Release`/`AcqRel`, `store` forbids `Acquire`/`AcqRel`.                    |
| `swap(ptr, order)`                                        | Atomically replaces the pointer and returns the previous `*mut T` (commonly paired with `AcqRel` for ownership handoff). |
| `compare_exchange(current, new, success, failure)`        | Strong CAS: fails only if the stored pointer does not equal `current`; compares pointer addresses.                       |
| `compare_exchange_weak(current, new, success, failure)`   | Weak CAS: may fail spuriously on LL/SC architectures (ARM/RISC-V); preferred inside retry loops.                         |
| `fetch_update(set_order, fetch_order, f)`                 | Ergonomic CAS retry loop applying closure `f(*mut T) -> Option<*mut T>`.                                                 |
| `fetch_ptr_add(val, order)` / `fetch_ptr_sub(val, order)` | Atomically offsets the pointer by `val * size_of::<T>()` bytes while preserving pointer provenance.                      |
| `fetch_byte_add` / `fetch_and` / `fetch_or` / `fetch_xor` | Provenance-preserving byte-offset and low-bit tagging operations (useful for tagged pointers on aligned allocations).    |

## 3. Strict Provenance and Pointer Tagging

- **Why `AtomicPtr<T>` beats `AtomicUsize` for pointers**: Converting pointers to integers (`as usize`) and back discards provenance under Rust's Strict Provenance model. `AtomicPtr<T>` preserves provenance through `load`, `store`, `swap`, `compare_exchange`, and provenance-preserving arithmetic (`fetch_ptr_add`, `fetch_or`, `fetch_and`).
- **Low-bit tagging**: When `align_of::<T>() >= 2`, unused low alignment bits can hold state flags via `fetch_or` / `fetch_and` / `map_addr`, provided tags are masked off before dereferencing.

## 4. Concurrency Hazards: Memory Orderings, ABA, and Reclamation

- **Publication Pattern**: Publishing a heap allocation (`Box::into_raw`) into an `AtomicPtr` requires `Ordering::Release` (or `AcqRel` / `SeqCst`) on the store/swap and `Ordering::Acquire` on the reader's `load` so the initialized `T` happens-before any dereference.
- **No Automatic Drop**: Dropping an `AtomicPtr<T>` does **not** drop the pointee. Owners must explicitly reclaim via `Box::from_raw` (using `into_inner` or `swap(ptr::null_mut(), AcqRel)`).
- **ABA Problem and Safe Memory Reclamation (SMR)**: `compare_exchange` compares pointer bit patterns; if an address is freed and reallocated between a `load` and a `compare_exchange`, the CAS can spuriously succeed on a recycled node. Lock-free readers that dereference loaded pointers require a reclamation scheme (epoch-based reclamation, hazard pointers, or RCU) so memory is never freed while concurrent readers still hold a raw pointer.

## 5. Engineering Checklist

1. Prefer `AtomicPtr<T>` over `AtomicUsize` for shared pointers to stay compatible with Miri and Strict Provenance.
2. Use `compare_exchange_weak` inside loops and `compare_exchange` for one-shot transitions.
3. Pair every `Box::into_raw` publication with a documented reclamation strategy (EBR, hazard pointers, or exclusive shutdown `into_inner`) and verify under Miri.

## 6. Primary Sources

- Rust Standard Library, `std::sync::atomic::AtomicPtr`: https://doc.rust-lang.org/std/sync/atomic/type.AtomicPtr.html
  | Method | Semantics & Notes |
  | --- | --- |
  | `load(order)` / `store(ptr, order)` | Atomic read/write of `*mut T`; `load` forbids `Release`/`AcqRel`, `store` forbids `Acquire`/`AcqRel`. |
  | `swap(ptr, order)` | Atomically replaces the pointer and returns the previous `*mut T` (commonly paired with `AcqRel` for ownership handoff). |
  | `compare_exchange(current, new, success, failure)` | Strong CAS: fails only if the stored pointer does not equal `current`; compares pointer addresses. |
  | `compare_exchange_weak(current, new, success, failure)` | Weak CAS: may fail spuriously on LL/SC architectures (ARM/RISC-V); preferred inside retry loops. |
  | `fetch_update(set_order, fetch_order, f)` | Ergonomic CAS retry loop applying closure `f(*mut T) -> Option<*mut T>`. |
  | `fetch_ptr_add(val, order)` / `fetch_ptr_sub(val, order)` | Atomically offsets the pointer by `val * size_of::<T>()` bytes while preserving pointer provenance. |
  | `fetch_byte_add` / `fetch_and` / `fetch_or` / `fetch_xor` | Provenance-preserving byte-offset and low-bit tagging operations (useful for tagged pointers on aligned allocations). |
