# Track H Supplement (H64-H66): PostgreSQL BRIN Indexes -- pages_per_range, autosummarize & Operator Classes

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, Query Execution & Persistence) -- `H64`, `H65`, `H66`
- **Created**: 2026-12-12T07:37:00Z

## 1. Scope & Motivation

On multi-hundred-gigabyte append-only tables (event logs, audit trails, telemetry,
time-series), a B-tree index on `created_at` or monotonic IDs can consume tens of
gigabytes of RAM and write amplification. PostgreSQL's Block Range Index (BRIN)
stores compact summary metadata per contiguous group of heap pages (`pages_per_range`),
shrinking index size by orders of magnitude while still letting bitmap index scans
skip non-matching table ranges.

## 2. BRIN Architecture, Parameters & Operator Classes (`H64`)

| Knob / Operator Class                                             | Behavior                                                                                                                      | When to Use                                                                                                                             |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **`pages_per_range`** (default `128`, i.e., 1 MiB of 8 KiB pages) | Controls how many heap pages each BRIN summary entry covers; smaller values yield finer pruning at slightly larger index size | Tune down (e.g., `16`-`64`) on high-cardinality or moderately clustered tables; keep `64`-`128` on strictly append-only time-series     |
| **`autosummarize = on`** (default `off`)                          | Requests autovacuum to summarize a filled page range as soon as the first tuple lands in the next range                       | Enable on active append-only tables so recent tail ranges do not remain unsummarized until the next table `VACUUM`                      |
| **`minmax_ops`** (default)                                        | Stores a single `(min, max)` pair per block range                                                                             | Best for strictly monotonic columns (`created_at`, `BIGSERIAL`, UUIDv7)                                                                 |
| **`minmax_multi_ops`**                                            | Stores multiple smaller `(min, max)` intervals per block range                                                                | Tolerates occasional out-of-order inserts or outliers without blowing up a whole range's bounds                                         |
| **`bloom_ops`**                                                   | Builds a Bloom filter over 32-bit hashes of values in the range (equality `=` only)                                           | Useful for poorly correlated or random equality-lookup columns (e.g., UUIDv4, tenant/device IDs) with bounded distinct values per range |

Primary references:

- PostgreSQL Documentation -- BRIN Indexes (`pages_per_range`, `autosummarize`, maintenance functions): https://www.postgresql.org/docs/current/brin.html
- PostgreSQL Documentation -- BRIN Built-in Operator Classes (`minmax`, `minmax-multi`, `bloom`): https://www.postgresql.org/docs/16/brin-builtin-opclasses.html

## 3. Lossy Scans, Correlation Drift & Maintenance (`H65`)

- **Lossy Bitmap Recheck**: BRIN only narrows the scan to candidate page ranges;
  the executor still reads and rechecks every tuple inside matching ranges. If
  physical correlation (`pg_stats.correlation`) degrades due to frequent `UPDATE`
  or `DELETE` + page reuse, range bounds overlap and BRIN degrades toward a full
  sequential scan.
- **Unsummarized Tail Ranges**: Newly appended ranges are not indexed until
  summarized by `VACUUM`, `autosummarize`, or `brin_summarize_new_values(regclass)`.
  Unsummarized ranges are always scanned unconditionally.
- **Stale Bounds After Deletes/Updates**: Removing outlier rows does not shrink an
  existing BRIN range's `min`/`max` automatically; use `brin_desummarize_range`
  followed by summarization (or `REINDEX`) if historical ranges drift.

## 4. Indexing Guidelines for ID (`H66`)

1. **Use BRIN on Large Append-Only Time/Sequence Tables Instead of B-Tree**:
   Pair `USING brin (created_at timestamp_minmax_multi_ops)` with
   `WITH (pages_per_range = 32, autosummarize = on)` for event/audit tables where
   queries filter by time windows.
2. **Verify `pg_stats.correlation` Before Choosing `minmax_ops`**: Only rely on
   `minmax` when physical correlation is near `+/-1.0`; switch to
   `minmax_multi_ops` for slight out-of-order arrival or `bloom_ops` for equality
   lookups on unclustered keys.
3. **Monitor Autovacuum Summarization Logs**: Watch for
   `request for BRIN range summarization ... was not recorded` under heavy ingest
   and schedule `brin_summarize_new_values` if needed.
   | Knob / Operator Class | Behavior | When to Use |
   | --- | --- | --- |
   | **`pages_per_range`** (default `128`, i.e., 1 MiB of 8 KiB pages) | Controls how many heap pages each BRIN summary entry covers; smaller values yield finer pruning at slightly larger index size | Tune down (e.g., `16`-`64`) on high-cardinality or moderately clustered tables; keep `64`-`128` on strictly append-only time-series |
   | **`autosummarize = on`** (default `off`) | Requests autovacuum to summarize a filled page range as soon as the first tuple lands in the next range | Enable on active append-only tables so recent tail ranges do not remain unsummarized until the next table `VACUUM` |
   | **`minmax_ops`** (default) | Stores a single `(min, max)` pair per block range | Best for strictly monotonic columns (`created_at`, `BIGSERIAL`, UUIDv7) |
   | **`minmax_multi_ops`** | Stores multiple smaller `(min, max)` intervals per block range | Tolerates occasional out-of-order inserts or outliers without blowing up a whole range's bounds |
   | **`bloom_ops`** | Builds a Bloom filter over 32-bit hashes of values in the range (equality `=` only) | Useful for poorly correlated or random equality-lookup columns (e.g., UUIDv4, tenant/device IDs) with bounded distinct values per range |
