# Rust Deterministic Simulation Testing (2025–2026): `tokio-rs/turmoil 0.7.2` (`turmoil-fs` & `turmoil-io-uring`), `madsim` Fork Tax, and `Moonpool 0.9` for `id`, `fleet`, and `super`

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program Alignment**: Research Library (`#20785`), `id`, `fleet`, `super`, `launchpad`
- **Audit Date**: 2026-12-28
- **Status**: Active reference (single-threaded deterministic network, disk & cluster simulation for async Rust)

## Executive Summary

Single-node concurrency checkers (`shuttle`, `loom`) test thread/task interleavings inside one process, but distributed systems like `id` (Iroh/P2P sync), `fleet`, and `super` fail most catastrophically across **network partitions, asymmetric drops, TCP flow-control stalls, clock skew, node crashes, and torn disk writes**. Deterministic Simulation Testing (**DST**)—pioneered by FoundationDB and TigerBeetle—compresses an entire multi-host cluster into a single-threaded, RNG-seeded event loop so any failure can be replayed identically from one seed.

Across 2025–2026, Rust DST matured along three distinct architectural paths:

1. **`tokio-rs/turmoil` (`v0.6.5` → `v0.7.2`, Apr 2026 + late-2026 crate split, MIT, 1.4k stars)**: Dropped its experimental disclaimer in `v0.7.2` (`#268`) and expanded from a TCP/UDP network simulator into a modular crate family: **`turmoil-net`** (drop-in `tokio::net`), **`turmoil-fs`** (drop-in `std::fs`/`tokio::fs` with crash-consistency & `O_DIRECT` buffer-alignment enforcement), and **`turmoil-io-uring`** (deterministic simulated `io_uring` wired to `turmoil-fs`).
2. **`madsim-rs/madsim` (Apache-2.0, 1.2k stars)**: Replaces `tokio`, `getrandom`, `quanta`, `sqlx`, and `rust-postgres` transparently via `[patch.crates-io]` forks so application code needs minimal shims—but carries a **heavy upstream fork-maintenance tax** (its `tokio` fork has not tracked modern Tokio `1.48–1.55` releases, and simulated filesystem support `#28` remains open).
3. **Explicit-Trait Simulators (`Moonpool 0.9`, Dec 2026)**: Rather than hiding simulation underneath Tokio's ambient globals, newer frameworks like [`Moonpool 0.9`](https://pierrezemb.fr/posts/moonpool-0-9/) push explicit simulation traits (time, RNG, network, disk) directly through application boundaries—trading up-front trait plumbing for strict determinism guarantees.

## Comparative Matrix: `turmoil 0.7.2` vs. `madsim` vs. `Moonpool 0.9`

