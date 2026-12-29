# Track D Supplement (D79-D81): Rust Interior Mutability -- UnsafeCell<T>, Cell<T>, RefCell<T> & OnceCell<T>

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Standard Library & Memory Safety) -- `D79`, `D80`, `D81`
- **Created**: 2026-12-12T12:51:00Z

## 1. Scope & Motivation

Rust's compiler assumes that data reachable through a shared reference `&T` is
immutable unless wrapped in `UnsafeCell<T>`. Mutating behind `&T` without
`UnsafeCell<T>` (e.g., by transmuting `&T` to `&mut T`) is immediate undefined
behavior. Standard library interior-mutability types (`Cell<T>`, `RefCell<T>`,
`OnceCell<T>`) build safe single-threaded abstractions on top of `UnsafeCell<T>`,
each with distinct ergonomic, runtime, and soundness trade-offs.

## 2. Core Primitives & Thread-Safe Counterparts (`D79`)

| Type                | Mechanism                                                                                                                                 | Overhead & Failure Mode                                                         | `Sync` Counterpart                        |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------- |
| **`UnsafeCell<T>`** | Opts out of `&T` immutability; `.get()` yields `*mut T` (does NOT opt out of `&mut T` uniqueness or prevent data races)                   | Zero overhead; `unsafe` aliasing & synchronization invariants enforced manually | `core::sync::atomic::*` + lock primitives |
| **`Cell<T>`**       | Moves/copies values in and out (`get` for `Copy`, `set`, `replace`, `take` for `Default`, `into_inner`); never hands out `&T` to interior | Zero runtime borrow overhead; **cannot panic**                                  | Atomic types (`AtomicUsize`, etc.)        |
| **`RefCell<T>`**    | Dynamic runtime borrow tracking via `borrow()` (`Ref<T>`) and `borrow_mut()` (`RefMut<T>`)                                                | Small borrow-flag check; **panics** if overlapping `&mut` and `&` borrows occur | `std::sync::RwLock<T>` / `Mutex<T>`       |
| **`OnceCell<T>`**   | Write-once cell (`set`, `get`, `get_or_init`); hands out `&T` after initialization without moving                                         | Single init check; `set` returns `Err(value)` if already initialized            | `std::sync::OnceLock<T>`                  |

Primary references:

- Rust Standard Library -- `std::cell` Module Documentation: https://doc.rust-lang.org/std/cell/
- Rust Standard Library -- `std::cell::UnsafeCell<T>` Aliasing & Safety Rules: https://doc.rust-lang.org/std/cell/struct.UnsafeCell.html
- Rust Standard Library -- `std::cell::Cell<T>` Documentation: https://doc.rust-lang.org/std/cell/struct.Cell.html

## 3. Common Usage Pitfalls (`D80`)

- **Re-Entrant `RefCell::borrow_mut` Panics**: Holding a `Ref` or `RefMut` guard
  across a callback, closure, or recursive helper that borrows the same
  `RefCell` triggers a runtime panic (`already borrowed: BorrowMutError`). Drop
  guards in tight lexical scopes or use `try_borrow_mut()`.
- **Using `RefCell<T>` When `Cell<T>` Suffices**: Wrapping small `Copy` counters,
  flags, or `Option<T>` (`take`/`replace`) in `RefCell` adds unnecessary panic
  surface when `Cell` is panic-free and zero-overhead.
- **Violating `&mut T` Uniqueness Through `UnsafeCell::get()`**: `UnsafeCell`
  only relaxes `&T` immutability; creating two live `&mut T` references or
  mutating while a safe `&T` is active remains undefined behavior.

## 4. Interior Mutability Guidelines for ID (`D81`)

1. **Prefer `Cell<T>` Over `RefCell<T>` for `Copy` and `Default`/`Option` Values**:
   Use `Cell::get`/`set`/`take`/`replace` for counters, state flags, and movable
   single-thread slots to eliminate runtime borrow panics.
2. **Keep `RefCell` Borrow Guards Scoped Tightly**: Never hold a `Ref`/`RefMut`
   across trait-object calls, closures, or `.await` points; prefer
   `try_borrow`/`try_borrow_mut` when re-entrancy is possible.
3. **Never Cast `&T` to `&mut T` Outside `UnsafeCell<T>`**: Any custom interior
   mutability abstraction must store its state inside `UnsafeCell<T>` and use
   `core::sync::atomic` or OS locks whenever shared across threads (`Sync`).
   | Type | Mechanism | Overhead & Failure Mode | `Sync` Counterpart |
   | --- | --- | --- | --- |
   | **`UnsafeCell<T>`** | Opts out of `&T` immutability; `.get()` yields `*mut T` (does NOT opt out of `&mut T` uniqueness or prevent data races) | Zero overhead; `unsafe` aliasing & synchronization invariants enforced manually | `core::sync::atomic::*` + lock primitives |
   | **`Cell<T>`** | Moves/copies values in and out (`get` for `Copy`, `set`, `replace`, `take` for `Default`, `into_inner`); never hands out `&T` to interior | Zero runtime borrow overhead; **cannot panic** | Atomic types (`AtomicUsize`, etc.) |
   | **`RefCell<T>`** | Dynamic runtime borrow tracking via `borrow()` (`Ref<T>`) and `borrow_mut()` (`RefMut<T>`) | Small borrow-flag check; **panics** if overlapping `&mut` and `&` borrows occur | `std::sync::RwLock<T>` / `Mutex<T>` |
   | **`OnceCell<T>`** | Write-once cell (`set`, `get`, `get_or_init`); hands out `&T` after initialization without moving | Single init check; `set` returns `Err(value)` if already initialized | `std::sync::OnceLock<T>` |
