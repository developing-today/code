# Google Napa (VLDB 2021): Scalable Data Warehousing with Queryable Timestamps

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b214` / Track A (`A283`-`A285`)
- **Primary References**:
  - A. Agiwal, K. Lai, G. N. B. Manoharan, I. Roy, J. Sankaranarayanan, H. Zhang, T. Zou, M. Chen, Z. Chen et al., _Napa: Powering Scalable Data Warehousing with Robust Query Performance at Google_, PVLDB 14(12): 2986-2998, 2021 (`http://www.vldb.org/pvldb/vol14/p2986-sankaranarayanan.pdf`, doi:10.14778/3476311.3476377).
  - J. Sankaranarayanan et al., _Progressive Partitioning for Parallelized Query Execution in Napa_, PVLDB 16, 2023 (`https://www.vldb.org/pvldb/vol16/p3475-sankaranarayanan.pdf`).

## 1. Core Design Trade-Off: Freshness, Latency, and Cost

Napa powers planetary-scale analytical data warehouses at Google, ingesting tens of GB/s of compressed ETL streams across multi-petabyte tables and serving billions of sub-second queries per day using log-structured merge (LSM) storage across multiple datacenters. Rather than hard-coding one point in the freshness-latency-cost triangle, Napa translates per-database client requirements into internal knobs (materialized view sets, background compaction/processing quotas, and maximum open delta fan-in during query execution).

## 2. Queryable Timestamp (`QT`)

- **Decoupling Query Performance from Storage Ingestion**: Napa introduces the **Queryable Timestamp (`QT`)**, a monotonically advancing live marker representing the latest point in time up to which all ingested deltas have been compacted and materialized to meet the database's query latency target.
- **Freshness Metric**: Current data delay is directly observable as `Now() - QT`. All data up to `QT` is consistently queryable across replicas.
- **Database-Wide Consistency**: Each table maintains its own `QT`; for multi-table consistency (including views joined from upstream tables), the database `QT` advances only to the minimum `QT` across all participating base tables and derived views.

## 3. View Maintenance and Query Optimizations

1. **Three Classes of Materialized Views**:
   - **Full key-prefix match** with the base table: maintained via streaming aggregation without sorting.
   - **Partial key-prefix match** (e.g., base `(A, B, C, D)` vs view `(A, B, D)`): avoids full global re-partitioning.
   - **No shared prefix** (e.g., view `(D, C, A)`): most expensive, requiring both re-partitioning and re-sorting.
2. **Read-Path Acceleration**: Queries preferentially target pre-computed views, push filters from the F1 query engine down to Delta Servers, use B-tree indexes over deltas to prune non-matching delta files, and read `QT` from a periodically refreshed distributed metadata cache (trading slight `QT` staleness to avoid Spanner snapshot reads on every query).
3. **Tail-Latency Tolerance**: On shared infrastructure, Napa tolerates rather than attempts to eliminate tail latency using historical-load datacenter placement, active straggler termination, concurrent task execution, and **RPC hedging** (issuing a duplicate non-streaming RPC to another server after a delay and taking the faster reply).

## 4. Spec-Gen and Verification Implications

- Analytical storage specs should model `QT` advancement explicitly as a gated invariant (advancing only once delta fan-in and view materialization satisfy latency bounds) rather than coupling read visibility directly to raw write commit time.
  - A. Agiwal, K. Lai, G. N. B. Manoharan, I. Roy, J. Sankaranarayanan, H. Zhang, T. Zou, M. Chen, Z. Chen et al., *Napa: Powering Scalable Data Warehousing with Robust Query Performance at Google*, PVLDB 14(12): 2986-2998, 2021 (`http://www.vldb.org/pvldb/vol14/p2986-sankaranarayanan.pdf`, doi:10.14778/3476311.3476377).
  - J. Sankaranarayanan et al., *Progressive Partitioning for Parallelized Query Execution in Napa*, PVLDB 16, 2023 (`https://www.vldb.org/pvldb/vol16/p3475-sankaranarayanan.pdf`).
