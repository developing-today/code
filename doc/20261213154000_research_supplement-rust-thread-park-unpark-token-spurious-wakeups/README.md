# Research Supplement: Rust `std::thread::park` & `Thread::unpark` -- Token Semantics & Spurious Wakeups

- **Batch**: `21513-b116` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D151`-`D153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes low-level thread parking semantics, binary token coalescing, Release-Acquire memory ordering, and spurious-wakeup handling from [`std::thread::park` -- Rust Standard Library](https://doc.rust-lang.org/std/thread/fn.park.html) and [Rust `std::sys::sync::thread_parking::futex`](https://doc.rust-lang.org/src/std/sys/sync/thread_parking/futex.rs.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Per-Thread Single-Token Model & `Release`-`Acquire` Ordering

- **Binary Token**: Each `Thread` handle conceptually owns a single token, initially absent.
  - `thread::park()` blocks until the token is available, then atomically consumes it.
  - `Thread::unpark()` atomically makes the token available (if not already present) using `Ordering::Release`; `park()` observes and consumes it with `Ordering::Acquire`, guaranteeing that writes performed before `unpark()` are visible to the woken thread upon returning from `park()`.
- **Lost-Wakeup Prevention (`unpark` Before `park`)**: Because a thread can hold the token before parking, calling `unpark()` followed by `park()` causes `park()` to consume the token and return immediately. Multiple `unpark()` calls before a `park()` coalesce into a single token.
- **No-Panic Guarantee**: `park()` is guaranteed never to panic (though rare OS/implementation errors may abort the process).

### 2.2 Spurious Wakeups & Shared-Token Interference

- **Spurious Returns**: `park()` and `park_timeout()` MAY return spuriously without consuming the token (or after another data structure sharing the same thread called `unpark()`).
- **Mandatory Predicate Loop**: Callers MUST NOT assume a single return from `park()` implies the waited-on condition holds. Standard usage publishes the current `Thread` handle into a shared structure and calls `park()` inside a loop re-checking an atomic or locked predicate.

## 3. Architecture & Operational Guardrails

| Hazard                                                                | Root Cause                                                                                        | Guardrail                                                                                              |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Silent race or broken invariant on spurious wakeup                    | Calling `thread::park()` once without re-checking the readiness condition                         | Always wrap `thread::park()` / `park_timeout()` in a `while !ready.load(Ordering::Acquire)` loop       |
| Token stolen by unrelated synchronization code on the same thread     | Another library on the same thread calls `park()`/`unpark()` using the single per-thread token    | Rely on the shared predicate (not token presence alone) as the source of truth for readiness           |
| Missed wakeups when publishing waiter handle after checking condition | Checking condition -> another thread updates & unparks -> current thread publishes handle & parks | Publish the `Thread` handle (or register waiter) BEFORE re-checking the condition and calling `park()` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::thread::park` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/thread/fn.park.html)
- [`std/sys/sync/thread_parking/futex.rs` -- Rust Standard Library Source](https://doc.rust-lang.org/src/std/sys/sync/thread_parking/futex.rs.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent race or broken invariant on spurious wakeup | Calling `thread::park()` once without re-checking the readiness condition | Always wrap `thread::park()` / `park_timeout()` in a `while !ready.load(Ordering::Acquire)` loop |
  | Token stolen by unrelated synchronization code on the same thread | Another library on the same thread calls `park()`/`unpark()` using the single per-thread token | Rely on the shared predicate (not token presence alone) as the source of truth for readiness |
