# DST Tooling Landscape (`turmoil`, `madsim`, `shuttle`, Antithesis)

- **Slug**: `antithesis-turmoil-madsim-dst-tooling`
- **Category**: `software-tools`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [Deterministic Simulation Testing in Rust (`turmoil` & `madsim`)](../topics-concepts/deterministic-simulation-testing-rust-turmoil-madsim.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)
  - [Iroh P2P QUIC Networking](./iroh.md)
  - [Turso / libSQL](./turso-libsql.md)

## 1. Executive Summary & Positioning

**Deterministic Simulation Testing (DST)** replaces real wall-clock time, OS thread scheduling, network sockets, disk I/O, and entropy with a seeded, single-threaded (or deterministically scheduled) simulation so that rare distributed-systems Heisenbugs—split-brain partitions, partial WAL corruption, race conditions, and retry storms—can be discovered automatically and **replayed bit-for-bit from a single 64-bit seed** ([Antithesis DST Guide](https://antithesis.com/docs/resources/deterministic_simulation_testing/); [TigerBeetle Protocol-Aware DST](https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst)).

Rust teams building local-first sync engines (`id-sync`, `iroh`), distributed schedulers (`fleet`), and embedded databases choose across four complementary DST layers:

1. **In-process concurrency schedulers (`shuttle`)**: Explores thread/lock/atomic interleavings inside a single process.
2. **Tokio async network/time shims (`turmoil`, `madsim`, `simulacra`)**: Simulates multi-node distributed clusters, packet loss, partitions, and simulated clocks inside a single `cargo test` binary.
3. **Protocol-aware custom simulators (TigerBeetle / FoundationDB pattern)**: Embeds fault injection and invariant checking directly inside the storage/consensus state machine, asserting byte-for-byte replica determinism.
4. **Deterministic hypervisor fuzzing (Antithesis)**: Runs unmodified multi-language Linux containers (Rust + C SQLite + Go + external daemons) inside a deterministic hypervisor with multiverse time-travel debugging.

## 2. Historical Evolution & Testing Paradigms

1. **Outside-In vs. Inside-Out Verification**: Traditional chaos testing (e.g., Jepsen) tests systems _outside-in_ through public APIs under real non-determinism—effective for finding bugs, but painful to reproduce. FoundationDB (and later TigerBeetle) popularized _inside-out_ **protocol-aware DST**, where the simulator inspects every replica's internal WAL/consensus state, injects bit flips and asymmetric partitions, and checks both **safety invariants** ("nothing bad ever happens") and **liveness invariants** ("recovery completes once a quorum is restored") ([TigerBeetle Aug 2026](https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst)).
2. **Rust Async Ecosystem Shims (`shuttle`, `turmoil`, `madsim`, `simulacra`)**: Because rewriting an entire Tokio-based codebase around a custom reactor is expensive, the Rust ecosystem developed drop-in shims—`tokio-rs/turmoil` for simulated TCP/UDP hosts, `madsim` for replacing Tokio/tonic/fs crates via `--cfg madsim`, `awslabs/shuttle` for randomized concurrency testing, and lightweight discrete-event kernels like `simulacra` enforcing integer clocks and ChaCha8 RNG streams for byte-identical JSON traces ([Simulacra on Lib.rs](https://lib.rs/crates/simulacra); [Awesome DST](https://github.com/ivanyu/awesome-deterministic-simulation-testing)).
3. **Hypervisor-Level DST (Antithesis)**: Eliminates the requirement to rewrite I/O or mock C/C++ dependencies (like SQLite or OpenSSL) by virtualizing the entire x86_64 execution environment deterministically and guiding exploration via coverage-driven multiverse branching.

## 3. Comparative Matrix: DST Tooling for Rust Workspaces

| Tool / Platform                                                                                  | Determinism Boundary                                                     | Network & Disk Fault Injection                                      | Unmodified C / SQLite / Multi-Lang Support                                  | Seed Replay & CI Speed                                          | Best Fit in `developing-today/code`                                     |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------- | --------------------------------------------------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------------- |
| **`shuttle`**                                                                                    | OS threads, `Mutex`/`RwLock`, atomics, channels                          | No network/disk simulation                                          | Rust-only (via `shuttle::sync` imports)                                     | Fast (`cargo test`; thousands of schedules/min)                 | Lock-free / concurrent data structures in `id-store`, `id-caps`         |
| **`turmoil`** ([GitHub](https://github.com/tokio-rs/turmoil))                                    | Multi-host simulated Tokio runtime (TCP/UDP, partitions, latency, drops) | Strong TCP/UDP network faults; no built-in disk/fs fault shim       | Requires routing sockets through `turmoil::net`                             | Very fast (single-process `cargo test`, 10K+ seeds/night on CI) | Multi-peer `id-sync` protocol tests, `fleet` coordinator RPCs           |
| **`madsim`**                                                                                     | Drop-in `tokio` / `tonic` / `fs` / `rand` replacement via `cfg(madsim)`  | Network partitions, latency, process crashes, simulated `fs`        | Partial (covers Rust crates wired to `madsim-*` shims; C FFI bypasses shim) | Fast (`cargo test`; requires custom crate patch/feature wiring) | Full Tokio + gRPC + simulated-disk clusters (`fleet`, `id-store`)       |
| **`simulacra` / Custom DES** ([Lib.rs](https://lib.rs/crates/simulacra))                         | Pure discrete-event kernel (integer time, ChaCha8 RNG, no Tokio)         | Full custom topology, asymmetric links, deterministic JSON traces   | Pure Rust state-machine core (sans-I/O)                                     | Ultra-fast (tens of thousands of seeds/min)                     | Pure sans-I/O protocol cores (`id-sync`, `Roc` rollback netcode)        |
| **Antithesis** ([Docs](https://antithesis.com/docs/resources/deterministic_simulation_testing/)) | Full Linux VM / deterministic hypervisor                                 | Arbitrary network, disk, process kill, clock skew across containers | **Full** (unmodified Rust, C SQLite, Go, Postgres, real QUIC sockets)       | Managed cloud compute hours; multiverse rollback debugging      | Pre-release integration testing of full `id` + SQLite + `iroh` clusters |

## 4. Evaluating `turmoil` vs. `madsim` for `iroh`/QUIC & SQLite/Turso

### 4.1 Simulating `iroh` / QUIC UDP Transports

- **`turmoil` Ergonomics**: `turmoil::net::UdpSocket` supports simulated datagram delivery, packet drops, reordering, and asymmetric partitions between virtual hosts. Wiring `iroh` (or `quinn`) over `turmoil` works cleanly **only if** the QUIC endpoint accepts an abstract `AsyncUdpSocket` trait (which `quinn` supports) rather than binding raw `std::net::UdpSocket` / `tokio::net::UdpSocket` directly. Any hidden `std::time::Instant::now()` or `getrandom` call inside TLS/crypto handshakes must also be gated behind deterministic clock/RNG hooks.
- **`madsim` Ergonomics**: By shadowing `tokio` at the Cargo `[patch.crates-io]` level, `madsim` can intercept more third-party Tokio callers without threading custom socket traits everywhere—at the cost of higher maintenance friction when upgrading `tokio` versions and potential breakage when crates invoke `mio` or C FFI directly.

### 4.2 Simulating SQLite / Turso Storage Faults

- Neither `turmoil` nor `shuttle` intercepts C-level `pread`/`pwrite`/`fsync` calls inside `libsqlite3`. To inject torn writes, power-loss WAL truncation, or disk-full errors into SQLite/Turso under in-process Rust DST, you must plug a **custom SQLite VFS** (Virtual File System) in Rust backed by an in-memory seeded fault-injecting page store—or run unmodified binaries under **Antithesis**.
- Separating pure protocol logic (**sans-I/O state machines** tested with `proptest` + custom DES) from thin storage/network adapters yields the highest bugs-per-CPU-minute ROI.

## 5. Lightweight Nix CI Budget for Nightly Seeded DST Campaigns

A practical nightly DST budget on standard GitHub Actions runners (4 vCPU, 16 GB RAM, Nix binary cache warm):

1. **PR Gate (Fast, < 60s)**: Run `100` fixed + randomized seeds per DST suite (`DST_SEEDS=100`) plus every previously discovered regression seed committed in `tests/dst_regressions.txt`.
2. **Nightly Campaign (10,000+ Seeds)**: Matrix-shard 10,000 seeds across 4–8 parallel Nix jobs (`--release` or `--profile dst` with `opt-level = 2` and `debug-assertions = true`), capping each seed at 500 ms simulated budget (~10–15 minutes total wall clock for 10,000 seeds).
3. **Failure Artifact Contract**: On invariant violation, emit a minimal JSON/text reproducer containing `(git_sha, test_name, seed, fault_profile)` so any developer can reproduce locally in < 1 second via `DST_SEED=<seed> cargo test <test_name>`.

## 6. Failure Modes & Determinism Traps

1. **Hidden Non-Determinism Leaks**: `HashMap` randomized SipHash seeds, `std::time::Instant::now()`, `OsRng`, or spawning real OS threads silently break seed reproducibility. Enforce `BTreeMap` / fixed-seed hashers (`ahash`/`fxhash`) and run a **determinism self-check** in CI that executes the same seed twice and asserts byte-identical event traces.
2. **Mock Drift (Testing the Shim Instead of Reality)**: In-process shims like `turmoil` and `madsim` can miss real OS kernel quirks (e.g., `epoll` edge cases, TCP `TIME_WAIT`, ext4/APFS `fsync` barriers). Pair in-process DST with periodic real-OS integration tests or hypervisor DST (Antithesis).
3. **Weak Oracles**: Running 100,000 seeds without strong safety/liveness assertions (linearizability, convergence checksums, zero data loss after quorum recovery) only finds panics, missing silent state corruption.

## 7. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `tokio-rs/turmoil` provides in-process simulated multi-host Tokio networking; `simulacra` implements a pure discrete-event kernel with integer clocks, ChaCha8 RNG, and determinism CI assertions ([Simulacra Lib.rs](https://lib.rs/crates/simulacra); [Awesome DST](https://github.com/ivanyu/awesome-deterministic-simulation-testing)).
  - TigerBeetle's protocol-aware DST verifies both safety and liveness invariants and asserts byte-for-byte storage determinism across replicas under WAL corruption and crash recovery ([TigerBeetle Aug 2026](https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst)).
  - Antithesis runs deterministic simulation testing at the hypervisor level with multiverse rollback debugging, used by distributed databases and infrastructure teams such as FoundationDB, MongoDB, TigerBeetle, WarpStream, RisingWave, and Sui ([Antithesis DST Docs](https://antithesis.com/docs/resources/deterministic_simulation_testing/)).
- **Vendor Claims**:
  - Antithesis emphasizes broad drop-in compatibility for multi-language systems while noting external dependencies still must be mocked or plugged to maintain determinism.
- **Speculation & Open Benchmarks**:
  - Wiring `quinn`/`iroh`'s `AsyncUdpSocket` over `turmoil` vs. `madsim` in `developing-today/code` has not yet been benchmarked for seed throughput per core; a small spike in `id-sync` should confirm whether `turmoil` + sans-I/O state machines avoids `madsim`'s Tokio-patch maintenance overhead.

## 8. Cross-Platform, Wasm & Android Implications

- **Deterministic Replay Across Targets**: Pure sans-I/O protocol cores (`id-sync`, `Roc` game rollback engines) verified under seeded DST behave identically across Linux, macOS, Android `aarch64`, and `wasm32`, allowing mobile crash/desync reports to be replayed deterministically on a Linux developer machine from the captured input/network log.

## 9. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`id-sync`, `id-store`, `#20785`)**: Keep `id-sync` protocol state machines sans-I/O so `proptest` + `turmoil` can hammer multi-peer partition/reconnection and offline-replay scenarios at 10,000+ seeds/night, and use `shuttle` on concurrent in-memory cache/lock primitives in `id-store` and `id-caps`.
- **`Fleet`**: Model `Fleet` worker leases, heartbeats, and retry/backoff queues under `turmoil` (with asymmetric partitions and clock skew) to catch duplicate-execution and lease-split bugs before production.
- **`Roc`**: Deterministic simulation testing aligns 1:1 with `Roc` arcade rollback netcode and headless replay verification across the 298-game catalog—asserting identical frame state hashes across platforms from a single input seed.
- **`Super` & `Launchpad`**: Use seeded fault injection on client sync queues (dropped WebSockets, mid-flight rebase conflicts, offline OPFS restarts) to validate zero-data-loss recovery.

## 10. Primary Citations

- [Deterministic Simulation Testing — How It Works and When to Use It — Antithesis Docs](https://antithesis.com/docs/resources/deterministic_simulation_testing/)
- [Protocol-Aware Deterministic Simulation Testing — TigerBeetle Blog (Aug 20, 2026)](https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst)
- [Awesome Deterministic Simulation Testing — GitHub (`ivanyu/awesome-deterministic-simulation-testing`)](https://github.com/ivanyu/awesome-deterministic-simulation-testing)
- [`tokio-rs/turmoil` — GitHub](https://github.com/tokio-rs/turmoil)
- [`simulacra`: Deterministic Discrete-Event Simulation Engine — Lib.rs (May 2026)](https://lib.rs/crates/simulacra)