| Dimension                           | `tokio-rs/turmoil 0.7.2`                                                                                                                                     | `madsim-rs/madsim`                                                                                  | `Moonpool 0.9` (Dec 2026)                                                    |
| :---------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| **Integration Strategy**            | Thin `cfg`-swapped shims (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`) on standard Tokio                                                                 | `[patch.crates-io]` forks of `tokio`, `getrandom`, `quanta`, `sqlx`, `rust-postgres`                | Explicit simulation traits (FoundationDB-style DI, no hidden Tokio patching) |
| **Simulated Fault Surface**         | TCP flow control & `RST`, UDP multicast/broadcast, one-way partitions, in-flight faults, crash-consistent FS (`O_DIRECT`, torn writes), `io_uring`, barriers | Deterministic async RPC/network, partitions, node restarts, deterministic `getrandom`               | Explicit network/time/storage simulation traits                              |
| **Tokio Version Compatibility**     | Tracks upstream Tokio directly (`world rng` seeds Tokio in `0.7.0+`)                                                                                         | **High fork lag** (`madsim-rs/tokio` last updated Jul 2024; `time::advance` signature drift `#262`) | Independent of Tokio internal patches                                        |
| **Transitive Non-Determinism Risk** | Moderate — third-party crates calling `getrandom`, `HashMap::new()`, or `clock_gettime` leak entropy unless intercepted ([S2.dev](https://s2.dev/blog/dst))  | Lower for patched crates, but `std::collections::HashSet` still non-deterministic (`#240`)          | Low inside trait-bounded code; still requires seeded map hashers             |
| **License & Activity**              | **MIT**; active 2025–2026 cadence (`v0.7.2` Apr 2026 + `turmoil-io-uring` workspace)                                                                         | **Apache-2.0**; slowed maintenance (Feb 2026 last core update; open `#262`, `#259`, `#28`)          | Open-source; active Dec 2026 (`0.9` milestone)                               |

## Deep Dive 1: `tokio-rs/turmoil` (`v0.6.5` → `v0.7.2` & Late-2026 Workspace)

Per [tokio-rs/turmoil Releases](https://github.com/tokio-rs/turmoil/releases) and [GitHub README](https://github.com/tokio-rs/turmoil) ([crates.io `turmoil 0.7.2`](https://crates.io/crates/turmoil), 6.9K SLoC, MIT), Turmoil evolved substantially across 2025–2026:

1. **`v0.6.6` (Mar 10, 2025)**: Added UDP multicast & broadcast simulation (`#224`, `#226`), synchronized `sim_elapsed()` host clocks after node restarts (`#216`), and updated the Axum example to `0.8`.
2. **`v0.7.0` (Nov 3, 2025)**: Seeded Tokio's internal scheduler RNG directly from Turmoil's world RNG (`#245`) so `tokio::select!` branch selection is deterministic, dropped `prost` from build dependencies (`#238`), and added a multi-node cluster simulation example (`#233`).
3. **`v0.7.1` (Jan 29, 2026)**: Introduced **simulated filesystem durability (`unstable-fs`, `Builder::fs_sync_probability()`)** for testing crash recovery and un-synced writes, **`unstable-barriers`** for deterministic code-point synchronization hooks (`#250`, `#254`), `turmoil::net::lookup_host` (`#257`), `since_epoch()` logical time (`#249`), network faults affecting in-flight packets (`#252`), and `rand 0.9` (`#215`).
4. **`v0.7.2` (Apr 24, 2026)**: Added **end-to-end TCP flow control** (`#265`), TCP `RST` delivery when dropping a `TcpStream` with unread bytes (`#269`), **`O_DIRECT` buffer alignment enforcement** in the simulated filesystem (`#266`), dropped `parking_lot` from Tokio features (`#267`), and removed the experimental disclaimer (`#268`).
5. **Modular Crate Split (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`)**: Separating the socket stack, filesystem, and a new **deterministic `io_uring` simulator (`turmoil-io-uring`)** lets storage engines and completion-I/O runtimes test disk+network crash recovery deterministically without rewriting against a custom runtime.

## Deep Dive 2: Production Determinism Pitfalls & the S2.dev Meta-Test Pattern

In April 2025, [S2.dev](https://s2.dev/blog/dst) published a candid production report on running Turmoil over a Tokio-based distributed storage engine—revealing why **Turmoil alone does not guarantee cross-machine determinism**:

- **Hidden Entropy in Transitive Crates**: Even when application code uses Turmoil's RNG and logical clock, HTTP/TLS/logging dependencies still invoke OS `clock_gettime` (for timestamps) and `std::collections::HashMap`'s randomized `RandomState`.
- **The Fix**: S2 statically overrode `getrandom` (via `set_rng()`) and intercepted `clock_gettime` under a scoped `SimClocksGuard`, achieving byte-identical wire conformity between Linux CI and developer Macs.
- **The Determinism Meta-Test**: S2 added a CI meta-test that runs the **exact same seed twice** and diffs `TRACE`-level logs—immediately catching any new dependency or `HashMap` that leaks non-determinism. Their DST suite uncovered **17 notable bugs** across external APIs, internal protocols, and deadlocks.

## Deep Dive 3: `madsim` Fork Tax vs. `Turmoil`

[`madsim-rs/madsim`](https://github.com/madsim-rs) pioneered transparent Tokio simulation via `[patch.crates-io]` forks (`madsim-tokio`, `madsim-getrandom`, `madsim-sqlx`). However, its [2025–2026 issue tracker](https://github.com/madsim-rs/madsim/issues) exposes the structural cost of maintaining a forked async runtime:

- `madsim-rs/tokio` lagged behind upstream Tokio `1.48–1.55`, leading to API drift such as `madsim-tokio`'s `time::advance` remaining synchronous while upstream Tokio's is `async` (`#262`, Nov 2026).
- `std::collections::HashSet` remained non-deterministic across repeated simulation runs (`#240`), `reset_node` exhibited bugs (`#234`), and simulated filesystem support (`#28`) stayed unimplemented—whereas `turmoil 0.7.2` now ships `turmoil-fs` and `turmoil-io-uring` on top of unmodified upstream Tokio.

## Cross-Platform, Wasm & Android Implications

- **Linux CI + macOS Dev Parity**: Running Turmoil single-threaded inside `cargo-nextest` (process-per-test isolation) ensures `clock_gettime`/global-RNG overrides never bleed between tests and makes Linux CI failures replayable verbatim on developer machines.
- **Android (`id`) & Wasm**: Pure-Rust sync/protocol state machines tested under Turmoil (`turmoil-net` + `turmoil-fs`) on host CI verify partition recovery, reconnect storms, and torn SQLite/WAL crash states before shipping to Android or `wasm32-wasip2`.

## Actionable Recommendations for `developing-today/code` (`id`, `fleet`, `super`)

1. **Standardize on `turmoil 0.7.2+` (Not `madsim`) for Multi-Node Tokio DST**: Adopt `turmoil-net` and `turmoil-fs` behind a `--cfg turmoil` facade for `fleet` cluster coordination, `super` RPC/replication tests, and `id` multi-peer sync harnesses—avoiding `madsim`'s Tokio fork lag while staying aligned with Tokio `1.51`/`1.53` LTS.
2. **Add an S2-Style CI Determinism Meta-Test Under `cargo-nextest`**: Run a fixed seed twice per PR and diff structured `TRACE` logs so any accidental `SystemTime::now()`, unseeded `HashMap`, or unshimmed socket fails CI immediately.
3. **Exercise `turmoil-fs` `fs_sync_probability()` & `O_DIRECT` Checks on Storage Crates**: Use `turmoil 0.7.2`'s crash-consistency simulation to test WAL/snapshot recovery and torn writes on `id` local stores and `fleet` state directories.
4. **Watch `turmoil-io-uring` for Completion-I/O Runtimes**: If `fleet` adopts `compio` or `tokio-uring` storage paths, `turmoil-io-uring` provides a direct deterministic test harness without leaving the Turmoil ecosystem.

## Related Research Catalog Entries

- [Tokio 1.48 to 1.55.0 (2025–2026): `LocalRuntime`, `wasm32-wasip2`, `io_uring`, LIFO Revert, Waker Panic Hardening & LTS Policy for `id` and `fleet`](./tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md)
- [Rust Completion I/O (2026): `compio`, `monoio`, `tokio-uring`, Thread-per-Core, Iggy Tail Latency & HTTP Arena Trade-Offs](./rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md)
- [cargo-nextest 0.9.152: Process Isolation, Record/Replay, Perfetto & RUSTSEC-2026-0412](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [Rust Fuzzing (2025–2026): LibAFL 0.16.1, Bolero 0.13.7, `cargo-fuzz` & Kani Unified Harnesses for `id`, `fleet` & Roc](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)
- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing, Provenance & Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- [Verus vs. Kani & Miri for `id`, `fleet` & Roc Runtime Safety](./verus-vs-kani-and-miri-for-id-fleet-and-roc-runtime-safety-2026.md)
