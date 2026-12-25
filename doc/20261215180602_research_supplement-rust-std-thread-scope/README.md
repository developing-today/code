# Research Supplement: Rust `std::thread::scope` and Scoped Threads

- **Batch**: `21513-b217` (`code-producer-seat`)
- **Track / Tasks**: Track D (`D286`, `D287`, `D288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Standard Library, `std::thread::scope` (since 1.63.0): https://doc.rust-lang.org/std/thread/fn.scope.html
  - Rust Standard Library, `std::thread::Scope`: https://doc.rust-lang.org/std/thread/struct.Scope.html
  - Rust Standard Library, `std::thread::ScopedJoinHandle`: https://doc.rust-lang.org/beta/std/thread/struct.ScopedJoinHandle.html
  - Rust RFC 3151, _Scoped Threads_: https://rust-lang.github.io/rfcs/3151-scoped-threads.html

## 1. Signature and Lifetime Model (D286)

Stabilized in Rust 1.63.0, `std::thread::scope` allows spawning OS threads that safely borrow non-`'static` local data from the enclosing stack frame without `Arc` or unsafe code:

```rust
pub fn scope<'env, F, T>(f: F) -> T
where
    F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
```

Two distinct lifetimes enforce soundness:

- **`'env`**: Represents the lifetime of the borrowed environment outside the `scope` call. Because of the implicit type bound `'env: 'scope` on `Scope<'scope, 'env>`, anything borrowed from outside `scope` is guaranteed to outlive the entire scope.
- **`'scope`**: Represents the lifetime of the scope itself -- the interval during which scoped threads may be spawned and may still be executing. `'scope` is invariant in `Scope<'scope, '_>` and quantified via a higher-ranked trait bound (`for<'scope>`), preventing the closure from leaking `&'scope Scope` or borrowing locals declared inside the `scope` closure body for `'scope`.

Because `Scope::spawn` takes `&'scope self` and requires `F: FnOnce() -> T + Send + 'scope` and `T: Send + 'scope`, worker closures can capture copies of `&'scope Scope<'scope, 'env>` directly to spawn nested scoped threads without an extra closure parameter.

## 2. Join Semantics and Thread-Local Destructors (D287)

`Scope::spawn` returns a `ScopedJoinHandle<'scope, T>` (and `Builder::spawn_scoped` provides fallible spawning with custom thread names or stack sizes):

| Operation                   | Behavior                                                                                                                                                                                              |
| :-------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Explicit `handle.join()`    | Blocks until the thread finishes, synchronizing all operations in the spawned thread with the return of `join()` (happens-before). Returns `thread::Result<T>` (`Ok(value)` or `Err(panic_payload)`). |
| `handle.is_finished()`      | Non-blocking check indicating whether the thread's main function has finished; useful before calling `join()`.                                                                                        |
| Dropping `ScopedJoinHandle` | Unlike `std::thread::JoinHandle` (which detaches on drop), dropping a `ScopedJoinHandle` does **not** detach the thread; the thread is automatically joined before `std::thread::scope` returns.      |

### Thread-Local Storage Caveat

Joining a scoped thread waits for the thread's main function to finish. Even after `std::thread::scope` returns, destructors of `thread_local!` variables on the spawned OS threads may still be executing. Because `thread_local!` values must be `'static`, this does not violate the non-`'static` borrow guarantee of `'env`, but callers must not assume TLS destructors have completed at scope exit.

## 3. Panic Propagation and Error Recovery (D288)

Panic handling differs sharply between explicitly joined and automatically joined scoped threads:

1. **Explicitly joined threads**: Calling `handle.join()` captures any panic payload in `Err(Box<dyn Any + Send>)`. Once handled via `join()`, the panic does not cause `scope()` itself to panic.
2. **Automatically joined threads**: If a `ScopedJoinHandle` is dropped without calling `join()` and that thread panics, `std::thread::scope` first waits for **all** remaining scoped threads to finish and then panics.
3. **OS thread creation failures**: `Scope::spawn` panics if the operating system fails to create a thread. Use `std::thread::Builder::spawn_scoped` to receive an `io::Result<ScopedJoinHandle<'scope, T>>` and handle spawn failures gracefully.

## 4. Implementation Checklist for Spec-Gen Tooling

- Prefer `std::thread::scope` over `std::thread::spawn` in tests and bounded parallel fan-out so worker threads cannot leak past the enclosing stack frame.
- Explicitly `.join()` handles when per-worker panic recovery or structured error aggregation is required; rely on automatic scope-exit joining only when any worker panic should abort the scope.
- Use `Builder::new().name(...).spawn_scoped(s, ...)` whenever thread creation failure must be returned as an error rather than panicking.
