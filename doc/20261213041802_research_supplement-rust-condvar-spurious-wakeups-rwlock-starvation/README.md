# Research Supplement: Rust `std::sync::Condvar` Spurious Wakeups & `RwLock` Fairness / Reentrancy Hazards

- **Batch**: `21513-b93` (`code-producer-seat`)
- **Track / Cells**: Track D (`D121`-`D123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes blocking synchronization contracts in Rust from [Condvar in std::sync -- Rust Documentation](https://doc.rust-lang.org/beta/std/sync/struct.Condvar.html) and [RwLock in tokio::sync -- Docs.rs](https://docs.rs/tokio/latest/tokio/sync/struct.RwLock.html). It documents `Condvar` spurious wakeups, unbuffered notifications, mutex binding panics, `std::sync::RwLock` OS-dependent priority policies (writer starvation vs writer-preferring deadlocks), and `tokio::sync::RwLock` FIFO fairness.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `std::sync::Condvar` Semantics & Pitfalls

- **Spurious Wakeups**: `Condvar::wait` and `Condvar::wait_timeout` are explicitly susceptible to spurious wakeups (returning even when no thread called `notify_one` or `notify_all`). Always verify a boolean predicate protected by the associated `Mutex` in a `while` loop, or use `Condvar::wait_while` / `Condvar::wait_timeout_while`, which checks the predicate immediately and repeats until the predicate becomes `false`.
- **Unbuffered Notifications (Lost Wakeups)**: Calls to `notify_one()` and `notify_all()` are **not** buffered. If a notifier signals before a waiter acquires the mutex and enters `wait`, the notification is lost unless the shared state behind the `Mutex` records the condition so the waiter sees it before sleeping.
- **Single-Mutex Binding**: Each `Condvar` is dynamically bound to a single `Mutex`; attempting to wait on the same `Condvar` with two different `Mutex` instances may panic at runtime.
- **Poisoning**: On wakeup, the `Mutex` is re-acquired before returning; if another thread panicked while holding the mutex, `wait` returns a `PoisonError`.

### 2.2 `std::sync::RwLock` vs `tokio::sync::RwLock` Fairness & Deadlock

- **OS-Dependent Policy in `std::sync::RwLock`**: The Rust standard library's `std::sync::RwLock` delegates priority policy to the underlying operating system and **does not guarantee** reader-preferring, writer-preferring, or fair scheduling. Under heavy read contention, reader-preferring OS locks can starve writers.
- **FIFO / Write-Preferring Fairness (`tokio::sync::RwLock`)**: `tokio::sync::RwLock` uses a fair FIFO queue so a pending write request blocks subsequently arriving read lock requests until all earlier queued writes complete, preventing writer starvation.
- **Recursive Read-Lock Deadlock (`R -> W -> R`)**: On any write-preferring or fair `RwLock` (including `tokio::sync::RwLock` and write-preferring OS/parking_lot implementations), a single thread/task acquiring a **second** read guard while still holding a first read guard will **deadlock** if a writer queues in between: the writer waits for the first read guard to drop, and the second read request blocks behind the pending writer.
- **`Sync` Bound**: Unlike `Mutex<T>` (which only requires `T: Send` to be `Sync`), `RwLock<T>` allows concurrent shared references (`&T`) across threads, so `RwLock<T>` requires `T: Send + Sync`.

## 3. Concurrency Guardrails

| Hazard                                       | Root Cause                                                                                    | Guardrail                                                                                                                               |
| -------------------------------------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Premature wakeup on unmet state              | Single `if` check around `Condvar::wait` instead of a loop                                    | Always use `Condvar::wait_while` (or a `while` predicate loop) under the `MutexGuard`                                                   |
| Lost notification / permanent hang           | Notifier mutates state outside mutex or signals without updating state                        | Mutate predicate state while holding the `Mutex` before calling `notify_one`/`notify_all`                                               |
| Recursive read-lock deadlock (`R -> W -> R`) | Same thread/task acquires two overlapping `read()` guards on a fair/write-preferring `RwLock` | Never re-acquire `read()` while holding a `RwLockReadGuard`; split outer locking methods from lock-free inner helpers                   |
| Unpredictable writer starvation across OSes  | Relying on `std::sync::RwLock` fairness guarantees                                            | Use a fair lock (`tokio::sync::RwLock` in async code, or benchmarked `Mutex` / fair `RwLock`) when writer progress is latency-sensitive |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Condvar in std::sync -- Rust Documentation](https://doc.rust-lang.org/beta/std/sync/struct.Condvar.html)
- [RwLock in tokio::sync -- Docs.rs](https://docs.rs/tokio/latest/tokio/sync/struct.RwLock.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Premature wakeup on unmet state | Single `if` check around `Condvar::wait` instead of a loop | Always use `Condvar::wait_while` (or a `while` predicate loop) under the `MutexGuard` |
  | Lost notification / permanent hang | Notifier mutates state outside mutex or signals without updating state | Mutate predicate state while holding the `Mutex` before calling `notify_one`/`notify_all` |
  | Recursive read-lock deadlock (`R -> W -> R`) | Same thread/task acquires two overlapping `read()` guards on a fair/write-preferring `RwLock` | Never re-acquire `read()` while holding a `RwLockReadGuard`; split outer locking methods from lock-free inner helpers |
  | Unpredictable writer starvation across OSes | Relying on `std::sync::RwLock` fairness guarantees | Use a fair lock (`tokio::sync::RwLock` in async code, or benchmarked `Mutex` / fair `RwLock`) when writer progress is latency-sensitive |
