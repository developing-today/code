# Track D Supplement (D73-D75): Rust std::sync::OnceLock & LazyLock -- Static Init, Poisoning & Contention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust, Systems Programming, Concurrency & Memory Models) -- `D73`, `D74`, `D75`
- **Created**: 2026-12-12T10:13:00Z

## 1. Scope & Motivation

Rust services frequently need thread-safe one-time initialization for compiled
regular expressions, parsed configuration, TLS root stores, or global runtime
handles. Historically this required external crates (`lazy_static`, `once_cell`)
or unsafe `static mut` patterns. `std::sync::OnceLock` and `std::sync::LazyLock`
provide standard-library, `const fn`-constructible primitives with distinct
ergonomics and panic-poisoning behaviors.

## 2. `OnceLock<T>` vs. `LazyLock<T, F>` Semantics (`D73`)

| Property                       | `std::sync::OnceLock<T>`                                                                                                              | `std::sync::LazyLock<T, F>`                                                                                                                                                             |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Initialization Trigger**     | Explicit via `set(val)` or `get_or_init(\|\| ...)` at call sites                                                                      | Automatic on first `Deref` (or explicit `LazyLock::force(&x)`)                                                                                                                          |
| **Runtime Arguments**          | Supports passing dynamic arguments at the initialization call site                                                                    | Closure `F` is fixed at `LazyLock::new(f)` construction time (no extra inputs later)                                                                                                    |
| **Panic / Poisoning Behavior** | **Never poisoned on panic** -- if `get_or_init` panics, the cell stays uninitialized and a subsequent caller can retry initialization | **Unrecoverably poisoned on panic** -- if the init closure panics, every future dereference or `force()` from any thread will panic (unlike `Mutex`, there is no `into_inner` recovery) |
| **Static `Drop` Behavior**     | `static` items do not run `Drop` at program exit                                                                                      | `static` items do not run `Drop` at program exit                                                                                                                                        |

Primary references:

- Rust Standard Library -- `std::sync::OnceLock`: https://doc.rust-lang.org/beta/std/sync/struct.OnceLock.html
- Rust Standard Library -- `std::sync::LazyLock`: https://doc.rust-lang.org/std/sync/struct.LazyLock.html

## 3. Concurrency & Design Pitfalls (`D74`)

- **Unrecoverable Poisoning in `LazyLock`**: Putting fallible I/O (reading a
  config file or network fetch) inside a `LazyLock` closure that calls
  `.unwrap()` permanently poisons the static for the rest of the process
  lifetime if a transient error occurs. Use `OnceLock` (or store `Result<T, E>`
  explicitly) when initialization can fail.
- **Re-Entrant Deadlock During Initialization**: If an initializer closure
  recursively accesses the same `OnceLock` or `LazyLock` (directly or through
  a helper function), the thread blocks forever waiting on its own
  initialization lock.
- **Blocking Concurrent Threads on Slow Initializers**: Any thread that
  dereferences a `LazyLock` or calls `get_or_init` while another thread is
  initializing will block synchronously; never run slow network I/O inside a
  sync `OnceLock`/`LazyLock` on an async executor worker thread (use
  `tokio::sync::OnceCell` for async init).

## 4. Initialization Guidelines for ID (`D75`)

1. **Use `LazyLock` for Pure, Infallible Static Constants**: Compiled regexes,
   static lookup tables, and constant byte sets belong in `std::sync::LazyLock`
   instead of third-party `lazy_static` / `once_cell` crates.
2. **Use `OnceLock` When Initialization Needs Runtime Context or Retryable
   Failure**: Prefer `OnceLock::set` / `get_or_init` for CLI-parsed config,
   telemetry handles, or anything whose initializer may fail or depend on
   startup arguments.
3. **Never Perform Blocking I/O Inside Sync Initializers on Async Workers**:
   Keep sync `LazyLock`/`OnceLock` closures fast and CPU-only; use an async
   once-cell for asynchronous resource setup.
   | Property | `std::sync::OnceLock<T>` | `std::sync::LazyLock<T, F>` |
   | --- | --- | --- |
   | **Initialization Trigger** | Explicit via `set(val)` or `get_or_init(\|\| ...)` at call sites | Automatic on first `Deref` (or explicit `LazyLock::force(&x)`) |
   | **Runtime Arguments** | Supports passing dynamic arguments at the initialization call site | Closure `F` is fixed at `LazyLock::new(f)` construction time (no extra inputs later) |
   | **Static `Drop` Behavior** | `static` items do not run `Drop` at program exit | `static` items do not run `Drop` at program exit |
