# Research Supplement: Rust `std::thread::LocalKey` & `thread_local!` -- Initialization & Teardown

- **Batch**: `21513-b113` (`code-producer-seat`)
- **Track / Cells**: Track D (`D148`-`D150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes thread-local storage (TLS) semantics, `const {}` fast-path initialization, single-thread interior mutability, and thread-exit destruction behavior from [`std::thread::LocalKey` -- Rust Standard Library](https://doc.rust-lang.org/std/thread/struct.LocalKey.html) and [`std::thread::AccessError` -- Rust Standard Library](https://doc.rust-lang.org/std/thread/struct.AccessError.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Lazy Initialization vs. `const {}` Fast Path

- **Default Lazy Init**: A `thread_local!` static is dynamically initialized on the first access (such as `with` or `try_with`) on each thread. Initializers MUST NOT recursively reference the same `LocalKey` (doing so can panic, abort, or recurse infinitely).
- **`const {}` Block Optimization**: Declaring `thread_local! { static FOO: Cell<u32> = const { Cell::new(1) }; }` enables a faster TLS implementation that avoids lazy initialization checks on every access; when `T` also satisfies `!mem::needs_drop::<T>()`, no destructor or state tracking is required at all.
- **Allocator Re-entrancy**: On platforms where TLS initialization allocates memory, `std` allocates directly via `std::alloc::System`, allowing custom `#[global_allocator]` implementations to safely use `thread_local!`.

### 2.2 Shared References, `Cell`/`RefCell` Helpers & Teardown Safety

- **Why Only `&T` Is Yielded**: Even without cross-thread data races, re-entrant calls on the same thread's call stack could alias `&mut T`; therefore `LocalKey::with` only passes `&T` scoped to the closure so the reference cannot escape or outlive the thread. Specialized convenience methods exist for `LocalKey<Cell<T>>` (`.get()`, `.set()`, `.replace()`, `.take()`) and `LocalKey<RefCell<T>>` (`.with_borrow()`, `.with_borrow_mut()`).
- **Destruction & `AccessError`**: Values implementing `Drop` are destructed when a thread exits. If a TLS destructor panics, **the entire process is aborted**. Because destruction order between distinct `LocalKey` statics is unspecified, any destructor that accesses another TLS key MUST use `try_with`, which returns `Err(AccessError)` if that key has already been destroyed (whereas `with` panics and triggers a process abort).

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                                                             | Guardrail                                                                                                |
| -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Process abort during thread shutdown               | Calling `LocalKey::with()` inside a `Drop` impl when the target TLS key was already destroyed, causing a panic inside a TLS destructor | Always use `LocalKey::try_with()` inside `Drop` implementations and gracefully ignore `Err(AccessError)` |
| Unnecessary branch overhead on hot TLS reads       | Omitting `const { ... }` on trivially const-initializable `Cell<T>` or `Copy` TLS statics                                              | Use `const { ... }` in `thread_local!` whenever the initializer is a constant expression                 |
| Runtime `BorrowMutError` panic on nested callbacks | Holding a `RefCell::borrow_mut()` guard across a user callback that re-enters the same `LocalKey`                                      | Keep `RefCell` borrows strictly scoped to leaf mutations, or prefer `Cell<T>` for `Copy`/swappable state |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::thread::LocalKey` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/thread/struct.LocalKey.html)
- [`std::thread::AccessError` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/thread/struct.AccessError.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Process abort during thread shutdown | Calling `LocalKey::with()` inside a `Drop` impl when the target TLS key was already destroyed, causing a panic inside a TLS destructor | Always use `LocalKey::try_with()` inside `Drop` implementations and gracefully ignore `Err(AccessError)` |
  | Unnecessary branch overhead on hot TLS reads | Omitting `const { ... }` on trivially const-initializable `Cell<T>` or `Copy` TLS statics | Use `const { ... }` in `thread_local!` whenever the initializer is a constant expression |
  | Runtime `BorrowMutError` panic on nested callbacks | Holding a `RefCell::borrow_mut()` guard across a user callback that re-enters the same `LocalKey` | Keep `RefCell` borrows strictly scoped to leaf mutations, or prefer `Cell<T>` for `Copy`/swappable state |
