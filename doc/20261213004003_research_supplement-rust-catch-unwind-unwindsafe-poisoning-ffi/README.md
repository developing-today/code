# Track D Supplement (D112-D114): Rust std::panic::catch_unwind, UnwindSafe, Poisoning & FFI Boundaries

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Concurrency) -- `D112`, `D113`, `D114`
- **Created**: 2026-12-13T00:40:00Z

## 1. Scope & Motivation

Rust divides failures into expected recoverable errors (`Result<T, E>`) and
unexpected invariant violations (`panic!`). At FFI boundaries and unit-of-work
executors (such as HTTP handlers or worker pools), `std::panic::catch_unwind`
prevents a panic from unwinding into foreign C frames or terminating an entire
server process -- but misunderstanding `UnwindSafe`, `panic = "abort"`, and
payload dropping leads to subtle reliability and soundness pitfalls.

## 2. `catch_unwind` Contract & `panic = "abort"` (`D112`)

```rust
pub fn catch_unwind<F: FnOnce() -> R + UnwindSafe, R>(f: F) -> std::thread::Result<R>
```

| Aspect                         | Behavior                                                                                   | Operational Implication                                                                                             |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| **Not General `try/catch`**    | Captures only unwinding panics; intended for FFI boundaries and top-level worker isolation | Always return `Result` for routine error handling                                                                   |
| **`panic = "abort"` Profiles** | **Cannot catch aborting panics**; the process terminates immediately                       | Libraries must never rely on `catch_unwind` for correctness when downstream binaries compile with `panic = "abort"` |
| **Dropping `Err(payload)`**    | The returned `Box<dyn Any + Send>` payload runs its own `Drop` impl when dropped           | Dropping `Err(payload)` can itself panic; avoid dropping untrusted payloads across unguarded FFI frames             |

## 3. `UnwindSafe`, `AssertUnwindSafe` & `Mutex` Poisoning (`D113`)

- **Logical Invariant Lint, Not Memory Safety**: `UnwindSafe` and
  `RefUnwindSafe` are auto-traits designed as a type-system speed bump warning
  that mutable references (`&mut T`) or interior-mutable types (`Cell`,
  `RefCell`) observed after a caught panic might sit in a logically broken
  state. They are **not** `unsafe` traits: wrapping a closure in
  `AssertUnwindSafe` requires zero `unsafe` code, so `unsafe` code MUST NEVER
  rely on `UnwindSafe` for memory safety.
- **`std::sync::Mutex` Poisoning**: If a thread panics while holding a
  `std::sync::MutexGuard`, the mutex becomes poisoned and subsequent `.lock()`
  calls return `Err(PoisonError)` so callers notice potentially broken
  invariants before recovering via `.into_inner()`. Under `panic = "abort"`,
  modern `std` optimizes away poison guards since no unwinding occurs.

## 4. FFI Unwinding & Panic-Hook Edge Cases (`D114`)

- **FFI Boundary Rule**: Unwinding from Rust into foreign C frames across a
  plain `extern "C"` ABI is undefined behavior (or forces an abort in modern
  Rust); wrap Rust FFI entrypoints in `catch_unwind` and translate `Err(_)`
  into a C error code, unless explicitly coordinating cross-language unwinding
  via `extern "C-unwind"`.
- **Panic Hooks Still Observe State**: Even under `panic = "abort"`, a custom
  panic hook installed via `std::panic::set_hook` executes before process
  termination and can observe global/shared state (`static`s or `Arc`s), so
  unsafe code must maintain memory safety across any potential `panic!()`.

## 5. Primary References

- Rust Standard Library -- `std::panic::catch_unwind`:
  https://doc.rust-lang.org/std/panic/fn.catch_unwind.html
- Rust Internals Discussion -- _Different notions of "Safety" in Rust terminology_ (`UnwindSafe`):
  https://internals.rust-lang.org/t/different-notions-of-safety-in-rust-terminology/21035
