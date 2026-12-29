# Rust Concurrency Testing (2025–2026): `awslabs/shuttle 0.9.12` (PCT & `shuttle-tokio`), `tokio-rs/loom 0.7.3` C11 Model Gaps, and `Miri + GenMC` Convergence for `id`, `fleet`, and Roc Runtime

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program Alignment**: Research Library (`#20785`), `id`, `fleet`, `super`, `launchpad`, Roc runtime internals
- **Audit Date**: 2026-12-28
- **Status**: Active reference (deterministic & probabilistic Rust concurrency testing)

## Executive Summary

Rust's type system prevents data races in safe code, but it does **not** prevent deadlocks, lost async wakeups, livelocks, lock-order inversions, or weak-memory-ordering bugs inside `unsafe` lock-free primitives. In 2025–2026, Rust concurrency testing splits cleanly into three complementary tiers that map directly onto `developing-today/code`'s verification pipeline alongside Miri, Kani, Verus, and `cargo-nextest`:

1. **`awslabs/shuttle` (`v0.9.0` → `v0.9.12`, Dec 2026, Apache-2.0)** — Randomized & Probabilistic Concurrency Testing (**PCT**) built originally for Amazon S3 ShardStore. Unlike exhaustive model checkers, Shuttle scales to multi-task **async Tokio** systems (`shuttle-tokio`) and large integration tests. Late-2026 `0.9.12` delivers critical realism and soundness upgrades: raising default task stacks from 60 KiB to **2 MiB** (`#461`), consuming task wakes on poll start to stop hiding Tokio lost-wakeup deadlocks (`#478`), fixing four `thread::scope` soundness/deadlock bugs (`#448`/`#449`/`#451`), and patching safe-code UB in `OwnedRwLockWriteGuard::downgrade` (`#468`) and `OnceCell` (`#469`).
2. **`tokio-rs/loom` (`v0.7.2` → `v0.7.3`, Nov 2026, MIT)** — Exhaustive bounded concurrency model checker under the C11 memory model with DPOR state reduction. Ideal for small, tight **lock-free atomic data structures** (2–4 threads, handful of atomic ops), but explicitly **neither sound nor complete** on the full C11 memory model (`SeqCst` loads/stores degrade to `AcqRel` false alarms; load buffering is unexplored) and carries active 2025–2026 gaps (`thread::scope` missing `#396`, no native Tokio runtime `#408`, and open `SeqCst` fence / `unsync_load` / `try_lock` edge-case issues).
3. **`Miri + GenMC` & `RustMC` (2025–2026 Research Frontier)** — Stateless model checking integrated directly into Miri (ETH Zürich MSc thesis, Sept 2025; highlighted by Ralf Jung in Dec 2025 alongside the POPL 2026 Miri paper) and `RustMC` (`arXiv:2502.06293`) point toward **zero-shim concurrency verification** that catches both concurrency interleavings and Rust Undefined Behavior (Tree Borrows, provenance, alignment) without rewriting code against `loom::sync::*` or `shuttle::sync::*`. As of late 2026, `Miri + GenMC` remains experimental and requires a custom Miri build, making `shuttle` + `loom` the production baseline today.

## Comparative Matrix: `shuttle 0.9.12` vs. `loom 0.7.3` vs. `Miri + GenMC`

