# Research Supplement: Rust `std::sync::Arc<T>` -- Atomic Reference Counting, `make_mut` & `get_mut`

- **Batch**: `21513-b145` (`code-producer-seat`)
- **Track / Cells**: Track D (`D190`-`D192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes shared-ownership and mutation semantics for Rust's thread-safe reference-counted smart pointer `std::sync::Arc<T>` -- including atomic reference counting, clone-on-write via `Arc::make_mut`, exclusive access via `Arc::get_mut`, and platform atomic-pointer availability -- from the official [Rust `std::sync::Arc` documentation](https://doc.rust-lang.org/std/sync/struct.Arc.html) and [Rust `std::borrow::Cow` documentation](https://doc.rust-lang.org/std/borrow/enum.Cow.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Shared Heap Ownership & Drop Semantics

- **Atomically Reference Counted**: `Arc<T>` allocates `T` on the heap and shares ownership across threads. Calling `.clone()` creates a new `Arc<T>` pointing to the same heap allocation while atomically incrementing the reference count.
- **Destruction**: When the last strong `Arc<T>` pointer to an allocation is dropped, the inner `T` is dropped.
- **Platform Availability**: `Arc<T>` requires atomic pointer loads and stores -- available on all `std` targets, and gated on `#[cfg(target_has_atomic = "ptr")]` in `alloc`-only environments.

### 2.2 Three Idiomatic Mutation Patterns

Because shared references in Rust disallow direct aliasing mutation, `Arc<T>` does not yield `&mut T` directly. The standard library provides three distinct patterns:

1. **Interior Mutability**: Wrap `T` in a thread-safe synchronization primitive (`Mutex<T>`, `RwLock<T>`, or `std::sync::atomic` types) when concurrent writers share the same instance.
2. **Clone-on-Write (`Arc::make_mut`)**: Provides lazy clone-on-write mutation (`Rc::make_mut` provides the single-threaded counterpart) without locks -- cloning the inner value only when other references exist, making read-heavy / infrequent-write updates efficient.
3. **Exclusive Zero-Clone Access (`Arc::get_mut`)**: Returns `Some(&mut T)` without cloning when the caller holds the sole reference (reference count of 1), and `None` otherwise.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                                         | Guardrail                                                                                                     |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Unexpected heap clone on hot path                         | Calling `Arc::make_mut` while another thread or cache still holds a clone of the `Arc`                             | Use `Arc::get_mut` when uniqueness is an invariant, or inspect sharing lifetimes before relying on `make_mut` |
| Unnecessary lock contention on read-mostly snapshots      | Wrapping immutable configuration snapshots in `Arc<Mutex<T>>` instead of swapping `Arc<T>` / using `Arc::make_mut` | Share immutable snapshots via `Arc<T>` and clone-on-write only during rare config updates                     |
| Build failure on `no_std` targets without pointer atomics | Importing `alloc::sync::Arc` unconditionally on 16-bit/thumbv6m targets                                            | Guard `Arc` usage with `#[cfg(target_has_atomic = "ptr")]` in `no_std` crates                                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Arc in `std::sync` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/sync/struct.Arc.html)
- [Cow in `std::borrow` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/borrow/enum.Cow.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Unexpected heap clone on hot path | Calling `Arc::make_mut` while another thread or cache still holds a clone of the `Arc` | Use `Arc::get_mut` when uniqueness is an invariant, or inspect sharing lifetimes before relying on `make_mut` |
  | Unnecessary lock contention on read-mostly snapshots | Wrapping immutable configuration snapshots in `Arc<Mutex<T>>` instead of swapping `Arc<T>` / using `Arc::make_mut` | Share immutable snapshots via `Arc<T>` and clone-on-write only during rare config updates |
  | Build failure on `no_std` targets without pointer atomics | Importing `alloc::sync::Arc` unconditionally on 16-bit/thumbv6m targets | Guard `Arc` usage with `#[cfg(target_has_atomic = "ptr")]` in `no_std` crates |
