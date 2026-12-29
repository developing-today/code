# PostgreSQL `btree_gin`: Multicolumn GIN Indexing for Scalar Types

- **Track / Cells**: Track H (`H253`, `H254`, `H255`)
- **Batch**: `21513-b193` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Core Use Case

PostgreSQL's Generalized Inverted Index (GIN) natively indexes composite multi-valued types (`jsonb`, `tsvector`, arrays), whereas standard scalar types (`int4`, `bigint`, `text`, `timestamp`, `uuid`, `numeric`, `inet`) default to B-tree operator classes. Attempting to create a single multicolumn GIN index across both a scalar column and a GIN-native column fails unless `btree_gin` is installed.

- **Multicolumn GIN queries**: `btree_gin` registers GIN operator classes implementing B-tree comparison semantics (`<`, `<=`, `=`, `>=`, `>`) for standard scalar types. When queries consistently filter on **both** a scalar predicate (such as `tenant_id = $1`) and a GIN predicate (such as `tags @> ARRAY['urgent']` or `body_tsv @@ plainto_tsquery(...)`), a single multicolumn GIN index `(tenant_id, tags)` can outperform intersecting two separate indexes via `BitmapAnd`.

## 2. Trade-Offs Versus B-Tree Indexes

- **Never replace a standalone B-tree**: On a single scalar column, a B-tree index is smaller, faster to update, supports `ORDER BY` without sorting, supports index-only scans, and supports B-tree deduplication (`equalimage`). `btree_gin` is justified specifically for **multicolumn GIN** workloads.
- **GIN scan limitations**: GIN indexes are inverted structures optimized for bitmap index scans; they do not support ordered index scans (`ORDER BY`), index-only scans, or `UNIQUE` constraints, and range predicates (`<`, `>`) on scalar columns inside GIN can scan many posting lists compared to B-tree range traversals.
- **Write amplification and pending list**: Like all GIN indexes, updates incur higher write overhead (mitigated by `fastupdate` pending lists, which in turn require periodic `VACUUM` cleanup to avoid latency spikes).

## 3. Practical Verification

- Always validate with `EXPLAIN (ANALYZE, BUFFERS)` that a multicolumn `USING gin (scalar_col, composite_col)` index outperforms a partial index or separate B-tree + GIN indexes with `BitmapAnd`, especially when the scalar column already has high selectivity.

## 4. Primary Sources

- PostgreSQL Documentation (`F.7. btree_gin`): https://www.postgresql.org/docs/current/btree-gin.html
- PostgreSQL Documentation (`11.3. Multicolumn Indexes`): https://www.postgresql.org/docs/current/indexes-multicolumn.html
- PostgreSQL Documentation (`65.1. B-Tree Indexes`): https://www.postgresql.org/docs/current/btree.html
