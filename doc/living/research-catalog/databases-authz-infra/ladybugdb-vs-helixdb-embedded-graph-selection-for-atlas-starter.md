# LadybugDB vs. HelixDB Embedded Graph Selection for Atlas (Starter Draft)

- **Slug**: `ladybugdb-vs-helixdb-embedded-graph-selection-for-atlas-starter`
- **Category**: Embedded Graph Databases & Local-First Storage
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Post-Kuzu Embedded Graph Databases (2026): LadybugDB (OLAP Columnar) vs. HelixDB (Rust/SlateDB OLTP Graph-Vector)](./kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Define the post-Kuzu embedded graph decision rule for `atlas` and `id`:

1. **OLAP / Parquet-Zero-Copy Track (LadybugDB)**: Benchmark LadybugDB's March 2026 no-copy Arrow/DuckDB/Parquet attachment and multi-label Cypher traversals for read-heavy analytical graphs.
2. **OLTP / Rust Graph-Vector Track (HelixDB)**: Prototype HelixDB (`Client.embedded` + `Client.embeddedReader`) over SlateDB/R2 for high-frequency single-node agent writes, documenting SDK migration costs where `POST /v2/cypher` omits `MERGE` and variable-length paths.
