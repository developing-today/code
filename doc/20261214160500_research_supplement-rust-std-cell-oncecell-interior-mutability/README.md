# Research Supplement: Rust `std::cell::OnceCell<T>` -- Write-Once Interior Mutability

- **Batch**: `21513-b165` (`code-producer-seat`)
- **Track / Cells**: Track D (`D217`-`D219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official Rust standard library documentation for [`std::cell::OnceCell`](https://doc.rust-lang.org/std/cell/struct.OnceCell.html) and [`std::cell`](https://doc.rust-lang.org/std/cell/), examining how `OnceCell<T>` (stabilized in Rust 1.70.0) provides single-threaded lazy initialization and shared `&T` access without `Cell`'s copying requirement or `RefCell`'s dynamic borrow tracking.

## 2. Safety Model vs `Cell`, `RefCell`, and `OnceLock` (`D217`)

- **Shared `&T` without runtime borrow guards**: Unlike `Cell<T>` (which requires copying or replacing values rather than handing out references) and `RefCell<T>` (which enforces borrow rules dynamically at runtime), `OnceCell<T>` can be written to at most once through a shared reference `&self`. Because the initialized value cannot be overwritten while shared references exist, `OnceCell<T>` safely returns plain `&T` references with zero borrow-counter overhead.
- **Single-threaded scope**: `OnceCell<T>` is not `Sync`. For multi-threaded write-once initialization, use [`std::sync::OnceLock`](https://doc.rust-lang.org/std/cell/struct.OnceCell.html); when the initialization closure can be stored directly with the cell and accessed via `Deref`, `LazyCell<T, F>` (or `LazyLock<T, F>` for `Sync`) provides an ergonomic alternative.

## 3. Initialization APIs: `get`, `set`, and `get_or_init` (`D218`)

- **`OnceCell::new()` & `get(&self) -> Option<&T>`**: Constructs an uninitialized cell and inspects whether a value is already stored.
- **`set(&self, value: T) -> Result<(), T>`**: Initializes the cell if empty, returning `Ok(())`, or returns `Err(value)` without modifying the cell if it was already initialized.
- **`get_or_init<F: FnOnce() -> T>(&self, f: F) -> &T`**: Returns a reference to the existing value or runs `f()` once to initialize it. Subsequent calls skip `f()` completely and return the previously stored `&T`.

## 4. Exclusive-Access Mutation & Ownership Extraction (`D219`)

- **Compile-time exclusivity via `&mut self`**: Once initialized, the inner value can only be mutated or reset when the caller holds an exclusive mutable reference `&mut OnceCell<T>` (guaranteeing no outstanding `&T` borrows exist):
  - `get_mut(&mut self) -> Option<&mut T>`: Yields a mutable reference to the initialized value, or `None` if uninitialized.
  - `take(&mut self) -> Option<T>`: Moves the stored value out of the cell, returning it to an uninitialized state so it can be re-initialized later.
- **Consuming extraction**: `into_inner(self) -> Option<T>` (a `const fn`) consumes the `OnceCell` by value and returns `Some(T)` if initialized or `None` if empty.

## 5. Actionable Engineering Takeaways

1. **Prefer `OnceCell<T>` over `RefCell<Option<T>>` for memoized fields**: You eliminate `Ref` guard lifetimes and runtime borrow panics while keeping logically immutable `&self` methods.
2. **Use `take(&mut self)` to invalidate caches safely**: When a struct owns a `OnceCell` cache and receives `&mut self`, `take()` resets the cell cleanly without unsafe code.
3. **Avoid re-entrant `get_or_init` closures**: Do not recursively call `get_or_init` on the same `OnceCell` inside its own initializer closure.

## 6. References

- [Rust Standard Library: `std::cell::OnceCell`](https://doc.rust-lang.org/std/cell/struct.OnceCell.html)
- [Rust Standard Library: `std::cell` Module Overview](https://doc.rust-lang.org/std/cell/)