| Dimension                 | `awslabs/shuttle 0.9.12`                                                                                  | `tokio-rs/loom 0.7.3`                                                                                                           | `Miri + GenMC` (2025–2026 Experimental)                                                     |
| :------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------ |
| **Algorithm**             | Randomized scheduling & **PCT** (Probabilistic Concurrency Testing) with reproducible schedule seeds      | Bounded exhaustive exploration with DPOR / CDSChecker-inspired state reduction                                                  | Stateless model checking (GenMC) coupled with Miri MIR interpreter                          |
| **Primary Sweet Spot**    | Multi-actor async services (`shuttle-tokio`), channels, mutexes, `thread::scope`, protocol state machines | Small lock-free/wait-free atomic structures (queues, arcs, spinlocks, custom wakers)                                            | Unmodified Rust crates needing both weak-memory concurrency + full UB (Tree Borrows) checks |
| **Memory Model Fidelity** | Sequential consistency over explicit scheduling points (no weak-memory reordering simulation)             | Partial C11 memory model (`Acquire`/`Release`/`Relaxed` + `fence(SeqCst)`); `SeqCst` ops treated as `AcqRel`; no load buffering | Full weak-memory model checking (GenMC) + full Rust UB semantics (Miri)                     |
| **Code Instrumentation**  | Requires `cfg(shuttle)` shims (`shuttle::sync`, `shuttle::thread`, `shuttle-tokio`)                       | Requires `cfg(loom)` shims (`loom::sync`, `loom::thread`, `loom::cell::UnsafeCell`)                                             | **Zero-shim** (runs standard `std::sync` / `core::sync::atomic` directly)                   |
| **Tokio / Async Support** | First-class (`shuttle-tokio`, wake-on-poll parity in `0.9.12`, deterministic collections)                 | Minimal (`loom::future::block_on`; no native Tokio runtime, `tokio-rs/loom#408`)                                                | Experimental; full Tokio async runtime too heavy for exhaustive MIR exploration             |
| **License & Maturity**    | **Apache-2.0**; active late-2026 cadence (`0.9.12`, Dec 11, 2026; 3.35M+ recent crates.io downloads)      | **MIT**; mature but slow-moving (`0.7.3`, Nov 2026, MSRV 1.73.0, 5.4K SLoC)                                                     | Dual MIT/Apache-2.0 (Rustc/Miri) + GenMC; custom build required, slow                       |

## Deep Dive 1: `awslabs/shuttle` (`v0.9.0` → `v0.9.12`, Dec 2026)

