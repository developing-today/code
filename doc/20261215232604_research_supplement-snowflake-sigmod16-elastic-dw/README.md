# The Snowflake Elastic Data Warehouse (Dageville et al., SIGMOD 2016)

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track A (`A301`-`A303`)
- **Batch**: `21513-b227` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Architectural Thesis

Traditional shared-nothing data warehouses tightly couple local storage and compute on fixed clusters, forcing expensive data redistribution during resizes and leaving compute idle or bottlenecked under bursty cloud workloads. Snowflake (Dageville, Cruanes, Zukowski et al., SIGMOD 2016; DOI `10.1145/2882903.2903741`) replaces this with a **three-tier service-oriented architecture** built natively for cloud object storage and elastic VMs:

1. **Data Storage**: Immutable table files and query results persisted in Amazon S3 (11-9s durability, HTTP PUT/GET/DELETE with byte-range reads).
2. **Virtual Warehouses (VWs)**: Ephemeral, single-tenant clusters of EC2 worker nodes ("T-shirt sizes" from X-Small upward) providing pure elastic compute. Creating, resizing, or suspending a VW does not affect database state.
3. **Cloud Services**: Multi-tenant, stateless control plane (access control, Cascades-style top-down cost-based query optimizer, transaction manager, metadata catalog) backed by a replicated transactional key-value store (FoundationDB).

## 2. Storage Layout, MVCC, and Pruning

- **PAX Hybrid-Columnar Micro-Partitions**: Tables are horizontally partitioned into immutable ~16 MB files (micro-partitions). Within each file, column values are grouped and compressed independently so scans issue S3 byte-range GETs for only referenced columns.
- **No Update-in-Place**: Because object stores disallow in-place writes, DML operations write new micro-partition files and atomically update the table's file-list metadata in the transactional key-value store.
- **MVCC Snapshot Isolation and Time Travel**: Versioning table file lists enables Snapshot Isolation (SI) for concurrent readers and writers, zero-copy cloning, and historical Time Travel queries without worker-side lock managers.
- **Index-Free Pruning**: Rather than maintaining explicit B-tree indexes, Snowflake automatically tracks per-micro-partition metadata (min/max values, distinct counts) on load and prunes non-matching files during compilation and execution.

## 3. Virtual Warehouse Execution and Caching

- **Consistent Hashing + File Stealing**: Each worker caches previously read S3 micro-partition column chunks on local SSD. Files are assigned to workers via consistent hashing so cache locality survives node churn; if a worker lags (straggler or skew), idle peers perform deterministic **file stealing** directly from S3 rather than stalling on the slow node.
- **Push-Based Vectorized Execution**: Operators process batches of a few thousand rows in columnar vectors and push batches downstream (avoiding Volcano iterator virtual-call overhead and intermediate materialization). Workers have **no buffer pool** and **no transaction manager** because queries run over an immutable file set; blocking operators (join, group-by, sort) spill to local SSD (and S3 if needed) when memory is exhausted.

## 4. Semi-Structured Data (`VARIANT`, `ARRAY`, `OBJECT`)

- **Schema-on-Load Optimization**: JSON, Avro, and XML documents load directly into `VARIANT` columns without pre-defined schemas. Snowflake encodes values in a compact, self-describing binary format where child extraction uses zero-copy pointers and SQL `LATERAL FLATTEN` pivots nested arrays into relational rows.
- **Automatic Columnarization**: Frequently occurring sub-paths within `VARIANT` documents are automatically inferred and extracted into hidden typed columnar sub-columns inside micro-partitions, giving semi-structured queries full pruning and vectorized scan speed.

## 5. Continuous Availability and Zero-Downtime Upgrades

Because Cloud Services are stateless and all hard state is versioned in the replicated key-value store, multiple service versions can run side-by-side. This enables **weekly online upgrades** without downtime and survives full datacenter failures via cross-AZ replication.

## 6. Key Design Takeaways

1. Disaggregating durable object storage from ephemeral compute lets workloads scale concurrency and compute independently while eliminating storage-to-compute rebalancing.
2. Consistent-hashed local SSD caches paired with S3 fallback/file stealing bridge the latency gap between object storage and local disks without making workers stateful.
3. Immutable PAX micro-partitions unify columnar compression, MVCC Snapshot Isolation, and automatic metadata pruning under a single file abstraction.

## 7. Primary Sources

- Dageville et al., "The Snowflake Elastic Data Warehouse" (SIGMOD 2016): https://www.cs.cmu.edu/~15721-f24/papers/Snowflake.pdf
- CMU 15-721 Snowflake SIGMOD 2016 Architecture Slides: https://15721.courses.cs.cmu.edu/spring2018/slides/25-snowflake.pdf
