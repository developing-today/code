# Track H Supplement (H58-H60): PostgreSQL pg_trgm Trigram Indexing, GIN fastupdate & Pending-List Latency Control

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Data Systems, Storage, Indexing & Query Engines) -- `H58`, `H59`, `H60`
- **Created**: 2026-12-12T05:35:30Z

## 1. Scope & Motivation

Substring (`ILIKE '%term%'`), regex, and fuzzy-matching queries over identifiers,
display names, and document metadata cannot use standard B-tree prefix scans.
PostgreSQL's `pg_trgm` extension accelerates these queries via trigram extraction
paired with GIN or GiST indexes, while GIN's `fastupdate` pending list introduces
distinct write-throughput versus tail-latency trade-offs.

## 2. `pg_trgm` Operator Classes & Thresholds (`H58`)

`pg_trgm` decomposes alphanumeric text into 3-character trigrams and exposes three
GUC similarity thresholds:

- `pg_trgm.similarity_threshold` (default `0.3`) for `%` (`similarity(text, text)`).
- `pg_trgm.word_similarity_threshold` (default `0.6`) for `<%` / `%>`.
- `pg_trgm.strict_word_similarity_threshold` (default `0.5`) for `<<%` / `%>>`.

| Index Method | Operator Class  | Lookup Behavior                                                            | Update Cost                                       | Best Workload Fit                                 |
| ------------ | --------------- | -------------------------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------- |
| **GIN**      | `gin_trgm_ops`  | Exact inverted posting lists; fast reads                                   | Slower direct updates unless `fastupdate = on`    | Read-heavy substring/fuzzy search                 |
| **GiST**     | `gist_trgm_ops` | Lossy bitmap signature (`siglen`, default 12 bytes); heap recheck required | Faster updates; supports KNN `ORDER BY col <-> q` | Write-heavy tables or top-K nearest-match ranking |

Patterns with no extractable trigrams (for example, queries shorter than 3
characters without word boundaries) degenerate to a full-index scan.

Primary references:

- PostgreSQL `pg_trgm` documentation: https://www.postgresql.org/docs/current/pgtrgm.html
- PostgreSQL GIN Indexes & Fast Update: https://www.postgresql.org/docs/current/gin.html
- PostgreSQL `gin_pending_list_limit`: https://www.postgresql.org/docs/current/runtime-config-client.html
- PostgreSQL `CREATE INDEX` storage parameters: https://www.postgresql.org/docs/current/sql-createindex.html

## 3. GIN `fastupdate` & `gin_pending_list_limit` Mechanics (`H59`)

Because one inserted or updated row can generate dozens of trigram keys, GIN
defaults to `fastupdate = on`, appending new entries into an unsorted pending list.
The pending list is flushed into the main inverted tree in bulk during `VACUUM`,
`ANALYZE`, an explicit `gin_clean_pending_list()`, or synchronously by the next
writer that pushes the list past `gin_pending_list_limit` (default `4MB`).

Operational failure modes:

- **Search degradation**: Every GIN query must scan the entire unsorted pending
  list in addition to the main tree.
- **Tail-latency spikes**: Whichever foreground write crosses `4MB` pays the full
  bulk-flush cost inline.

## 4. Storage & Indexing Guidelines for ID (`H60`)

1. **Choose `fastupdate = off` for Latency-Sensitive Tables**: When consistent
   p99 write and read latency matters more than raw bulk-insert throughput, create
   the index with `WITH (fastupdate = off)`.
2. **Bound Per-Index Pending Lists Where `fastupdate = on`**: Override the 4MB
   default with a smaller per-index `gin_pending_list_limit` (e.g., `512` kB to
   `1024` kB) and tune autovacuum aggressiveness so background workers flush
   entries before foreground writers hit the cap.
3. **Prefer `CREATE INDEX CONCURRENTLY` & Bulk-Load Hygiene**: Build production
   trigram indexes with `CREATE INDEX CONCURRENTLY`, and raise
   `maintenance_work_mem` during initial builds because GIN build time is highly
   sensitive to available sort memory.
   | Index Method | Operator Class | Lookup Behavior | Update Cost | Best Workload Fit |
   | --- | --- | --- | --- | --- |
   | **GIN** | `gin_trgm_ops` | Exact inverted posting lists; fast reads | Slower direct updates unless `fastupdate = on` | Read-heavy substring/fuzzy search |
   | **GiST** | `gist_trgm_ops` | Lossy bitmap signature (`siglen`, default 12 bytes); heap recheck required | Faster updates; supports KNN `ORDER BY col <-> q` | Write-heavy tables or top-K nearest-match ranking |
