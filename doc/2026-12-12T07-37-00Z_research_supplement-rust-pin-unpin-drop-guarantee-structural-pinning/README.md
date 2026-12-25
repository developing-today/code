# Track D Supplement (D67-D69): Rust Pin<P>, Unpin, Drop Guarantee & Structural Pinning

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust, Systems Programming, Concurrency & Memory Models) -- `D67`, `D68`, `D69`
- **Created**: 2026-12-12T07:37:00Z

## 1. Scope & Motivation

Rust `async fn` state machines and intrusive data structures can hold internal
self-references across `.await` points. Moving such a value in memory invalidates
its internal pointers. `std::pin::Pin<P>` encodes the address-stability contract
in the type system, while `Unpin` is a safe auto-trait opting movable types out
of pinning restrictions. Hand-written `unsafe` pin projections frequently violate
the drop guarantee or structural `Unpin` rules, causing subtle undefined behavior.

## 2. Core Pinning Invariants & Structural Pinning Rules (`D67`)

| Concept                | Semantics                                                                             | Soundness Requirement                                                                                                                                                                                             |
| ---------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Pin<P>`**           | Wraps a pointer `P` (`&mut T`, `Box<T>`, etc.), pinning `P::Target` -- not `P` itself | Once pinned, `T`'s memory location must not be moved or repurposed before `drop` runs                                                                                                                             |
| **`Unpin` auto-trait** | Implemented automatically for types whose fields are all `Unpin`                      | Safe to implement, so library authors offering structural pin projections MUST NOT manually add `impl<T> Unpin for Wrapper<T>`                                                                                    |
| **Drop guarantee**     | Pinned storage cannot be deallocated or overwritten without running `T::drop`         | Prevents dangling pointers into intrusive/self-referential nodes; note that leaking memory without reusing storage does not violate this                                                                          |
| **Structural pinning** | Projecting `Pin<&mut Wrapper<T>>` to `Pin<&mut T>` for selected fields                | Requires: (1) structural `Unpin`, (2) `Drop` must treat `&mut self` as pinned (never move pinned fields; never `#[repr(packed)]`), (3) no `take`-like or `RefCell`-like APIs that hand out `&mut T` after pinning |

Primary references:

- Rust Standard Library -- `std::pin` Module Documentation: https://doc.rust-lang.org/std/pin/index.html
- `pin-project-lite` -- Declarative-Macro Structural Pinning Crate: https://github.com/taiki-e/pin-project-lite

## 3. Common Pinning & Projection Pitfalls (`D68`)

- **Hand-Rolling `unsafe` Pin Projections**: Manually calling `Pin::map_unchecked_mut`
  is error-prone when a struct also implements `Drop`, `#[repr(packed)]`, or
  interior mutability. Even `VecDeque<T>` cannot soundly offer structural pinning
  because a panicking element destructor can leave remaining elements un-dropped
  before storage is freed.
- **Stack Pinning vs. Heap Pinning**: Use `std::pin::pin!` for local stack
  pinning (zero heap allocation, scoped lifetime) and `Box::pin` when a `!Unpin`
  future or stream must be stored in a struct, sent across tasks, or erased as
  `Pin<Box<dyn Future>>`.
- **`pin-project-lite` vs. `pin-project`**: `pin-project-lite` avoids proc-macro
  dependencies (faster builds, zero `syn`/`quote` overhead) with the same safety
  guarantees, at the cost of less descriptive macro errors and no tuple structs
  or custom `UnsafeUnpin`.

## 4. Async & Systems Rust Guidelines for ID (`D69`)

1. **Forbid Hand-Written `unsafe` Pin Projections in Application Crates**: Use
   `pin-project-lite` (or `pin-project` when proc-macros are already in the graph)
   for custom `Future`/`Stream`/`AsyncRead` combinators.
2. **Default to `std::pin::pin!` for Local Polling**: Avoid unnecessary
   `Box::pin` allocations when polling a `!Unpin` future inside a single async
   function or `tokio::select!` loop.
3. **Never Combine Structural Pinning with `#[repr(packed)]` or `Option::take`
   on Pinned Fields**: Keep pinned fields strictly behind `#[pin]` projections and
   separate unpinned metadata into ordinary fields.
   | Concept | Semantics | Soundness Requirement |
   | --- | --- | --- |
   | **`Pin<P>`** | Wraps a pointer `P` (`&mut T`, `Box<T>`, etc.), pinning `P::Target` -- not `P` itself | Once pinned, `T`'s memory location must not be moved or repurposed before `drop` runs |
   | **`Unpin` auto-trait** | Implemented automatically for types whose fields are all `Unpin` | Safe to implement, so library authors offering structural pin projections MUST NOT manually add `impl<T> Unpin for Wrapper<T>` |
   | **Drop guarantee** | Pinned storage cannot be deallocated or overwritten without running `T::drop` | Prevents dangling pointers into intrusive/self-referential nodes; note that leaking memory without reusing storage does not violate this |
   | **Structural pinning** | Projecting `Pin<&mut Wrapper<T>>` to `Pin<&mut T>` for selected fields | Requires: (1) structural `Unpin`, (2) `Drop` must treat `&mut self` as pinned (never move pinned fields; never `#[repr(packed)]`), (3) no `take`-like or `RefCell`-like APIs that hand out `&mut T` after pinning |
