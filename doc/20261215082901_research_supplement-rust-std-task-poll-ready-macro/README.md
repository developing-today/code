# Rust `std::task::Poll<T>` and `std::task::ready!`

- **Track / Cells**: Track D (`D259`, `D260`, `D261`)
- **Batch**: `21513-b197` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Core Enum Representation and Waker Contract

`std::task::Poll<T>` (re-exported from `core::task::Poll`) is the fundamental return type of `Future::poll` and low-level non-blocking readiness APIs:

```rust
pub enum Poll<T> {
    Ready(T),
    Pending,
}
```

- **`Poll::Ready(T)`**: The asynchronous computation has completed with value `T`.
- **`Poll::Pending`**: The computation is not yet complete. By the `Future` contract, returning `Poll::Pending` requires that the current task's `Waker` (from `Context::waker()`) has been scheduled to receive a notification once progress can be made; returning `Pending` without registering the waker stalls the task indefinitely.

## 2. Combinators and `ready!` Ergonomics

- **Inspection**: `is_ready(&self)` and `is_pending(&self)` check readiness without consuming the payload.
- **Mapping**:
  - `map(self, f)` transforms `Poll::Ready(t)` to `Poll::Ready(f(t))`, leaving `Poll::Pending` unchanged.
  - `map_ok(self, f)` and `map_err(self, f)` operate specifically on `Poll<Result<T, E>>`, transforming only the `Ok` or `Err` branch inside `Poll::Ready(...)` while leaving `Poll::Pending` and the opposite `Result` variant untouched.
- **`std::task::ready!` macro**: Unwraps `Poll::Ready(val)` to `val` and immediately returns `Poll::Pending` from the enclosing function when given `Poll::Pending`, replacing verbose `match` boilerplate in manual `Future::poll` implementations.
- **`?` operator interaction**: `Poll<Result<T, E>>` and `Poll<Option<Result<T, E>>>` support `?` for propagating `Err(e)` directly as `Poll::Ready(Err(e.into()))` while allowing `ready!(fut.poll(cx))?` to handle both pending suspension and error propagation cleanly.

## 3. Primary Sources

- Rust Standard Library -- `std::task::Poll`: https://doc.rust-lang.org/std/task/enum.Poll.html
