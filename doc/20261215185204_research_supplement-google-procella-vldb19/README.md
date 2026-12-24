# Research Supplement: Google Procella (VLDB 2019)

- **Batch**: `21513-b218` (`offset-producer-seat`)
- **Track / Tasks**: Track A (`A289`, `A290`, `A291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - B. Chattopadhyay et al., _Procella: Unifying serving and analytical data at YouTube_, PVLDB 12(12): 2022--2034, 2019 (DOI `10.14778/3352063.3352121`): https://www.vldb.org/pvldb/vol12/p2022-chattopadhyay.pdf
  - Google Research Publication Record: https://research.google/pubs/procella-unifying-serving-and-analytical-data-at-youtube/

## 1. Unified Workload Scope and Disaggregated Architecture (A289)

Procella is a distributed SQL query engine built at Google to unify four historically siloed YouTube data workloads under a single engine serving hundreds of billions of queries per day:

1. **Reporting and dashboarding**
2. **Embedded statistics in pages** (for example, video view counts)
3. **Time-series monitoring**
4. **Ad-hoc analytical queries**

Procella supports both batch and streaming ingestion (including native lambda-architecture querying across real-time and batch tables) and segregates compute (on Borg) from durable storage (on Colossus). Because disaggregated storage adds RPC latency for opening and reading files, Procella Data Servers (DS) maintain multi-tier in-memory caches:

- **Colossus metadata cache**: Caches file handles mapping data blocks to Colossus servers, avoiding repeated name-server open RPCs.
- **Header LRU cache**: Caches file and column headers to eliminate extra round trips during pruning.
- **Data and derived cache**: Caches columnar Artus blocks directly (Artus shares the same representation in memory and on disk, making cache population cheap) alongside derived artifacts such as bloom filters.

## 2. Artus Columnar Format (A290)

While Procella can query external formats such as Capacitor, most tables use **Artus**, a custom columnar format designed for both low-latency point lookups and wide analytical scans:

- **Custom adaptive encodings**: Avoids generic block compression algorithms like LZW so queries can seek directly to individual rows without decompressing entire blocks; applies multi-pass adaptive encodings (dictionary, run-length, delta) and chooses binary-searchable encodings for sorted columns.
- **Nested and repeated fields**: Stores a separate column per parent/child field recording child occurrence counts (0 or 1 for optional fields; non-negative integer for repeated fields), avoiding repetition/definition level overhead on leaf-only storage.
- **Rich header metadata and indexing**: Embeds schema, sort order, min/max bounds, detailed encoding descriptors, bloom filters, and optional inverted indexes in headers, enabling aggressive file and row-group pruning on range-partitioned primary keys without reading column payloads.

## 3. Superluminal Engine, Virtual Tables, and Tail-Latency Control (A291)

### Superluminal Evaluation Engine

Because runtime JIT compilation overhead can become a bottleneck for high-QPS serving queries, Procella's **Superluminal** engine instead uses **C++ template metaprogramming** for compile-time code generation:

- Processes data in vectorized, CPU-cache-aware columnar blocks with no intermediate row materialization.
- Operates natively on underlying Artus encodings and preserves encodings across function evaluation whenever possible.
- Dynamically combines filters and pushes them all the way down to scan nodes so each column scans only its required row subset independently.

### Virtual Tables and Tail-Latency Controls

- **Virtual tables**: Support index-aware aggregate selection (matching query predicates against table clustering and partitioning layout, not merely table size) and stitched queries across multiple backing tables.
- **Tail-latency mitigation**: Root Servers (RS) track dynamic DS response quantiles and issue hedged backup RPCs to secondary Data Servers when requests lag; RS also rate-limits large batch fan-out and attaches request priorities so DS can isolate high-priority serving queries on dedicated thread pools.

## 4. Implementation Checklist for Spec-Gen Tooling

- Separate serving-latency paths from batch-scan paths via explicit request prioritization and hedged RPCs when designing unified OLAP/serving query engines.
- Preserve identical on-disk and in-memory columnar layouts and push predicates onto header min/max/bloom metadata before reading payload blocks.
- Prefer compile-time vectorized kernels over per-query JIT compilation when sub-millisecond serving QPS must coexist with ad-hoc analytical queries.
