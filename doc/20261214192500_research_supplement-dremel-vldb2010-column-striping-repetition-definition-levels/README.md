# Research Supplement: Google Dremel (VLDB 2010) -- Column Striping & Serving Trees

- **Batch**: `21513-b171` (`code-producer-seat`)
- **Track / Cells**: Track A (`A226`-`A228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Dremel: Interactive Analysis of Web-Scale Datasets (Melnik, Gubarev, Long, Romer, Shivakumar, Tolton, Vassilakis; VLDB 2010)](https://research.google.com/pubs/archive/36632.pdf) and its [Communications of the ACM Research Highlights edition (Vol. 54, No. 6)](https://static.googleusercontent.com/media/research.google.com/en//pubs/archive/37217.pdf). It details Dremel's strongly typed nested data model, lossless columnar encoding using repetition and definition levels, finite-state machine (FSM) record assembly, and distributed serving-tree query execution.

## 2. Nested Record Data Model & Repetition/Definition Levels (`A226`)

- **Typed nested records**: Dremel operates on read-only, strongly typed nested records where every field is `required` (appears exactly once), `optional` (`?`, may be absent), or `repeated` (`*`, ordered list of zero or more values). Normalizing web-scale nested documents into flat relational tables is prohibitively expensive.
- **Lossless column striping**: Each atomic leaf field is stored sequentially in its own column stripe of compressed blocks, pairing every value (including explicit `NULL` markers for missing optional/repeated ancestors) with two compact bit-packed integers:
  - **Repetition level (`r`)**: Identifies at which repeated field in the field's path the value repeated (`r = 0` marks the start of a new top-level record). For a path with 2 repeated fields (e.g., `Name.Language.Code`), `r` ranges from `0` to `2`.
  - **Definition level (`d`)**: Counts how many optional or repeated fields along the path are actually defined (required fields are always present and omitted from the count). Any `d` strictly smaller than the path's maximum definition level encodes a `NULL` while preserving the exact enclosing ancestor depth.

## 3. Record Disassembly & FSM Record Assembly (`A227`)

- **Selective projection via FSM**: To reconstruct records (or a projected subset of columns) from independent column stripes, Dremel compiles a **Finite-State Machine (FSM)** whose states are field readers and whose transitions `(f, l) -> n` are labeled by the _next_ repetition level `l`.
- **Cheap partial scans**: Starting from field `f`, the transition finds `f`'s ancestor repeating at level `l` and jumps to the first leaf field `n` inside that ancestor. When a query projects only a few fields out of a sparse schema with thousands of columns, Dremel constructs a minimal FSM touching only the requested column stripes.

## 4. Multi-Level Serving Tree Execution (`A228`)

- **Search-inspired serving tree**: Borrowing from distributed web search engines, Dremel routes SQL-like aggregation queries through a multi-level serving tree. A root server rewrites and pushes queries down through intermediate mixers to leaf servers that scan column stripes in parallel, then aggregates partial results back up the tree.
- **Complementing MapReduce**: Dremel executes queries natively without translating them into MapReduce jobs, targeting interactive (<10s) ad-hoc scans and small-to-medium aggregations over multi-terabyte datasets, while working alongside MapReduce for heavy batch ETL.

## 5. Actionable Engineering Takeaways

1. **Adopt Dremel's `(r, d)` bit-packed level encoding (the foundation of Apache Parquet) for sparse nested telemetry**: Enables sub-byte structural overhead and zero-cost skipping of unprojected columns.
2. **Construct projection-specific readers rather than materializing full nested structs**: Rebuilding only queried leaf paths drastically cuts CPU and I/O on wide schemas.
3. **Use tree-structured partial aggregation for interactive OLAP**: Fan-out/fan-in serving trees bound root-node memory and tail latency across thousands of leaf shards.

## 6. References

- [Dremel: Interactive Analysis of Web-Scale Datasets (VLDB 2010 PDF)](https://research.google.com/pubs/archive/36632.pdf)
- [Dremel: Interactive Analysis of Web-Scale Datasets (CACM Research Highlights PDF)](https://static.googleusercontent.com/media/research.google.com/en//pubs/archive/37217.pdf)
- **Selective projection via FSM**: To reconstruct records (or a projected subset of columns) from independent column stripes, Dremel compiles a **Finite-State Machine (FSM)** whose states are field readers and whose transitions `(f, l) -> n` are labeled by the *next* repetition level `l`.
