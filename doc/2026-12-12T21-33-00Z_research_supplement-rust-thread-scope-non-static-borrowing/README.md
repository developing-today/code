# Track D Supplement (D103-D105): Rust std::thread::scope, Non-'static Borrowing & Automatic Join Semantics

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Concurrency) -- `D103`, `D104`, `D105`
- **Created**: 2026-12-12T21:33:00Z

## 1. Scope & Motivation

Ordinary `std::thread::spawn` requires the spawned closure and its captured
state to be `'static` because the spawned OS thread may outlive the calling
stack frame. That forces callers to wrap shared data in `Arc` or clone buffers
even when the parent thread immediately waits for all workers to finish.
`std::thread::scope` eliminates this overhead by guaranteeing that every
spawned thread is joined before `scope` returns, enabling safe borrowing of
non-`'static` stack variables.

## 2. The Two-Lifetime Model (`'scope` vs `'env`) (`D103`)

`std::thread::scope` separates the lifetime of the scope itself from the
lifetime of borrowed caller data:

| Lifetime     | Meaning                                                                                                                                                       | Practical Effect                                                                                                                                                                                                     |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`'scope`** | Lifetime of the `Scope` object itself -- starts inside `scope()` before closure `f` runs and ends only _after_ `f` returns and all spawned threads are joined | Allows spawned threads to spawn _additional_ threads on the same `Scope` handle while `'scope` is live                                                                                                               |
| **`'env`**   | Lifetime of borrowed environment data captured by spawned threads (`'env: 'scope`)                                                                            | Because `'env` strictly outlives `'scope`, threads can hold shared (`&T`) or disjoint mutable (`&mut T`) references to local stack variables, and the caller regains full access immediately after `scope()` returns |

## 3. Automatic Joining, Panics & Thread-Local Destructor Caveat (`D104`)

- **Automatic Join-on-Exit**: Any thread spawned within `scope` whose
  `ScopedJoinHandle` is not manually joined is automatically joined before
  `thread::scope` returns.
- **Panic Propagation**: If _any_ automatically joined thread panicked,
  `thread::scope` itself **panics** after joining all threads. Callers that
  want structured error handling or partial-result recovery MUST call
  `handle.join()` explicitly before the scope closure finishes.
- **Thread-Local Destructors**: Joining a scoped thread waits for the thread's
  main function to finish; destructors of `thread_local!` variables on those
  worker threads may still be executing concurrently after `thread::scope`
  returns.

## 4. When to Prefer `thread::scope` vs `Arc` / `rayon` (`D105`)

- **Use `std::thread::scope`** for coarse-grained, structured fork-join work
  over borrowed stack slices or disjoint `&mut` partitions where spawning a
  small, bounded number of OS threads avoids `Arc` cloning and external
  dependencies.
- **Use a thread pool (such as `rayon::scope`)** for fine-grained or high-fanout
  parallelism where creating fresh OS threads per scope invocation would
  dominate compute cost.

## 5. Primary References

- Rust Standard Library Documentation -- `std::thread::scope`:
  https://doc.rust-lang.org/std/thread/fn.scope.html
