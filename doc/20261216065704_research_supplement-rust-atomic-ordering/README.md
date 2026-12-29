# Research Supplement: Rust `std::sync::atomic::Ordering` and the C++20 Memory Model (D316-D318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track D (`D316`-`D318`)
- **Batch / Seat**: `21513-b239` (`offset-producer-seat`)
- **Primary Sources**:
  - Rust Standard Library Documentation (`std::sync::atomic::Ordering`): https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html
  - Rust Internals Discussion on `SeqCst` vs. `Acquire`/`Release` Semantics: https://internals.rust-lang.org/t/idea-replace-seqcst-with-seqcst-acq-rel-acqrel/11028

## 1. C++20 Memory Model and `#[non_exhaustive]` Enum

Rust adopts the **C++20 atomic memory model** via `std::sync::atomic::Ordering`, a `#[non_exhaustive]` enum (requiring a wildcard `_` arm when matched exhaustively by downstream crates):

1. **`Ordering::Relaxed`** (`memory_order_relaxed`): Guarantees atomicity and a per-variable modification order only, imposing zero ordering constraints on surrounding memory accesses. Suitable for independent counters or statistics where no side-channel data publication occurs.
2. **`Ordering::Release`** (`memory_order_release`, store/RMW only): Prevents preceding reads and writes in the current thread from being reordered after the store. Pairs with an `Acquire` load of the same atomic variable in another thread to establish a happens-before edge. Note: using `Release` on a read-modify-write (RMW) operation leaves the load portion `Relaxed`.
3. **`Ordering::Acquire`** (`memory_order_acquire`, load/RMW only): Prevents subsequent reads and writes in the current thread from being reordered before the load, ensuring all writes made prior to a paired `Release` store are visible. Note: using `Acquire` on an RMW operation leaves the store portion `Relaxed`.
4. **`Ordering::AcqRel`** (`memory_order_acq_rel`, RMW only): Combines `Acquire` on the load and `Release` on the store; never performs `Relaxed` accesses. In `compare_exchange`, if the comparison fails and no store occurs, only `Acquire` (or the specified failure ordering) applies.
5. **`Ordering::SeqCst`** (`memory_order_seq_cst`): Acts like `Acquire` (load), `Release` (store), or `AcqRel` (RMW) while additionally guaranteeing a **single global total order** of all `SeqCst` operations observed consistently by every thread.

## 2. When `Acquire`/`Release` Suffices vs. When `SeqCst` Is Required

- **Single-flag publication**: When thread 1 writes payload data and publishes via `flag.store(true, Ordering::Release)` and thread 2 observes `flag.load(Ordering::Acquire)`, `Release`/`Acquire` is sufficient to guarantee full visibility of the payload without the global barrier cost of `SeqCst`.
- **Multi-variable consensus**: When two or more writer threads update two or more distinct atomic variables and readers must agree on a single global store order across those variables (such as Dekker's algorithm or certain lock-free queue state transitions), `Acquire`/`Release` is insufficient and `SeqCst` is required.

## 3. Spec-Gen Design Implications

1. **Default to standard sync primitives first**: Prefer `Mutex`, `RwLock`, or channels over raw atomics unless profiling proves lock-free atomics are required.
2. **Document every ordering pair**: Any spec introducing raw `std::sync::atomic` operations must explicitly name the paired `Release`/`Acquire` (or `SeqCst`) edges and justify every `Relaxed` access.
3. **Avoid `Release`-only or `Acquire`-only RMW surprises**: Clearly distinguish `AcqRel` from one-sided orderings on `fetch_add`/`compare_exchange` to avoid unintended `Relaxed` halves.