Created at AWS to test Amazon S3 ShardStore ([awslabs/shuttle README](https://github.com/awslabs/shuttle/blob/main/README.md)), Shuttle intercepts thread and async task scheduling points and drives them with a controllable scheduler—most notably **PCT (Probabilistic Concurrency Testing)**, which provides probabilistic guarantees for finding bugs of bounded "bug depth" $d$ in polynomial rather than exponential iterations ([crates.io `shuttle 0.9.12`](https://crates.io/crates/shuttle/range/%5E0.9.9)).

### Key Technical Milestones in Late-2026 `0.9.12`

Per the [awslabs/shuttle Releases](https://github.com/awslabs/shuttle/releases) changelog, `0.9.12` resolves several subtle false-negative and crash modes that previously bit production async Rust suites:

1. **2 MiB Default Task Stacks (`#461`)**: Shuttle previously defaulted to 60 KiB task stacks, causing tasks constructing large structs or futures on the stack to abort with a silent `SIGSEGV` and no panic message. Default stacks are now **2 MiB** (matching `std::thread::spawn` and Tokio worker threads) backed by lazily committed virtual address space, and `shuttle-tokio`'s test macro no longer overrides to 960 KiB.
2. **Wake-on-Poll Tokio Parity (`#478`)**: A task's wake notification is now consumed when `poll` **starts**, matching Tokio's actual runtime behavior. Previously, a wake arriving before `poll` persisted if `poll` returned `Pending`, granting an extra spurious poll that masked real **lost-wakeup deadlocks**. _Operational caveat_: recorded schedules from earlier Shuttle versions may fail to replay on `0.9.12+`.
3. **`thread::scope` Soundness & Vector-Clock Joins (`#448`, `#449`, `#451`)**: Fixes four `thread::scope` bugs: premature owner wakeup by the last scoped thread, dropping borrowed thread results after scope exit, joining thread vector clocks at scope termination, and waiting on scoped threads before unwinding panics (correctly flagging forgotten handles as deadlocks).
4. **Channel Disconnects, Lock Soundness & Safe-UB Fixes**:
   - Takes an explicit scheduling point before dropping `std::sync::mpsc` `Receiver` or last `Sender`/`SyncSender` (`#420`), exposing `Empty` races between final send and disconnect.
   - Tightens `shuttle-std`'s `RwLock<T>: Sync` bound to `T: Send + Sync` (`#465`), fixes `RwLock::try_read` permit leaks (`#466`), and adds `is_poisoned()` (`#426`).
   - Fixes safe-code UB in `shuttle-tokio`'s `OwnedRwLockWriteGuard::downgrade` (use-after-free / double-drop if a tracing subscriber panicked, `#468`) and `OnceCell::get_or_init`/`get_or_try_init` (`#469`), scopes `trigger_timeouts` to a single execution instead of leaking via thread-local (`#421`), and switches `deterministic_collections` deserialization of `HashMap`/`HashSet` to the deterministic hasher (`#416`).

## Deep Dive 2: `tokio-rs/loom` (`v0.7.3`, Nov 2026) & C11 Model Boundaries

[`tokio-rs/loom`](https://crates.io/crates/loom) (`v0.7.3`, Nov 2026, MIT, MSRV `1.73.0`, 5.4K SLoC) remains the standard tool for exhaustively checking small lock-free Rust primitives (e.g., custom `AtomicUsize` state machines, intrusive lists, custom `Waker` slots). However, its own documentation and [2025–2026 GitHub issue tracker](https://github.com/tokio-rs/loom/issues) highlight strict boundaries that teams must respect:

- **Explicitly Documented Model Limits (Verified Upstream)**:
  - `SeqCst` atomic accesses (`load`, `store`, RMW) are modeled as `AcqRel`, imposing weaker synchronization than hardware/C11 and producing **false positives** (not complete), though `fence(SeqCst)` is supported.
  - **Load buffering** executions allowed by C11 are not explored, meaning passing Loom does **not** prove absence of all C11 weak-memory bugs (not sound).
- **2025–2026 Open Edge Cases & API Gaps**:
  - **API Coverage**: Missing `thread::scope()` (`#396`), `RwLockWriteGuard::downgrade` (`#397`), `Condvar::wait_while` (`#393`), and native Tokio integration (`#408`).
  - **Exploration & Soundness Bugs**: Open late-2026 reports include a `SeqCst` fence false positive (`#437`), false-positive `unsync_load` vs. RMW release sync (`#433`), unexplored sequential execution without a preemption bound (`#432`), missed `UnsafeCell` race when published by the final atomic inside `with_mut` (`#431`), unexplored `try_lock` inside another thread's lock hold (`#426`), `Mutex` RMW synchronization gap (`#424`), and `Arc::into_raw` memory leak (`#443`).
- **Takeaway**: Keep Loom tests small (<= 3–4 threads, bounded preemption `LOOM_MAX_PREEMPTIONS=2..3`), treat Loom as a targeted **atomic-ordering unit verifier**, and never rely on it for full async application workflows or general UB detection.

## Deep Dive 3: `Miri + GenMC` & `RustMC` (Zero-Shim Future)

Both `loom` and `shuttle` require invasive `cfg` type aliasing (`loom::sync::*` / `shuttle::sync::*`) and do not verify full Rust aliasing/provenance UB. Two 2025–2026 research milestones address this gap:

- **`Miri + GenMC`**: Patrick Muntwiler's ETH Zürich MSc thesis (_Marrying Miri and GenMC_, Sept 2025, [PDF](https://ethz.ch/content/dam/ethz/special-interest/infk/inst-pls/arv-dam/documents/masters-theses/muntwiler-msc-thesis.pdf)) and Ralf Jung's [December 22, 2025 Miri update](https://www.ralfj.de/blog/2025/12/22/miri.html) (alongside the POPL 2026 Miri paper) demonstrate coupling Miri's full UB checker with GenMC's optimal stateless model checker. Because Miri interprets MIR directly, code uses standard `std::sync::atomic` with zero shims. As of late 2026, it remains experimental, slow, and requires a custom Miri build—worth tracking for 2027 CI adoption rather than replacing Shuttle/Loom today.
- **`RustMC`** ([arXiv:2502.06293](https://arxiv.org/pdf/2502.06293)): Automated model checking for concurrent Rust evaluated directly against `tokio-rs/loom/tests`, reinforcing the broader push toward automated verification of real-world concurrent Rust without manual shim rewrites.

## Cross-Platform, Wasm & Android Implications

- **Android (`id` / `fleet` clients)**: Both `shuttle` and `loom` run on host Linux/macOS CI targets (`x86_64`/`aarch64`), testing shared pure-Rust state machines, sync engines, and Tokio task graphs before cross-compiling to `aarch64-linux-android`—catching ARM64 weak-memory (`Acquire`/`Release`) bugs via Loom and async cancellation/lost-wakeup deadlocks via Shuttle far earlier than on-device testing.
- **Wasm (`wasm32-wasip2` / browser)**: Single-threaded Wasm executors still suffer from async re-entrancy, channel disconnect races, and lost wakeups; `shuttle-tokio` with `0.9.12`'s wake-on-poll semantics catches these deterministically on host CI even when the production target is single-threaded Wasm.

## Actionable Recommendations for `developing-today/code` (`id`, `fleet`, `super`, Roc)

1. **Adopt `shuttle 0.9.12` (`shuttle-tokio`) for `id` & `fleet` Async State Machines**: Add an opt-in `--cfg shuttle` test profile under `cargo-nextest` for `id`'s Iroh/CRDT sync tasks, cancellation paths, and `fleet` worker queues—leveraging `0.9.12`'s wake-on-poll parity (`#478`), 2 MiB stacks (`#461`), and deterministic `HashMap`/`HashSet` deserialization (`#416`). Persist failing Shuttle seeds in CI logs for one-command local replay.
2. **Scope `loom 0.7.3` Strictly to `unsafe` Lock-Free Primitives & Roc Runtime Atomics**: Use Loom only on isolated `unsafe` atomic primitives (e.g., refcount/slab/queue kernels or Roc host-ABI lock-free buffers) with explicit `LOOM_MAX_PREEMPTIONS` bounds, paired with Miri Tree Borrows for aliasing UB.
3. **Avoid Mixing Non-Shimmed Sync Primitives Inside Model Tests**: Both Loom (`#407`) and Shuttle break determinism or produce impossible schedules if an unshimmed `std::sync::Mutex` or `parking_lot` lock hides inside a dependency; gate internal sync imports behind a thin `crate::sync` module.
4. **Track `Miri + GenMC` Upstream Stabilization**: Re-evaluate `Miri + GenMC` on a 6-month cadence as a future zero-shim replacement for `loom` on `unsafe` atomic crates.

## Related Research Catalog Entries

- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing, Provenance & Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- [Verus vs. Kani & Miri for `id`, `fleet` & Roc Runtime Safety](./verus-vs-kani-and-miri-for-id-fleet-and-roc-runtime-safety-2026.md)
- [Kani Rust Verifier (ASE 2026): CBMC Contracts, Loop Invariants & `std` Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
- [Tokio 1.48 to 1.55.0 (2025–2026): `LocalRuntime`, `wasm32-wasip2`, `io_uring`, LIFO Revert, Waker Panic Hardening & LTS Policy for `id` and `fleet`](./tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md)
- [cargo-nextest 0.9.152: Process Isolation, Record/Replay, Perfetto & RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [Rust Fuzzing (2025–2026): LibAFL 0.16.1, Bolero 0.13.7, `cargo-fuzz` & Kani Unified Harnesses for `id`, `fleet` & Roc](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)
