# FoundationDB (`7.3`–`7.4` & `8.0` Architecture, 2025–2026): Deterministic Simulation, `PTree` MVCC, Sharded RocksDB, Backup V2, and Version Vectors

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [foundationdb-rs-and-deterministic-simulation-lessons-for-fleet.md](./foundationdb-rs-and-deterministic-simulation-lessons-for-fleet.md)
  - [cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)

## 1. Architecture: Unbundled Strict-Serializable KV + Deterministic Simulation

**FoundationDB (FDB)** (Apache-2.0, maintained by Apple and the FDB community) separates a strictly serializable, multi-shard ordered key-value core from higher-level data models ("layers" such as Apple CloudKit's Record Layer, Snowflake metadata, or Clever Cloud's `Materia` serverless DBs built on `foundationdb-rs`) ([Diving into FoundationDB's Simulation Framework, Oct 2025](https://pierrezemb.fr/posts/diving-into-foundationdb-simulation/)).

- **In-Memory `PTree` MVCC Storage Layer**: To support strict snapshot isolation across thousands of concurrent in-flight versions over FDB's **`~5`-second transaction window**, FDB stores recent mutations in a **`PTree`** (persistent treap with auxiliary pointers avoiding full path copying): `O(1)` amortized space per modification (vs. `O(log n)` traditional path-copying), `O(log n)` expected lookup/insert/delete, `O(1)` adjacent iteration via `PTreeFinger`, and `deterministicRandom()` priorities for reproducible simulation ([PTree and VersionedMap in FoundationDB, Oct 2025](https://medium.com/@jingyuzhou/ptree-and-versionedmap-persistent-data-structures-in-foundationdb-c08e819d0a7e)).
- **Deterministic Simulation Testing (DST)**: FDB runs real production `fdbserver` Flow actors inside a single-threaded discrete-event simulator (`Sim2`) by swapping the global `INetwork` pointer (`Net2` Boost.ASIO in production -> `Sim2` in-memory buffers in simulation), replacing all entropy/timers with `deterministicRandom()`, injecting `BUGGIFY` rare code paths, and running **`180+` built-in chaos workloads** across randomized 1–5 DC topologies ([Diving into FoundationDB's Simulation Framework](https://pierrezemb.fr/posts/diving-into-foundationdb-simulation/)).
- **Hostile Disk Fault Injection**: `AsyncFileDetachable` invalidates file handles on process death, while `AsyncFileNonDurable` injects random write delays and 3 kill modes (dropping writes, writing only first/second halves, or injecting sector-boundary garbage), plus `RebootAndDelete` simulating storage-server amnesia/volume replacement ([How FoundationDB Simulates Disk I/O Failures, Oct 2025](https://medium.com/@jingyuzhou/one-little-secret-of-how-foundationdb-simulates-disk-i-o-failures-26b2436702c0)).

## 2. `7.3` -> `7.4` -> `8.0` Scale & Efficiency Trajectory

Per Apple's `FoundationDB Release 8.0 Planning` and `7.4` engineering notes ([FoundationDB Release 8.0 Planning](https://github.com/apple/foundationdb/wiki/FoundationDB-Release-8.0-Planning); [Disk I/O Simulation / Backup V2 Note](https://medium.com/@jingyuzhou/one-little-secret-of-how-foundationdb-simulates-disk-i-o-failures-26b2436702c0)):

- **Storage Engines (`Redwood` & `Sharded RocksDB`)**: Production clusters move beyond legacy SQLite to **Redwood** (prefix-compressed copy-on-write B-tree) and **Sharded RocksDB** (validated in `7.3` via Testing Storage Server / TSS, targeted production-ready in `8.0`), unlocking **Physical Shard Move**—copying raw SST files over gRPC between storage servers instead of range read/write replays, eliminating extra compactions.
- **Backup V2 (`7.4`+) & Bulk Loading**: Dedicated backup workers pull mutations directly from `tlogs` to blob storage rather than writing backup mutations back through the transaction system (designed to double `tlog` write throughput and dramatically accelerate restores), paired with gRPC-based **Bulk Loading** bypassing the transaction pipeline.
- **Version Vectors**: Eliminates all-to-all commit-message broadcasts from commit proxies to `tlogs`, targeting lower tail latency and higher transaction-system scalability.
- **End-to-End Corruption Prevention**: Adds layered checksums across in-memory pages, data moves, backup agents, mutations, cumulative logs, and RocksDB files, plus a **Distributed Storage Audit** tool checking shard consistency and location metadata.

## 3. Design Trade-Offs & Failure Modes

- **5-Second Transaction Ceiling**: FDB intentionally caps transactions at `~5 seconds` and `10 MB` write size to keep `PTree` MVCC memory bounded—unsuitable for long-running analytical SQL queries without a separate OLAP layer.
- **No Built-In SQL / Graph / AuthZ**: Teams must either adopt an existing layer or build a custom Rust layer over `foundationdb-rs` (requiring careful subspace/tuple key encoding and secondary-index maintenance).
- **Operational Complexity**: Running FDB on Kubernetes (`fdb-kubernetes-operator`) requires tuning stateless proxies, resolvers, `tlogs`, and storage processes separately—heavier than a single-binary Postgres/CNPG cluster for small homelabs.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `PTree` persistent treap auxiliary-pointer design (`~5s` MVCC window), `INetwork` `Net2`/`Sim2` swapping, `AsyncFileDetachable`/`AsyncFileNonDurable`/`RebootAndDelete` simulation mechanics, `180+` workloads, `Backup V2` in `7.4`, and `8.0` roadmap features (`Sharded RocksDB`, Physical Shard Move over gRPC, Version Vectors, Distributed Storage Audit, layered checksums).
- **Project Claims**: Doubling `tlog` write throughput via Backup V2 and tail-latency reductions from Version Vectors are design targets stated in the official `8.0` planning wiki; exact gains depend on cluster topology and mutation fanout.
- **Speculation / Open Questions**: Whether `foundationdb-rs` + `Sim2`-inspired Rust DST (`turmoil` / `madsim`) will become a standard blueprint for testing `id` and `Fleet` distributed state machines.

## 5. Relevance to `Fleet`, `Super`, and `id`

- **Two Distinct Takeaways**:
  1. **DST Blueprint for `id` & `Fleet`**: Even if we don't deploy FDB in the homelab, FDB's `AsyncFileNonDurable` torn-write simulator and `RebootAndDelete` amnesia tests are a gold-standard blueprint for testing `id`'s local-first sync and `Fleet`'s distributed coordination.
  2. **Post-CockroachDB Open-Source Option**: Following CockroachDB's private-repo shift, FDB (`Apache-2.0`) + `foundationdb-rs` remains a rock-solid strict-serializable KV foundation if `Fleet` or `Atlas` ever outgrows single-node Postgres.
- **Next Step**: Evaluate `foundationdb-rs` and Rust DST harnesses (`madsim`/`turmoil`) for `Fleet` in [foundationdb-rs-and-deterministic-simulation-lessons-for-fleet.md](./foundationdb-rs-and-deterministic-simulation-lessons-for-fleet.md).
