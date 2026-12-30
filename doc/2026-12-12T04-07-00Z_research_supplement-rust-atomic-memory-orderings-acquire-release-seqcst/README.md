# Track D Supplement (D58-D60): Rust Atomic Memory Orderings (Relaxed, Acquire, Release, AcqRel, SeqCst)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Performance, Concurrency & Systems Runtime) -- `D58`, `D59`, `D60`
- **Created**: 2026-12-12T04:07:00Z

## 1. Scope & Motivation

Rust's `std::sync::atomic::Ordering` adopts the C++20 memory model to specify how
atomic loads, stores, and read-modify-write (RMW) operations synchronize non-atomic
memory across CPU cores. Choosing an overly weak ordering causes subtle, architecture-
dependent data races on ARM64 (`aarch64`) that never reproduce on x86-64, while
defaulting blindly to `SeqCst` on hot counters adds unnecessary hardware fence overhead.

## 2. `std::sync::atomic::Ordering` Reference (`D58`)

| Ordering      | C++20 Equivalent       | Synchronization Guarantee                                                                                       | Typical Use Case                                                       |
| ------------- | ---------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| **`Relaxed`** | `memory_order_relaxed` | Atomicity on the touched variable only; no cross-thread ordering of other memory                                | Monotonic telemetry counters, statistics, approximate metrics          |
| **`Release`** | `memory_order_release` | On a store, orders all preceding memory writes before any `Acquire` (or stronger) load that observes this value | Publishing initialized data or unlocking a spin/mutex guard            |
| **`Acquire`** | `memory_order_acquire` | On a load observing a `Release` store, orders all subsequent memory reads/writes after that store               | Consuming published data or acquiring a lock/flag                      |
| **`AcqRel`**  | `memory_order_acq_rel` | Combines `Acquire` on the load and `Release` on the store of an RMW op                                          | Reference-count decrements, compare-exchange state transitions         |
| **`SeqCst`**  | `memory_order_seq_cst` | Like `Acquire`/`Release`/`AcqRel` plus a single total order of all `SeqCst` ops visible to all threads          | Dekker-style cross-variable visibility invariants, default when unsure |

Primary reference:

- Rust Standard Library `std::sync::atomic::Ordering`: https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html

## 3. Subtle Pitfalls in Lock-Free Code (`D59`)

- **RMW Operations with `Release` Only**: Passing `Ordering::Release` to a combined
  load-and-store operation (such as `fetch_sub` or `compare_exchange`) makes the load
  half **`Relaxed`** -- use `Ordering::AcqRel` when both acquiring prior writes and
  publishing new writes are required.
- **`#[non_exhaustive]` Enum**: `std::sync::atomic::Ordering` is marked
  `#[non_exhaustive]`; any `match` on `Ordering` in generic helper code must include a
  wildcard arm.
- **x86-64 Masks Weak-Ordering Bugs**: x86-64's strong TSO memory model hides missing
  `Acquire`/`Release` pairs that fail on weakly ordered `aarch64` (Apple Silicon,
  Linux ARM64 servers).

## 4. Concurrency Guidelines for ID (`D60`)

1. **Use `Relaxed` Strictly for Independent Counters**: Reserve `Ordering::Relaxed`
   for isolated metrics/ID generators where no other memory depends on the atomic value.
2. **Pair `Release` Stores with `Acquire` Loads for Publication**: Whenever an atomic
   flag, index, or pointer publishes another buffer or struct, pair `Ordering::Release`
   on the writer with `Ordering::Acquire` on the reader.
3. **Default to `SeqCst` (or `parking_lot`/`std::sync`) for Multi-Variable Invariants**:
   If correctness depends on a global total order across two or more atomics, use
   `Ordering::SeqCst` (or prefer a standard mutex/channel) and verify custom lock-free
   code on `aarch64` or under Loom/Miri.
