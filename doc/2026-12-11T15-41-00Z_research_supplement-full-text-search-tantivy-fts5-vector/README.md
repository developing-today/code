# Research Supplement: Local Full-Text and Hybrid Vector Search -- Tantivy, SQLite FTS5, and HNSW (Track B: B31-B33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B31 Tantivy pure-Rust inverted index and BM25, B32 SQLite FTS5 tokenizers and snippet ranking, B33 HNSW and sqlite-vec local hybrid lexical-semantic retrieval)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Local-first workspaces require fast, offline-capable search across notes, code, and structured metadata without shipping private content to external search APIs:

1. When does a dedicated pure-Rust search engine (`tantivy`) outperform embedded SQLite FTS5 for faceted queries, BM25 ranking, and multi-segment merges?
2. How does SQLite FTS5 provide zero-extra-process lexical search with `unicode61`, `porter`, and `trigram` tokenizers inside a single workspace file?
3. How do HNSW approximate nearest-neighbor graphs and `sqlite-vec` enable hybrid lexical + semantic ranking on consumer hardware?

## 2. Primary Source Findings

### 2.1 Tantivy Pure-Rust Inverted Index (B31)

Tantivy is a Lucene-inspired full-text search engine library written in pure Rust (see [quickwit-oss/tantivy Repository](https://github.com/quickwit-oss/tantivy) and [tantivy Crate Documentation](https://docs.rs/tantivy/latest/tantivy/)).

- **Immutable segments and fast fields**: Documents are indexed into immutable inverted-index segments merged asynchronously in the background, paired with columnar _fast fields_ for sub-millisecond range filtering, sorting, and faceting.
- **Rich query DSL**: Supports BM25 scoring, phrase queries, fuzzy Levenshtein matching, regex queries, and custom Rust tokenizers while staying memory-mapped and embeddable directly inside a Rust binary.

### 2.2 SQLite FTS5 Local Search (B32)

SQLite's FTS5 virtual table module embeds full-text indexing inside the same ACID database file that holds workspace metadata (see [SQLite FTS5 Extension](https://www.sqlite.org/fts5.html)).

- **Transactional consistency**: Updates to documents and FTS5 indexes commit in the same SQLite transaction, eliminating dual-write drift between primary storage and search indexes.
- **Built-in tokenizers and snippets**: Supports `unicode61` (diacritic-folding), `porter` stemming, and `trigram` (substring matching for code/CJK), plus built-in `bm25()` ranking and `snippet()` highlight extraction.

### 2.3 HNSW and sqlite-vec Hybrid Retrieval (B33)

Pure lexical search misses synonyms and conceptual matches, while pure vector search misses exact identifiers, error codes, and filenames. Hierarchical Navigable Small World (HNSW) graphs provide logarithmic-time approximate nearest-neighbor search in high-dimensional embedding spaces (see [Efficient and Robust Approximate Nearest Neighbor Search Using HNSW](https://arxiv.org/abs/1603.09320)).

For lightweight single-file deployments, `sqlite-vec` adds vector storage and k-NN search directly as a SQLite extension with float32, int8, and binary quantization (see [asg017/sqlite-vec Repository](https://github.com/asg017/sqlite-vec)). Combining FTS5/Tantivy BM25 scores with vector similarity via Reciprocal Rank Fusion (RRF) yields strong recall on both exact tokens and natural-language queries.

## 3. Comparative Summary

| Engine            | Packaging                        | Transactional Sync       | Query Strengths                                   | Main Trade-Off                                              |
| ----------------- | -------------------------------- | ------------------------ | ------------------------------------------------- | ----------------------------------------------------------- |
| SQLite FTS5       | Built into SQLite DB             | Exact (same ACID tx)     | Exact tokens, trigram substrings, snippets        | Limited faceting and custom scoring compared to Lucene      |
| Tantivy           | Pure Rust library (separate dir) | Eventual (commit/merge)  | Facets, fuzzy match, fast fields, high throughput | Separate index lifecycle to keep in sync with primary store |
| HNSW / sqlite-vec | Embedded index / SQLite ext      | App-managed or SQLite tx | Semantic similarity, synonym recall               | Embedding compute/storage overhead; weaker on exact IDs     |

## 4. Design Takeaways for ID

1. **Default to SQLite FTS5 for small-to-medium single-file workspaces**: Sharing one ACID transaction between metadata and FTS5 avoids index drift and keeps backup/export trivial.
2. **Adopt Tantivy when faceted filtering or high-volume log/corpus search is needed**: Pure-Rust `tantivy` fits naturally into ID's Rust workspace without introducing a JVM or external search daemon.
3. **Keep vector embeddings strictly optional and derived**: Treat semantic embeddings as rebuildable secondary indexes fused with lexical BM25 via RRF so core search remains instant, deterministic, and offline-first.

### Proposed local index selection and recovery contract

- **Stay with FTS5 by default.** Benchmark a representative workspace on the slowest supported device, using the same corpus and query set: exact IDs, ordinary lexical search, and filtered queries during normal writes. Measure p95 query latency, index disk use, and write overhead. Select Tantivy only if a required facet is unavailable in the SQLite path, or FTS5 misses the project's measured budget and Tantivy meets it. There is no fixed document-count cutoff without that evidence.
- **Keep one source of truth.** Update SQLite's searchable projection and its FTS5 rows in the same transaction. Persist a source generation with the projection. Build Tantivy separately from a consistent source snapshot, label it with the source generation and index schema, and make a completed generation visible only after applying subsequent changes (including deletes) or confirming the source did not advance.
- **Recover without the derived index.** Missing, stale, or incompatible Tantivy generations fall back to SQLite lexical results while rebuilding; do not silently serve stale deletions. A workspace backup must be sufficient without the Tantivy directory or embeddings. Check restore by discarding derived data, verifying offline lexical results, and rebuilding against the restored source.
- **Keep optional ranking separate.** Resolve exact IDs before ranking. Use stable result IDs to break lexical ties. If compatible embeddings are available, fuse rankings with Reciprocal Rank Fusion (RRF) as an explicit search mode; missing embeddings must not change default lexical results.

These are design and acceptance criteria, not a claim that the current ID implementation ships both index paths or that a benchmark has established a cutover point.

## 5. References

1. [quickwit-oss/tantivy Repository](https://github.com/quickwit-oss/tantivy)
2. [tantivy Crate Documentation](https://docs.rs/tantivy/latest/tantivy/)
3. [SQLite FTS5 Extension](https://www.sqlite.org/fts5.html)
4. [asg017/sqlite-vec Repository](https://github.com/asg017/sqlite-vec)
5. [Efficient and Robust Approximate Nearest Neighbor Search Using HNSW](https://arxiv.org/abs/1603.09320)

- **Immutable segments and fast fields**: Documents are indexed into immutable inverted-index segments merged asynchronously in the background, paired with columnar _fast fields_ for sub-millisecond range filtering, sorting, and faceting.
  | Engine | Packaging | Transactional Sync | Query Strengths | Main Trade-Off |
  | --- | --- | --- | --- | --- |
  | SQLite FTS5 | Built into SQLite DB | Exact (same ACID tx) | Exact tokens, trigram substrings, snippets | Limited faceting and custom scoring compared to Lucene |
  | Tantivy | Pure Rust library (separate dir) | Eventual (commit/merge) | Facets, fuzzy match, fast fields, high throughput | Separate index lifecycle to keep in sync with primary store |
  | HNSW / sqlite-vec | Embedded index / SQLite ext | App-managed or SQLite tx | Semantic similarity, synonym recall | Embedding compute/storage overhead; weaker on exact IDs |
