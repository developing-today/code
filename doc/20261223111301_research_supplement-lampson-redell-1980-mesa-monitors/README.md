# Lampson & Redell (1980): Experience with Processes and Monitors in Mesa

- Story: `developing-today/code#21513` (Track A, cells `A787-A789`; parent `#18437`, epic `#20785`)
- Primary Source: Butler W. Lampson and David D. Redell, "Experience with Processes and Monitors in Mesa," _Communications of the ACM_, Vol. 23, No. 2, February 1980, pp. 105-117 (`https://dl.acm.org/doi/10.1145/358818.358824`)

## 1. Why Mesa Monitors Won Modern Concurrency

Hoare's original 1974 monitor formulation assumed **signal-and-urgent-wait**: when a thread calls `SIGNAL(c)`, the kernel immediately transfers the monitor lock and CPU to a waiting thread, guaranteeing the condition holds at the exact instant the waiter resumes. While mathematically neat, Hoare monitors are expensive to implement (requiring extra context switches) and fragile under interrupts, timeouts, and exception unwinding.

Lampson & Redell introduced **Mesa monitor semantics** (used today in POSIX `pthread_cond_t`, Java `synchronized`/`Object.wait`, Go `sync.Cond`, and Rust `std::sync::Condvar`):

- **`NOTIFY` is a hint (signal-and-continue)**: Calling `NOTIFY(c)` marks a waiting thread as runnable, while the notifier **keeps the monitor lock** and continues executing until it exits the monitor.
- **Mandatory `while` loop**: Because another thread may enter the monitor and invalidate the condition between `NOTIFY` and the waiter reacquiring the lock, waiters MUST always re-check the predicate in a loop:

```text
WHILE NOT condition DO WAIT(c);
```

This single trade-off drastically simplifies runtime implementation, tolerates spurious wakeups naturally, and eliminates wasted context switches when the notifier still has work to finish before releasing the lock.

## 2. Key Practical Extensions Introduced in Mesa

| Extension                       | Purpose                                                                                                                                                                                              |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`BROADCAST`**                 | Wakes _all_ threads waiting on a condition variable when multiple waiters may now be able to proceed (e.g., variable-sized memory allocator freeing a large block)                                   |
| **Timed `WAIT` (Timeouts)**     | Prevents indefinite hangs waiting for unreliable hardware or network peers by waking a waiter after a bounded interval                                                                               |
| **Abort / Exception Unwinding** | Ensures exiting a monitor via an exception still releases the monitor lock and restores invariants                                                                                                   |
| **Naked `NOTIFY`**              | Allows low-level interrupt handlers (which cannot block to acquire a monitor lock) to wake a handler thread waiting on a condition variable, paired with a wakeup-waiting flag to avoid lost wakeups |

## 3. Classic Traps Documented by Lampson & Redell

1. **Nested Monitor Calls**: If thread A acquires Monitor M1, calls into Monitor M2, and calls `WAIT` inside M2, only M2's lock is released -- **M1's lock remains held**. If the thread that would notify M2 needs M1 first, deadlock occurs immediately.
2. **Priority Inversion**: A low-priority thread holding a monitor lock can be preempted by a medium-priority thread, starving a high-priority thread waiting on the same monitor. Lampson & Redell identified priority inheritance (associating a monitor's priority with the highest-priority thread waiting on it) as the canonical mitigation.
3. **Lock Granularity**: Coarse global monitors serialize unrelated work; Mesa introduced **monitored records** (per-object locks) to scale concurrency across independent data structures.

## 4. Relevance to `developing-today/code`

Every `Condvar::wait_while` / `tokio::sync::Notify` / mutex hierarchy in `developing-today/code` directly inherits Mesa's invariants: always predicate-loop on wait, never hold an outer lock across an inner wait or `.await` point (nested monitor deadlock), and keep lock scope tight per object rather than global.
