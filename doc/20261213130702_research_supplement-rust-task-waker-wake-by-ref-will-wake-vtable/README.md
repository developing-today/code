# Research Supplement: Rust `std::task::Waker` & `RawWakerVTable` -- Wakeup Guarantees & Thread Safety

- **Batch**: `21513-b111` (`code-producer-seat`)
- **Track / Cells**: Track D (`D145`-`D147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the wakeup ordering guarantees, `clone_from`/`will_wake` deduplication, and `RawWakerVTable` thread-safety contracts from the [Rust Standard Library Documentation: `std::task::Waker`](https://doc.rust-lang.org/std/task/struct.Waker.html) and [`std::task::RawWakerVTable`](https://doc.rust-lang.org/std/task/struct.RawWakerVTable.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Happens-Before Wakeup Guarantee & Coalescing

- **`Waker::wake(self)` & `Waker::wake_by_ref(&self)`**: As long as the executor keeps running and the task is not finished, each invocation of `wake()` or `wake_by_ref()` is guaranteed to be followed by at least one `Future::poll()` of the associated task such that `wake()` **happens-before** the beginning of `poll()`.
- **Wakeup Coalescing**: Multiple wake-ups may be coalesced by the executor into a single `poll()` invocation; calling `wake()` does not guarantee yielding to competing tasks before the current task is polled again.
- **Owned vs Borrowed Wake**: `wake_by_ref(&self)` wakes the task without consuming the `Waker` and should be preferred over `waker.clone().wake()`.

### 2.2 Avoiding Redundant Clones (`clone_from` & `will_wake`)

- **`waker.clone_from(cx.waker())`**: Preferred over `*waker = cx.waker().clone()` inside `Future::poll()`, because `Waker::clone_from` checks `self.will_wake(source)` first and skips cloning (avoiding atomic refcount churn) when both wakers already target the same task.
- **`will_wake(&self, other: &Waker) -> bool`**: Best-effort check; returning `true` guarantees both wakers awaken the same task, while `false` may be conservative.

### 2.3 `RawWakerVTable` Thread-Safety & Function-Pointer Equality Caveat

- **Mandatory Thread Safety**: Even though `RawWaker` itself is `!Send + !Sync`, `Waker` implements `Clone + Send + Sync`. Therefore, all four `RawWakerVTable` functions (`clone`, `wake`, `wake_by_ref`, `drop`) MUST be thread-safe (for example, using atomic reference counting rather than `Rc`) whenever constructing a `Waker`.
- **Resource Ownership**: `wake` MUST release resources associated with the consumed `RawWaker` instance, whereas `wake_by_ref` MUST NOT consume the data pointer.
- **Unreliable VTable Equality**: Comparing `RawWakerVTable` values via `PartialEq` compares function pointers, which can compare unequal across codegen units or equal if identical functions are deduplicated.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                        | Guardrail                                                                                                                       |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Atomic refcount contention on repeated `Poll::Pending` | Custom `Future::poll` unconditionally executes `*stored = cx.waker().clone()` on every poll                       | Update stored wakers via `stored.clone_from(cx.waker())` so identical wakers skip cloning                                       |
| Data race or UB in custom executor `RawWakerVTable`    | Using non-atomic reference counting (`Rc`) behind a `Waker` sent to another thread                                | Use `Arc` + safe `std::task::Wake` trait where allocation is acceptable, or strictly atomic refcounting inside `RawWakerVTable` |
| Lost wakeup when returning `Poll::Pending`             | Checking readiness after registering the old waker or forgetting to update the waker when a future migrates tasks | Always register/refresh `cx.waker()` before returning `Poll::Pending`                                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`std::task::Waker` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/task/struct.Waker.html)
- [`std::task::RawWakerVTable` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/task/struct.RawWakerVTable.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Atomic refcount contention on repeated `Poll::Pending` | Custom `Future::poll` unconditionally executes `*stored = cx.waker().clone()` on every poll | Update stored wakers via `stored.clone_from(cx.waker())` so identical wakers skip cloning |
  | Data race or UB in custom executor `RawWakerVTable` | Using non-atomic reference counting (`Rc`) behind a `Waker` sent to another thread | Use `Arc` + safe `std::task::Wake` trait where allocation is acceptable, or strictly atomic refcounting inside `RawWakerVTable` |
  | Lost wakeup when returning `Poll::Pending` | Checking readiness after registering the old waker or forgetting to update the waker when a future migrates tasks | Always register/refresh `cx.waker()` before returning `Poll::Pending` |
