# Deterministic Simulation Testing (DST) in Rust (`turmoil`, `madsim` & Async Fault Injection)

- **Slug**: `deterministic-simulation-testing-rust-turmoil-madsim`
- **Category**: `topics-concepts`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [DST Tooling Landscape (`turmoil`, `madsim`, `shuttle`, Antithesis)](../software-tools/antithesis-turmoil-madsim-dst-tooling.md)
  - [Testing Doctrine: Property-Based & Model-Based Testing](../crosscutting/testing-doctrine-pbt-mbt.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## 1. Executive Summary

Distributed consensus protocols, local-first sync engines, and multiplayer rollback stacks fail at the rarest intersections of network partitions, asymmetric packet drops, clock skew, and mid-write power loss. **Deterministic Simulation Testing (DST)**—pioneered by FoundationDB and TigerBeetle—replaces nondeterministic OS threads, wall clocks, sockets, and disks with a **single-threaded, seed-driven virtualized runtime**. Every failure found in hours of fuzzing reproduces 100% identically on any developer laptop from a single 64-bit RNG seed.

In Rust's async ecosystem, **`tokio-rs/turmoil`** (now expanded into `turmoil-net`, `turmoil-fs`, and `turmoil-io-uring`) and **`madsim`** make DST practical for real Tokio-based services without rewriting the entire application ([tokio-rs/turmoil](https://github.com/tokio-rs/turmoil), [S2.dev DST for Async Rust](https://s2.dev/blog/dst)).

## 2. The Four Sources of Nondeterminism to Tame

As documented in S2.dev's production Tokio DST engineering report ([Deterministic Simulation Testing for Async Rust](https://s2.dev/blog/dst)):

1. **Execution**: Run all simulated hosts inside a **single OS thread** so OS thread-scheduler jitter cannot reorder task polls.
2. **Entropy**: Route all randomness—including Tokio's internal `tokio::select!` branch-selection RNG and `HashMap` `RandomState` hashers—through a single seeded PRNG.
3. **Time**: Ban physical wall clocks (`SystemTime::now()`, `Instant::now()`); route timers and `clock_gettime` through the simulator's virtual clock so 24 hours of lease expirations execute in milliseconds.
4. **I/O (Network + Disk)**: Intercept every socket and filesystem call so the simulator can inject deterministic "hardship": packet latency, reordering, drops, asymmetric partitions, host crashes, and torn disk writes.

### `turmoil` Crate Family Architecture

Per [`tokio-rs/turmoil`](https://github.com/tokio-rs/turmoil), Turmoil now decomposes deterministic I/O into four MIT-licensed crates:

- **`turmoil`**: Core multi-host single-threaded simulation orchestrator with manual or seeded-RNG fault injection.
- **`turmoil-net`**: Drop-in deterministic replacement for `tokio::net` TCP/UDP sockets.
- **`turmoil-fs`**: Drop-in deterministic replacement for `std::fs` / `tokio::fs` supporting crash/torn-write simulation.
- **`turmoil-io-uring`**: Deterministic simulated `io_uring` (with an optional `fs` feature wiring into `turmoil-fs`).

## 3. Production Validation & CI Determinism Meta-Tests

- **Real-World Bug Yield**: S2.dev reported **17 notable bugs** caught by their Turmoil + MadSim Tokio DST suite, ranging from subtle external API semantics and internal protocol edge cases to deadlocks ([S2.dev DST](https://s2.dev/blog/dst)).
- **The Determinism Meta-Test**: Because a single accidental `std::collections::HashMap::new()` or unintercepted `Instant::now()` silently breaks seed reproducibility, S2.dev enforces a **CI meta-test** that runs the same seed twice and asserts byte-for-byte equality of `TRACE`-level simulation logs across runs (and across Linux CI vs. macOS developer laptops).

## 4. Failure Modes & Practical Trade-Offs

| Pitfall                     | Root Cause                                                                      | Mitigation                                                                                         |
| --------------------------- | ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| **Silent Seed Drift**       | Third-party crate calls `getrandom`, `SystemTime`, or default `RandomState`     | Run dual-run `TRACE`-log equality meta-test in CI; use `BTreeMap` or fixed-seed `ahash`/`foldhash` |
| **Mocked-Away Real Bugs**   | Over-simplified fake filesystem misses `fsync` directory-entry durability rules | Use `turmoil-fs` / `turmoil-io-uring` torn-write & power-loss models                               |
| **Slow Shrink / Debugging** | Failing seed triggers after 50,000 virtual ticks                                | Emit structured event traces + invariant assertions at every step; pair with `proptest` / `bolero` |
| **C/FFI Dependencies**      | Embedded SQLite/libSQL or C crypto libraries bypass Rust I/O shims              | Use custom SQLite VFS shims or isolate FFI behind deterministic host traits                        |

## 5. Cross-Platform, Wasm & Edge Implications

- **Identical Core for `id-sim-sdk` & Wasm**: Because DST forces all I/O, time, and randomness behind explicit traits/adapters, the exact same Rust core that passes deterministic simulation in `turmoil` compiles cleanly to `wasm32` (Cloudflare Workers / browser) and native Android/Linux without OS-specific `#[cfg]` spaghetti.
- **Protocol Verification Before Fleet Rollout**: Multi-node sync, Raft/lease failover, and offline-revalidation state machines can be stress-tested across thousands of simulated network partitions in seconds of CPU time before touching bare-metal `Fleet` nodes.

## 6. Concrete Relevance to `developing-today/code`

- **`id-sim-sdk` & Sync Protocol Testing**: Adopt `turmoil` (`turmoil-net` + `turmoil-fs`) alongside our existing property-based testing doctrine ([Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)) for `id` sync, `id-wants-protocol`, and `Super` conflict-resolution tests.
- **CI Determinism Meta-Test**: Add a lightweight CI gate that executes a fixed-seed simulation twice and diffs `TRACE` output so nondeterminism regressions (e.g., `HashMap` iteration order or wall-clock leaks) are caught immediately on PRs.

## 7. Primary Citations

- GitHub (`tokio-rs/turmoil`), [Turmoil — Deterministic Simulation Testing (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`)](https://github.com/tokio-rs/turmoil)
- S2.dev Engineering Blog (Apr 2, 2025), [Deterministic Simulation Testing for Async Rust (Turmoil + MadSim + CI Meta-Test)](https://s2.dev/blog/dst)
- GitHub (`ivanyu`), [Awesome Deterministic Simulation Testing (MadSim, MadRaft, Turmoil)](https://github.com/ivanyu/awesome-deterministic-simulation-testing)
