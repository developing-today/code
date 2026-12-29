# Google Monarch: Planet-Scale In-Memory Time Series Database (PVLDB 2020)

- **Track / Cells**: Track A (`A253`, `A254`, `A255`)
- **Batch**: `21513-b191` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Availability-First Trade-Offs

Monarch (Adams et al., _PVLDB 13(12): 3181-3194, 2020_) is Google's multi-tenant, globally distributed in-memory time series database used for real-time monitoring and alerting at planet scale (storing close to a petabyte of compressed time series in memory, ingesting terabytes per second, and serving millions of queries per second).

- **AP over CP for monitoring**: Because Monarch monitors foundational storage systems (such as Bigtable, Colossus, and Spanner), it cannot rely on those systems in its critical ingestion or alerting path. Monarch prioritizes high availability, low-latency freshness, and partition tolerance over strict global consistency, explicitly surfacing metadata when query results are partial or potentially incomplete during network partitions.

## 2. Hierarchical Zone/Root Architecture

Monarch combines **autonomous regional zones** (for local collection, storage, and alerting resilience) with a **global management and query layer**:

- **State components**:
  - **Leaves**: Store compressed time series data in memory, partitioned by lexicographic target ranges.
  - **Recovery logs**: Persist incoming monitoring data on disk so leaves can recover after crashes and feed long-term repositories.
  - **Configuration servers**: A global Spanner-backed configuration service mirrored into each zone so zones remain operable even if disconnected from the global control plane.
- **Ingestion components**:
  - **Ingestion routers**: Deployed across clusters to accept pushed client writes and route them to leaf routers in the appropriate zone based on target location fields.
  - **Leaf routers & range assigners**: Leaf routers forward writes to the leaf currently assigned a target key range; range assigners dynamically rebalance lexicographic target ranges across leaves to mitigate hot spots.
  - **Collection aggregation**: Aggregates high-cardinality metrics during ingestion before leaf storage when only rolled-up dimensions are needed.
- **Query components**:
  - **Root mixers and zone mixers**: Form a three-level query evaluation tree (root mixer -> zone mixers -> leaves) that fans out sub-queries and merges partial aggregations.
  - **Index servers**: Maintain per-zone and per-leaf inverted indexes to prune sub-queries that do not match target/metric predicates.

## 3. Schematized Relational Time Series Data Model

Unlike schemaless string-keyed monitoring stores, Monarch enforces a typed relational schema per table:

- Each time series key combines **target fields** (identifying the monitored entity, including a location field for zonal routing) and **metric fields** (identifying dimensions such as RPC service and command).
- Target strings concatenate the target schema name and ordered target field values, enabling **lexicographic range sharding** across tens of thousands of leaves per zone.
- Supported value types include `boolean`, `int64`, `double`, `string`, compact `distribution` histograms, and tuples.

## 4. Primary Sources

- Adams et al., _Monarch: Google's Planet-Scale In-Memory Time Series Database_, PVLDB 13(12): 3181-3194 (2020): https://www.vldb.org/pvldb/vol13/p3181-adams.pdf
- DOI Record (`10.14778/3181-3194`): https://doi.org/10.14778/3181-3194
  Monarch (Adams et al., _PVLDB 13(12): 3181-3194, 2020_) is Google's multi-tenant, globally distributed in-memory time series database used for real-time monitoring and alerting at planet scale (storing close to a petabyte of compressed time series in memory, ingesting terabytes per second, and serving millions of queries per second).
- Adams et al., _Monarch: Google's Planet-Scale In-Memory Time Series Database_, PVLDB 13(12): 3181-3194 (2020): https://www.vldb.org/pvldb/vol13/p3181-adams.pdf
