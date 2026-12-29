# Research Supplement: Apache Arrow, Embedded DataFusion, and Vectorized Columnar Queries (Track B: B40-B42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B40 Apache Arrow columnar in-memory format and C Data Interface zero-copy FFI, B41 Apache DataFusion pure-Rust SQL and DataFrame engine, B42 DuckDB vectorized execution vs. OLTP row stores for local-first analytical lenses)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Row-oriented stores (SQLite, LMDB) excel at point lookups and transactional journal appends, yet users running aggregations, timelines, or faceted dashboards over hundreds of thousands of ID records hit row-scan bottlenecks:

1. How does Apache Arrow's columnar memory layout and C Data Interface enable zero-copy data exchange between Rust engines, Parquet files, and external plugins?
2. What capabilities does Apache DataFusion provide as an embeddable pure-Rust query engine without pulling in a C++ runtime?
3. How do DuckDB and DataFusion compare when adding local-first analytical views alongside an OLTP journal?

## 2. Primary Source Findings

### 2.1 Apache Arrow Columnar Layout and C Data Interface (B40)

Apache Arrow defines a language-independent, cache-aligned columnar memory layout (contiguous value buffers, validity bitmaps, and offset buffers) optimized for SIMD vectorization and zero-copy slicing (see [Apache Arrow Columnar Format](https://arrow.apache.org/docs/format/Columnar.html)).

- **Zero-copy FFI**: The Arrow C Data Interface specifies two small C structs (`ArrowSchema`, `ArrowArray`) with explicit release callbacks, letting Rust, C++, Python, and WASM hosts pass multi-megabyte record batches across language boundaries with zero serialization overhead (see [Apache Arrow C Data Interface](https://arrow.apache.org/docs/format/CDataInterface.html)).

### 2.2 Apache DataFusion in Pure Rust (B41)

Apache DataFusion is an extensible, pure-Rust query execution engine built natively on Apache Arrow, supporting SQL, DataFrames, custom `TableProvider` traits, predicate/projection pushdown, and streaming Parquet/CSV/JSON scans (see [Apache DataFusion](https://datafusion.apache.org/) and [apache/datafusion Repository](https://github.com/apache/datafusion)).

- **Custom table providers**: An ID workspace can implement `TableProvider` directly over its journal projections or Parquet snapshots, exposing ad-hoc SQL/analytics queries inside the same Rust binary with full async Tokio integration and capability-checked table access.

### 2.3 DuckDB Vectorized Execution (B42)

DuckDB is an embeddable C++ analytical database featuring a vectorized execution engine (processing 2,048-element column vectors per operator step to stay within CPU L1/L2 cache), native Parquet/Arrow integration, and rich SQL extensions (see [DuckDB Internals Overview](https://duckdb.org/docs/stable/internals/overview.html)).

- **Embeddability trade-off**: DuckDB offers unmatched out-of-the-box SQL completeness and local single-file columnar storage, at the cost of a large C++ build dependency; DataFusion stays 100% pure Rust (easier cross-compilation and WASM/sandbox integration) and shines when querying external Parquet files or custom in-memory Rust tables.

## 3. Comparative Summary

| Engine            | Implementation  | Zero-Copy Arrow           | Storage Model                         | Best Fit in ID                                            |
| ----------------- | --------------- | ------------------------- | ------------------------------------- | --------------------------------------------------------- |
| SQLite (OLTP)     | Small C library | Via conversion            | Row-oriented B-tree + WAL             | Point lookups, local metadata, transactional state        |
| Apache DataFusion | Pure Rust       | Native (`RecordBatch`)    | Pluggable (`TableProvider` + Parquet) | Embedded Rust analytical lenses and custom virtual tables |
| DuckDB            | C++ library     | Native (C Data Interface) | Single-file columnar + Parquet        | Heavy offline BI/data-science workspaces                  |

## 4. Design Takeaways for ID

1. **Keep OLTP journals and OLAP projections separate**: Never force analytical aggregations over raw row-by-row journal scans; materialize append-only Parquet/Arrow snapshots or incremental columnar projections for heavy dashboards.
2. **Standardize analytical exchange on Arrow `RecordBatch`**: Using Arrow schemas as the interchange contract between storage projections, DataFusion queries, and UI table/chart renderers avoids repeated JSON/row serialization.
3. **Prefer pure-Rust DataFusion for core embedded queries**: Implementing capability-scoped `TableProvider` adapters in DataFusion keeps ID's build chain pure Rust while remaining Arrow-interoperable with external tools like DuckDB.

## 5. References

1. [Apache Arrow Columnar Format Specification](https://arrow.apache.org/docs/format/Columnar.html)
2. [Apache Arrow C Data Interface Specification](https://arrow.apache.org/docs/format/CDataInterface.html)
3. [Apache DataFusion Query Engine](https://datafusion.apache.org/)
4. [apache/datafusion GitHub Repository](https://github.com/apache/datafusion)
5. [DuckDB Internals Overview](https://duckdb.org/docs/stable/internals/overview.html)
   | Engine | Implementation | Zero-Copy Arrow | Storage Model | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | SQLite (OLTP) | Small C library | Via conversion | Row-oriented B-tree + WAL | Point lookups, local metadata, transactional state |
   | Apache DataFusion | Pure Rust | Native (`RecordBatch`) | Pluggable (`TableProvider` + Parquet) | Embedded Rust analytical lenses and custom virtual tables |
   | DuckDB | C++ library | Native (C Data Interface) | Single-file columnar + Parquet | Heavy offline BI/data-science workspaces |
