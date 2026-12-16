# Research Supplement: Time-Travel Debugging & Deterministic Simulation Testing (Track I §1)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§1 _Conformance, App Test Harnesses, Time-Travel Debugging (`IDEA-0456`) & Multiplayer Simulation Testing_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `I7` (Deterministic simulation testing — FoundationDB & TigerBeetle VOPR lineage), `I8` (Rust async network simulation — Tokio Turmoil), `I9` (Record-and-replay time-travel debugging — `rr` & Track B journal replay boundaries)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track I §1 proposed `id world test-matrix`, time-travel debugging over Track B journals (`IDEA-0456`), and an `id-sim` deterministic multiplayer harness while drawing a strict boundary against competitive match attestation (`match_audit.rs`). This supplement grounds those designs in four primary engineering lineages: [FoundationDB Simulation and Testing](https://apple.github.io/foundationdb/testing.html), [TigerBeetle](https://github.com/tigerbeetle/tigerbeetle), [Tokio Turmoil](https://github.com/tokio-rs/turmoil), and [rr](https://rr-project.org/).

## 2. Deterministic Simulation Testing Lineage (`I7`)

Both [FoundationDB's simulation framework](https://apple.github.io/foundationdb/testing.html) and [TigerBeetle](https://github.com/tigerbeetle/tigerbeetle) demonstrate that distributed consensus, storage, and sync bugs are found orders of magnitude faster when the entire cluster executes inside a single-threaded, seeded deterministic event loop:

1. **Seeded Virtual Time & Fault Injection**: Every timer, network packet delay, partition, message reorder, disk fsync failure, and crash/restart is driven by a single PRNG seed. Any invariant violation is 100% reproducible from its 64-bit seed alone.
2. **Accelerated Simulated Time**: Because virtual time advances immediately when all simulated nodes are idle, minutes of wall-clock CI time simulate hours or days of network partitions, lease expirations, and journal compaction.
3. **Design Implication for `id-sim`**: All Track B storage traits, Iroh transport shims, and clock/RNG capabilities MUST be injected via traits (never calling `std::time::Instant::now()` or OS randomness directly in core state machines) so the exact production sync code runs unmodified under deterministic simulation.

## 3. Rust Async Network Simulation with Tokio Turmoil (`I8`)

[Tokio Turmoil](https://github.com/tokio-rs/turmoil) provides a Rust-native deterministic simulation harness for distributed async systems:

- **Simulated Hosts & Partitions**: `turmoil::Builder` spawns isolated simulated hosts with deterministic DNS, `turmoil::net::TcpStream` / `UdpSocket`, configurable link latency, packet drop rates, and dynamic `partition(a, b)` / `repair(a, b)` calls.
- **Fit for `pkgs/id`**: Because `pkgs/id` is already Rust/Tokio-based, adopting a Turmoil-compatible transport trait allows testing multi-peer `ID-ENV/1` sync, split-brain failover, and offline-friend v1/v2 schema coexistence deterministically inside standard `cargo test` runs without Docker or flaky wall-clock sleeps.

## 4. Record-and-Replay Time-Travel Debugging (`I9`)

The [rr deterministic debugger](https://rr-project.org/) demonstrates that recording only non-deterministic boundary inputs (syscalls, signals, hardware performance counters) enables exact reverse execution (`reverse-continue`, `reverse-stepi`) with low recording overhead.

- **Application to `IDEA-0456`**: Because Roc world guests are pure and all external inputs arrive as ordered Track B journal entries anchored to periodic `ProgramSnapshot` checkpoints, `id` achieves application-level time-travel debugging **without** OS-level syscall interception: seeking to tick `T` loads the nearest snapshot `S <= T` and replays journal entries `(S..=T]` deterministically.
- **Strict Boundary vs. `match_audit.rs`**: Time-travel scrubbing is a local/dev inspection mode that MUST never mutate signed journal tails or emit attested match transcripts.

## 5. Primary Sources (Verified Live 2026-12-11)

- [FoundationDB — Simulation and Testing](https://apple.github.io/foundationdb/testing.html)
- [Tokio Turmoil — Distributed Systems Simulation Testing](https://github.com/tokio-rs/turmoil)
- [rr — Lightweight Recording & Deterministic Debugging](https://rr-project.org/)
- [TigerBeetle — Deterministic Financial Accounting Database & VOPR](https://github.com/tigerbeetle/tigerbeetle)
