# Research Supplement: Discovery & Capability-Preserving Graph Search (Track I §7)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§7 _Cross-Namespace Discovery & Capability-Preserving Graph Search_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `I13` (Embedded & hub full-text search — SQLite FTS5 & Tantivy), `I14` (Partitioned vector search — HNSW isolation), `I15` (Capability-preserving pre/post-filtering & zero authority leaks — Zanzibar ReBAC lineage)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track I §7 proposed a four-layer zero-monopoly discovery fabric and a three-profile search architecture (`Tantivy` + `FTS5` + partitioned vectors) that must never leak unauthorized graph nodes or inverse document frequency (IDF) statistics across capability boundaries. This supplement grounds those search profiles in primary documentation for [SQLite FTS5](https://www.sqlite.org/fts5.html), [Tantivy](https://github.com/quickwit-oss/tantivy), [hnswlib](https://github.com/nmslib/hnswlib), and [Google Zanzibar](https://research.google/pubs/zanzibar-googles-consistent-global-authorization-system/).

## 2. Local-First & Hub Full-Text Search Profiles (`I13`)

| Profile                 | Engine                                             | Deployment Fit in `id`                                | Capability Boundary Pattern                                                                                                           |
| ----------------------- | -------------------------------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| Local-first single-node | [SQLite FTS5](https://www.sqlite.org/fts5.html)    | Local desktop/mobile node and 2–8 friend P2P worlds   | Per-world or per-viewer SQLite virtual table indexed strictly from already-authorized local Track B projections                       |
| Heavy-use community hub | [Tantivy](https://github.com/quickwit-oss/tantivy) | Multi-tenant Rust hub serving 1,000+ concurrent users | Segment-partitioned indexes keyed by capability realm / namespace; custom Rust `Collector` enforces capability bitsets before scoring |

- **IDF Side-Channel Mitigation**: Shared global inverted indexes leak the existence of private terms via BM25 inverse document frequency scores. High-confidentiality realms in `id` MUST either maintain isolated per-realm Tantivy index directories or disable cross-realm IDF normalization when combining public and private search results.

## 3. Partitioned Vector Search with HNSW (`I14`)

Approximate Nearest Neighbor (ANN) graphs such as [hnswlib](https://github.com/nmslib/hnswlib) traverse multi-layer proximity graphs whose edges connect semantically similar vectors.

- **Why Post-Filtering Fails Under Strict Capabilities**: Building a single global HNSW graph across all tenants and post-filtering results after `k`-NN traversal suffers from two flaws: (1) recall collapses when a caller holds access to `< 1%` of vectors, and (2) graph traversal hops through unauthorized neighbors can leak timing/structure signals.
- **Partitioned-by-Realm Strategy**: Partition HNSW graphs by coarse capability scope (e.g., public catalog, per-world, per-group) and merge top-`k` candidates across only the realms present in the caller's attenuated capability set.

## 4. Capability-Preserving Filtering & Zanzibar Lineage (`I15`)

[Google's Zanzibar paper](https://research.google/pubs/zanzibar-googles-consistent-global-authorization-system/) demonstrates how relationship-based access control (ReBAC) achieves consistent, low-latency authorization checks (`Check`, `Expand`) bound to explicit consistency tokens (`Zookies`) to prevent the **new-enemy problem** (stale ACLs allowing access to newly restricted content).

- **Mapping to `id`**: Track B journal checkpoints serve as natural `Zookie`-equivalent monotonic consistency tokens. Every search index segment records the highest Track B checkpoint epoch it has ingested; search results MUST verify caller capabilities at or after that checkpoint epoch so revoked capabilities never surface cached hits.

## 5. Primary Sources (Verified Live 2026-12-11)

- [Tantivy — Full-Text Search Engine Library in Rust](https://github.com/quickwit-oss/tantivy)
- [SQLite FTS5 Extension Documentation](https://www.sqlite.org/fts5.html)
- [Zanzibar: Google's Consistent, Global Authorization System](https://research.google/pubs/zanzibar-googles-consistent-global-authorization-system/)
- [hnswlib — Header-Only C++/Python Library for Fast Approximate Nearest Neighbors](https://github.com/nmslib/hnswlib)
