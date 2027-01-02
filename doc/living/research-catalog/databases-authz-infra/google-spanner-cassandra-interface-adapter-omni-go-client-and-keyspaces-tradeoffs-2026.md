# Google Spanner Cassandra Interface: Adapter Architecture, Spanner Omni Go Client, and Keyspaces Trade-Offs (Dec 2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Series:** `research-library-lane4-b239-v1` (`Refs #20785`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [Cassandra interface | Spanner | Google Cloud Documentation](https://docs.cloud.google.com/spanner/docs/non-relational/cassandra-overview)
  - [Connect to Spanner using the Cassandra Adapter](https://docs.cloud.google.com/spanner/docs/non-relational/connect-cassandra-adapter)
  - [Use the Cassandra Go client to connect to Spanner Omni](https://docs.cloud.google.com/spanner-omni/go-cassandra) (updated Dec 17, 2026)
  - [Migrate from Cassandra to Spanner](https://docs.cloud.google.com/spanner/docs/non-relational/migrate-from-cassandra-to-spanner)
  - [Spanner migration tools](https://docs.cloud.google.com/spanner/docs/migration-tools)
  - [Spanner release notes](https://docs.cloud.google.com/spanner/docs/release-notes) (Dec 16–17, 2026)
  - [Spanner Cassandra Interface vs Amazon Keyspaces (2026)](https://upengroup.com/spanner-cassandra-vs-keyspaces/) (Dec 30, 2026)
  - [Bigtable vs Amazon Keyspaces: Cassandra Workloads (2026)](https://upengroup.com/bigtable-vs-keyspaces/) (Dec 28, 2026)

## Scope & Core Claim

Google Spanner exposes a CQL wire-protocol v4 door (**Cassandra interface**) that translates CQL requests into Spanner gRPC calls through a client-side **Cassandra Adapter** (in-process for Java/Go, standalone process, or container). Crucially, Google's own Dec 17, 2026 documentation extends the in-process Go client (`github.com/googleapis/go-spanner-cassandra/cassandra/gocql`) to **Spanner Omni**, supporting plain text, TLS, and mTLS connections for local/self-hosted or hybrid testing.

**Verified fact vs. vendor claim:**

- _Verified in official Google Cloud docs:_ No stale reads through the Cassandra interface — Spanner ignores the consistency level requested by the Cassandra driver and executes every read and write with strong consistency.
- _Verified in official Google Cloud docs:_ IAM requires `spanner.sessions.create` and `spanner.databases.adapt` to connect through the adapter, plus `spanner.databases.select` / `spanner.databases.write`.
- _Vendor/secondary claim requiring workload testing:_ Zero extra charge for the Cassandra endpoint itself; lightweight transactions (`IF NOT EXISTS`, `IF EXISTS`, `IF CONDITION`) are described as carrying "no performance penalty" compared to ordinary Spanner conditional writes, which still pay standard Spanner transaction and CPU costs.

## Architecture & Operational Mechanics

### 1. Client-Side Adapter & Wire Translation

- Translates CQL v4 wire protocol into Spanner gRPC; listens on `localhost:9042` by default.
- Deployment modes: in-process Java (`google-cloud-spanner-cassandra`), in-process Go (`github.com/googleapis/go-spanner-cassandra/cassandra/gocql`), standalone binary (`cassandra_launcher.go`), or Docker sidecar.
- **Spanner Omni Go client (`spanner.NewCluster(opts)`):** Sets `opts.InstanceType = spanner.Omni`, `opts.SpannerEndpoint` (e.g., `localhost:15000`), and supports `UsePlainText`, `CaCertificate` (TLS), or `ClientCertificate` + `ClientKey` (mTLS).

### 2. Driver Tuning & Pooling Requirements

Because the adapter presents a single endpoint to Cassandra drivers:

- **Disable token-aware routing** (switch to round-robin; token-aware load balancing provides no benefit behind the proxy).
- **Pin protocol version to V4** and **raise request timeouts to >= 5 seconds** (up from DataStax Java driver's 2 s default).
- **Match gRPC channels to concurrency:** One gRPC channel handles up to ~100 concurrent requests; Google recommends provisioning `ceil(concurrent_requests / 100)` channels via `-grpc-channels` and increasing `max-requests-per-connection` (e.g., `32000`, `pool.local.size = 10`).

### 3. Data Model, Partitioning & TTL Shifts

- **Range-sharding vs. hash-partitioning:** Cassandra hashes partition keys evenly across tokens (`-2^63` to `2^63 - 1`), whereas Spanner is range-sharded. Leading primary-key columns that are monotonic (timestamps, time-ordered IDs) cause write hotspots on a single split; keys must lead with high-cardinality values.
- **Unified SQL + CQL surface:** Cassandra tables are ordinary Spanner tables (`int`/`bigint` -> `INT64`, `text`/`uuid` -> `STRING(MAX)`, `map` -> `JSON`, `set`/`list` -> `ARRAY`), so analytical SQL queries run directly over CQL-written tables without ETL.
- **Row-level TTL only:** Unlike Cassandra cell-level TTL, Spanner expires entire rows via a `TIMESTAMP` column, `ADD ROW DELETION POLICY (OLDER_THAN(ExpiredAt, INTERVAL 0 DAY))`, and `SET OPTIONS (cassandra_ttl_mode = 'row')` (with optional `cassandra_default_ttl`). Background deletion typically completes within **72 hours** after expiration; queries that must hide expired rows immediately need an explicit predicate.
- **CQL surface gaps:** UDTs, tuples, and CQL DDL are not supported; `CAST` rejects constant arguments; `min`, `max`, and `count(column)` exclude duration and collection columns.

### 4. Migration Path & Validation

Google's migration workflow pairs:

1. Schema conversion via the Spanner Migration Tool (SMT) Cassandra-to-Spanner converter (redesigning monotonic keys).
2. Dual writes through the ZDM Proxy with the Cassandra-Spanner Proxy sidecar.
3. Historical backfill and token-range parallel row-matching validation (sample scripts for <10M rows; custom token-range validators for >10M rows).
4. Cutover and SMT reverse-replication failover planning.

Note on Amazon Keyspaces comparison (from Dec 28–30, 2026 benchmarks/analyses): Keyspaces supports `LOCAL_ONE` / `ONE` / `LOCAL_QUORUM` read consistency and pre-warmed throughput (since Jan 28, 2026), and changed range deletes to asynchronous on July 1, 2026 (whereas Spanner enforces strong consistency on all CQL operations and exposes GoogleSQL over the same table).

## Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Atlas`)

- **Spanner Omni local/CI parity:** The Dec 2026 `go-spanner-cassandra` Omni mode lets Go services test CQL-compatible paths against local Spanner Omni with mTLS before touching GCP regional/multi-region Spanner.
- **Dual-protocol escape hatch (portability):** For `Fleet` or `Super` services that might need a stressed-exit DR path or multi-cloud portability between Apache Cassandra, ScyllaDB, and Spanner, the CQL v4 subset defines the safe lowest-common-denominator schema boundary — **avoiding UDTs, tuples, cell-level TTL, and monotonic leading keys**.
- **Failure modes & gotchas to guard against:**
  - Silent hotspot regressions when porting `(sensor_id, event_time)` or time-ordered IDs without key-prefix redistribution.
  - Phantom reads of expired TTL rows during the up-to-72-hour background deletion window.
  - Stalled connection pools if drivers keep default 2 s timeouts or token-aware routing against the single-node adapter endpoint.

## Cross-Links (Sibling Articles in `databases-authz-infra/`)

- [GCP Spanner Late 2026: Default Isolation, Parameterized Views, Queues & Direct Connectivity](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)
- [Spanner Omni Developer vs. CockroachDB 26.4 Self-Hosted Eval for Fleet & Super](./spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super.md)
- [Apache Cassandra 5.0 to 6.0 (2025–2026): Accord (CEP-15), TCM, SAI, Vectors, BTI SSTables](./apache-cassandra-50-to-60-2025-2026-accord-cep15-tcm-sai-vectors-bti-sstables-and-vs-scylladb-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
- [GCP Bigtable (2025–2026): GoogleSQL, Continuous Materialized Views & Tiered Storage](./gcp-bigtable-2025-2026-googlesql-continuous-materialized-views-logical-authorized-views-in-memory-and-tiered-storage-and-distributed-counters-vs-spanner-scylladb-and-slatedb-2026.md)

## Follow-Up Queue Items

- Audit `spanner-mcp` server auto-enablement behavior (enabled automatically on Spanner enablement after March 17, 2026 per Dec 17, 2026 release notes) for AuthZ/IAM blast radius in `Fleet`.
- Evaluate ZDM Proxy + Spanner Migration Tool reverse-replication latency and mismatch detection on >10M row synthetic datasets.
