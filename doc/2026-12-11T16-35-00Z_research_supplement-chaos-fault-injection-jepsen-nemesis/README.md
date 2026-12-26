# Research Supplement: Fault Injection, Jepsen Nemeses, and Deterministic Network Simulation (Track I: I28-I30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I28 Jepsen nemesis fault injection and Elle cycle checking, I29 Turmoil deterministic tokio network simulation, I30 FoundationDB and Antithesis simulation buggification)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Distributed sync engines and lock-based local daemons fail primarily under partial network partitions, process crashes, zombie locks, and clock jumps. This supplement compares systematic fault-injection methodologies for ID:

1. How do Jepsen nemeses and the Elle checker detect subtle linearizability and transactional isolation anomalies in real distributed systems?
2. How does `tokio-rs/turmoil` let Rust async services run deterministic multi-host network-partition tests inside a single process?
3. How do FoundationDB and Antithesis use seeded simulation and "buggification" to make rare failure modes reproducible from a single integer seed?

## 2. Primary Source Findings

### 2.1 Jepsen Nemeses and Elle Isolation Checking (I28)

Jepsen subjects real clusters to concurrent client workloads while a _nemesis_ injects asymmetric network partitions, process pauses (`SIGSTOP`/`SIGCONT`), abrupt kills (`SIGKILL`), and clock skew, then checks the recorded operation history against formal consistency models (see [Jepsen Analyses](https://jepsen.io/analyses)).

The Elle checker infers dependency graphs (write-read, write-write, anti-dependency cycles) directly from observed append/list transactions, pinpointing exact isolation violations (such as dirty reads, lost updates, or fractured reads) with minimal counterexample histories (see [jepsen-io/elle Repository](https://github.com/jepsen-io/elle)).

### 2.2 Turmoil Deterministic Network Simulation for Rust (I29)

`turmoil` is a testing framework for `tokio`-based Rust distributed systems that simulates multiple virtual hosts, DNS, and TCP/UDP links inside a single-threaded deterministic event loop (see [tokio-rs/turmoil Repository](https://github.com/tokio-rs/turmoil)).

- **Programmable partitions**: Tests call `sim.partition("client", "relay")`, `sim.hold(...)`, or `sim.repair(...)` and configure packet latency/drop rates while advancing simulated time thousands of times faster than wall-clock time.
- **Seed reproducibility**: Any discovered race or sync deadlock replays identically given the same PRNG seed, turning flaky integration tests into deterministic unit tests.

### 2.3 FoundationDB and Antithesis Buggification (I30)

FoundationDB pioneered deterministic simulation testing of an entire distributed database by abstracting all network, disk, timer, and randomness calls behind a simulated kernel and injecting deliberate rare conditions ("buggification") such as artificially tiny batch sizes, slow disk fsyncs, and sudden power loss (see [FoundationDB Testing](https://apple.github.io/foundationdb/testing.html)).

Antithesis generalizes this paradigm to unmodified multi-service Linux workloads by running them inside a deterministic hypervisor that explores execution trees guided by coverage and assertion properties (see [Antithesis Documentation](https://antithesis.com/docs/)).

## 3. Comparative Summary

| Framework                 | Target Layer                | Determinism                     | Fault Surface                              | Best Fit in ID                                   |
| ------------------------- | --------------------------- | ------------------------------- | ------------------------------------------ | ------------------------------------------------ |
| Jepsen + Elle             | Real multi-node processes   | Non-deterministic (real OS)     | Partitions, `SIGKILL`, clock skew          | Release-gate validation of live relays           |
| `turmoil`                 | Rust `tokio` services       | Exact (seeded event loop)       | Virtual network partitions, latency, drops | Fast CI tests for ID sync and relay protocols    |
| FoundationDB / Antithesis | Full simulated cluster / VM | Exact (seeded sim / hypervisor) | Disk faults, crash-recovery, buggification | Long-running invariant fuzzing of storage + sync |

## 4. Design Takeaways for ID

1. **Adopt `turmoil` for ID sync and relay protocol tests**: Running multi-peer partition, reconnect, and stale-lock scenarios inside deterministic `turmoil` tests catches timing bugs in seconds on CI.
2. **Add explicit crash-recovery fault points around lock files and journal writes**: Injecting simulated crashes before and after `fsync` or PID-lock cleanup prevents zombie-daemon wedges in production.
3. **Check convergence and no-lost-update invariants across every simulated partition heal**: Verify that all peers reach byte-identical state after `sim.repair(...)` regardless of message reordering.

## 5. References

1. [Jepsen Analyses](https://jepsen.io/analyses)
2. [jepsen-io/elle Repository](https://github.com/jepsen-io/elle)
3. [tokio-rs/turmoil Repository](https://github.com/tokio-rs/turmoil)
4. [FoundationDB Testing](https://apple.github.io/foundationdb/testing.html)
5. [Antithesis Documentation](https://antithesis.com/docs/)
   Jepsen subjects real clusters to concurrent client workloads while a _nemesis_ injects asymmetric network partitions, process pauses (`SIGSTOP`/`SIGCONT`), abrupt kills (`SIGKILL`), and clock skew, then checks the recorded operation history against formal consistency models (see [Jepsen Analyses](https://jepsen.io/analyses)).
   | Framework | Target Layer | Determinism | Fault Surface | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Jepsen + Elle | Real multi-node processes | Non-deterministic (real OS) | Partitions, `SIGKILL`, clock skew | Release-gate validation of live relays |
   | `turmoil` | Rust `tokio` services | Exact (seeded event loop) | Virtual network partitions, latency, drops | Fast CI tests for ID sync and relay protocols |
