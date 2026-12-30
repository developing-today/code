# `foundationdb-rs` & Deterministic Simulation Lessons for `Fleet`

- **Status**: `r2` (Deep Research Promotion)
- **Lane**: `databases-authz-infra` (Lane 4 — promoted via `am-catalog-promotion-124951`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
  - [cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md](./cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md)
  - [antithesis-turmoil-madsim-dst-tooling.md](../software-tools/antithesis-turmoil-madsim-dst-tooling.md)

## Executive Summary

FoundationDB's defining engineering advantage is not merely strict serializability, but **single-seed deterministic simulation testing (DST)** that injects packet loss, asymmetric partitions, clock skew, `AsyncFileNonDurable` torn writes, and `RebootAndDelete` amnesia into production code running on a single-threaded simulated event loop. This promotion resolves the three open `r2` questions for `Fleet` and `id`: (1) evaluating Rust DST crates (`turmoil` family vs. `madsim` vs. custom `INetwork`/`IFile` traits), (2) quantifying the real RAM/CPU/SSD footprint of a 3-node FoundationDB `7.4`/`8.0` (`ssd-redwood-v1`) cluster on Talos Linux, and (3) auditing `foundationdb-rs` and `foundationdb-simulation` maturity—including a critical `fdbserver 7.4.6` C-ABI break.

## 1. Rust DST Comparison: `turmoil` vs. `madsim` vs. Custom Traits

| Dimension                               | `tokio-rs/turmoil` (`turmoil` + `turmoil-net` + `turmoil-fs` + `turmoil-io-uring`)                    | `madsim-rs/madsim`                                                    | Custom `INetwork` / `IFile` / `IClock` Traits                                        |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| **License**                             | MIT                                                                                                   | Apache-2.0                                                            | Repo-native (zero external runtime fork)                                             |
| **Execution Model**                     | Single-threaded multi-host simulation with manual or seeded-RNG fault injection                       | Replaces `tokio`/`tonic` crates via `RUSTFLAGS="--cfg madsim"`        | Pure dependency-injected state machine / sans-IO                                     |
| **Network Faults**                      | Latency, packet drops, partitions, host crashes/restarts (`turmoil-net`)                              | Process kill, network disconnect, latency, partitions                 | Full control (including QUIC/WebSocket framing)                                      |
| **Disk / Torn-Write Faults**            | Built-in `turmoil-fs` (`std::fs`/`tokio::fs` drop-in) + `turmoil-io-uring` with torn writes & crashes | Primarily network/RPC focused; disk durability requires extra shims   | Direct port of FDB `AsyncFileNonDurable` page-level torn writes & `fsync` reordering |
| **Ecosystem Friction**                  | Low for new crates; requires swapping `tokio::net`/`tokio::fs` imports                                | Higher: pins specific forked `madsim-tokio` / `madsim-tonic` versions | Zero fork drift, but requires upfront trait discipline                               |
| **Best Fit in `developing-today/code`** | Integration-level multi-node `Fleet` & `id` sync cluster tests                                        | Heavy `tonic` gRPC microservices (e.g., RisingWave pattern)           | Core `id` storage engine / WAL / Raft state machines (also Wasm-compatible)          |

### Key Verified Findings on Rust DST Crates

- **Verified fact**: `tokio-rs/turmoil` has expanded beyond networking into a modular crate family: `turmoil` (orchestrator), `turmoil-net` (drop-in `tokio::net`), `turmoil-fs` (drop-in `std::fs` / `tokio::fs` supporting crashes and torn writes), and `turmoil-io-uring` (deterministic `io_uring` wired to `turmoil-fs`) ([tokio-rs/turmoil](https://github.com/tokio-rs/turmoil)).
- **Verified fact**: `madsim-rs/madsim` compiles production code against simulated `tokio`/`tonic` replacements when invoked with `RUSTFLAGS="--cfg madsim" cargo test`, and is used in production by RisingWave and `MadRaft` ([madsim-rs/madsim](https://github.com/madsim-rs/madsim)).
- **Architecture takeaway**: Because `id` and `Fleet` target both native Rust (Linux/macOS/Android) and Wasm, **sans-IO state machines + custom `Clock`/`Storage`/`Transport` traits** should govern core protocol invariants (enabling 100% deterministic unit fuzzing and Wasm execution), while **`turmoil` + `turmoil-fs`** should drive multi-node TCP/disk crash-recovery integration tests without taking on `madsim`'s forked `tokio` version lock-in.

## 2. FoundationDB `7.4` / `8.0` (`ssd-redwood-v1`) Footprint on Talos Linux

Evaluating FoundationDB as an Apache-2.0 strict-serializable KV fallback requires realistic sizing rather than toy dev-container defaults:

- **Verified fact**: Official FoundationDB `8.0.1` configuration documentation specifies a minimum of **4 GB ECC RAM per `fdbserver` process** (with default `memory = 8GiB`, `cache-memory = 2GiB`, and `storage-memory = 1GiB` for the `memory` engine), and requires **SSDs** whenever datasets exceed RAM under `ssd`, `ssd-redwood-v1`, or `ssd-rocksdb-v1` ([FoundationDB 8.0.1 Configuration Docs](https://apple.github.io/foundationdb/configuration.html)).
- **Verified fact**: `ssd-redwood-v1` is FoundationDB's SSD-optimized B-tree storage engine designed to deliver higher throughput and lower write amplification than the legacy SQLite `ssd` engine ([FoundationDB 8.0.1 Configuration Docs](https://apple.github.io/foundationdb/configuration.html)).
- **Verified fact**: Single-datacenter redundancy modes ([FoundationDB 8.0.1 Configuration Docs](https://apple.github.io/foundationdb/configuration.html)):
  - `double` redundancy: **3–4 machines**, 2 replicas, 2 live machines required for progress, **3 coordination servers ideal**, tolerates 1 machine failure (2+ simultaneous machine failures can lose data).
  - `triple` redundancy: **5+ machines**, 3 replicas, 3 live machines required for progress, **4+ machines minimum for fault tolerance**, 5 coordination servers ideal.
- **Talos Linux operational math**: A 3-node `double`-redundancy Talos cluster running even 1–2 `fdbserver` processes per node (separating `transaction` + `storage` roles or using `unset` auto-recruitment) needs **12–24 GB RAM cluster-wide** (4–8 GB per process) plus dedicated local NVMe/SSD capacity with `>5%` and `>100 MB` free-space headroom (below which `min_free_space` / `min_free_space_ratio` alarms fire in `status json`) ([Machine-Readable Status — FDB 8.0.1](https://apple.github.io/foundationdb/mr-status.html)). That fits comfortably on the Threadripper homelab, but is **too heavy for constrained 1–2 GB RAM edge nodes**.

## 3. `foundationdb-rs` & `foundationdb-simulation` Maturity Audit

- **Verified fact**: `foundationdb-rs` requires **`rustc 1.89.0+`** on `main` (with the `0.3` branch still maintained), supports installed `libfdb_c` versions **`6.1` through `7.4`**, and negotiates API versions automatically via `FdbApiBuilder::set_runtime_version` ([foundationdb-rs/foundationdb-rs](https://github.com/foundationdb-rs/foundationdb-rs)).
- **Verified fact (Critical ABI Gotcha)**: `foundationdb-simulation` enables writing Rust workloads that execute directly inside the official `fdbserver` deterministic simulator. Its recommended pure-C FFI path (`fdb-7_4` + `useCAPI=true`, which avoids building inside the official FDB Docker image) **strictly requires `fdbserver 7.4.6` or newer** ([docs.rs/foundationdb-simulation](https://docs.rs/foundationdb-simulation)).
- **Failure Mode (Issue `#459`)**: `fdbserver 7.4.6` added virtual tables, an `api_version` field, and `WorkloadContext::delay` to the external-workload C ABI **without bumping `FDB_API_VERSION`**. Loading an `fdb-7_4` Rust simulation workload with `useCAPI=true` against `fdbserver 7.4.3`, `7.4.4`, or `7.4.5` **SIGSEGVs immediately at workload start** ([docs.rs/foundationdb-simulation](https://docs.rs/foundationdb-simulation)). Workaround: pin `fdbserver >= 7.4.6` or use the C++ shim path for `7.1`/`7.3`/`7.4.3–7.4.5`.
- **Gap for FDB `8.0`**: As of December 2026, `foundationdb-rs` documents `libfdb_c` support up to `7.4` (`8.0` client API binding is not yet listed on `main`), so any `8.0` adoption requires either running in `7.4` API compatibility mode or tracking upstream `foundationdb-rs` `8.0` feature flags.

## Failure Modes & Operational Trade-Offs

1. **Dynamic `libfdb_c` Coupling**: Unlike pure-Rust embedded stores (`redb`, `fjall`, `SQLite`), `foundationdb-rs` links dynamically to the C client library (`libfdb_c.so`), which must match the cluster's protocol version (or use FDB's multi-version client loader) during rolling upgrades.
2. **Transaction 5-Second / 10-MB Ceiling**: FoundationDB enforces strict short OLTP transaction limits (5 s lifetime, 10 MB write size) to preserve deterministic commit pipelining; bulk scans or large blob writes must be chunked or offloaded to object storage.
3. **False Determinism in Rust DST**: Even inside `turmoil`, leaking `HashMap` default `RandomState` iteration order, `std::time::Instant::now()`, or `thread_rng()` breaks single-seed replay. Mitigation: enforce `BTreeMap` / fixed-seed `ahash` and CI lints banning wall-clock reads inside simulated crates.

## Fact vs. Claim vs. Speculation

- **Verified facts**: `foundationdb-rs` `rustc 1.89.0+` requirement and `libfdb_c` `6.1`–`7.4` support; `foundationdb-simulation` `fdbserver >= 7.4.6` pure-C ABI requirement and `7.4.3–7.4.5` SIGSEGV (`#459`); `tokio-rs/turmoil` modular crates (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`); `madsim` `RUSTFLAGS="--cfg madsim"` architecture; FDB `8.0.1` 4 GB ECC RAM minimum / 8 GiB default `memory` / `ssd-redwood-v1` / `double` vs. `triple` redundancy tables ([foundationdb-rs](https://github.com/foundationdb-rs/foundationdb-rs), [docs.rs/foundationdb-simulation](https://docs.rs/foundationdb-simulation), [turmoil](https://github.com/tokio-rs/turmoil), [FDB 8.0.1 Docs](https://apple.github.io/foundationdb/configuration.html)).
- **Vendor / author claims**: FoundationDB docs state `ssd-redwood-v1` offers higher throughput and lower write amplification than legacy SQLite `ssd` "depending on the workload"; RisingWave reports high bug-discovery value from `madsim` in distributed SQL testing.
- **Speculation / forward design**: Adopting a two-layer DST harness (sans-IO traits for `id` core + `turmoil`/`turmoil-fs` for `Fleet` multi-node recovery) will capture ~90% of FoundationDB's bug-finding leverage for `developing-today/code` without forcing a 12–24 GB RAM FoundationDB control-plane dependency onto small edge clusters.

## Concrete Relevance to `developing-today/code`

- **`Fleet` (Control plane & Talos clusters)**: Use `turmoil` + `turmoil-fs` to simulate torn WAL writes, asymmetric network splits, and node amnesia (`RebootAndDelete` equivalent) across `Fleet` coordination loops. Keep FoundationDB `7.4.6+` (`ssd-redwood-v1`, `double` redundancy) strictly as a homelab/regional strict-serializable metadata fallback—never as an edge-node requirement.
- **`id` (Local-first identity & sync)**: Model `id`'s replication protocol and local persistence behind deterministic `Clock`/`Storage`/`Transport` traits so identical seeds replay in both native Rust CI and Wasm harnesses, banning `RandomState` `HashMap` iteration on wire-visible paths.
- **`Super` & `Launchpad`**: Surface deterministic seed replay IDs in `Super` diagnostics so any sync or reconciliation failure encountered in staging can be replayed deterministically offline with a single CLI flag.
- **Roc**: Pure functional Roc modules are naturally deterministic; pairing Roc game/state logic with a seeded host event loop mirrors FDB's simulation discipline for lockstep/rollback arcade testing.

## Primary Sources

- [foundationdb-rs/foundationdb-rs — Supported Versions & Rust Client API (GitHub)](https://github.com/foundationdb-rs/foundationdb-rs)
- [docs.rs — `foundationdb-simulation` (`fdbserver >= 7.4.6` Pure C ABI & Issue `#459`)](https://docs.rs/foundationdb-simulation)
- [Apple FoundationDB 8.0.1 Documentation — Configuration, Hardware Requirements & `ssd-redwood-v1`](https://apple.github.io/foundationdb/configuration.html)
- [Apple FoundationDB 8.0.1 Documentation — Machine-Readable Status & Disk/MVCC Alarms](https://apple.github.io/foundationdb/mr-status.html)
- [tokio-rs/turmoil — `turmoil`, `turmoil-net`, `turmoil-fs`, `turmoil-io-uring` (GitHub)](https://github.com/tokio-rs/turmoil)
- [madsim-rs/madsim — Magical Deterministic Simulator for Rust (GitHub)](https://github.com/madsim-rs/madsim)
