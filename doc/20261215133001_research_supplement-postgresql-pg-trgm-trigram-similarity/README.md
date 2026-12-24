# PostgreSQL `contrib/pg_trgm`: Trigram Similarity, Word Matching, and GIN/GiST Index Acceleration

- **Batch**: `21513-b207` (Track H, items `H271`-`H273`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [PostgreSQL Documentation -- Appendix F.37 `pg_trgm`](https://www.postgresql.org/docs/current/pgtrgm.html)

## 1. Trigram Decomposition and Similarity Functions (`H271`)

The `pg_trgm` extension decomposes strings into three-character alphanumeric sequences (trigrams) to measure lexical similarity without requiring exact token matches.

- `show_trgm(text) -> text[]` returns the extracted trigram array for a string, which is useful for diagnosing why two terms match or miss a threshold.
- `similarity(text, text) -> real` computes the ratio of shared trigrams to total distinct trigrams across both inputs, yielding a score in `[0, 1]` where `1` indicates identical trigram sets.
- `word_similarity(text, text) -> real` measures the greatest similarity between the trigram set of the first string and any continuous extent of an ordered trigram set of the second string, making it suited to matching a short query token against a longer phrase.
- `strict_word_similarity(text, text) -> real` restricts the comparison extent to whole-word boundaries in the target string, avoiding partial-word false positives when matching substrings inside compound identifiers.

## 2. Threshold Operators and GUC Configuration (`H272`)

Rather than computing similarity scores on every row via sequential scans, `pg_trgm` exposes boolean operators governed by session-level GUC thresholds:

| Operator      | Semantics                                       | Governing GUC                              | Default |
| ------------- | ----------------------------------------------- | ------------------------------------------ | ------- |
| `%`           | Whole-string trigram similarity                 | `pg_trgm.similarity_threshold`             | `0.3`   |
| `<%` / `%>`   | Word similarity (left-in-right / right-in-left) | `pg_trgm.word_similarity_threshold`        | `0.6`   |
| `<<%` / `%>>` | Strict word similarity on word boundaries       | `pg_trgm.strict_word_similarity_threshold` | `0.5`   |

- The GUC `pg_trgm.similarity_threshold` supersedes the deprecated `set_limit()` and `show_limit()` helper functions.
- Tuning thresholds per query or transaction (`SET LOCAL pg_trgm.similarity_threshold = ...`) lets callers trade recall against candidate fan-out without rebuilding indexes.

## 3. GiST and GIN Operator Classes and Pattern Acceleration (`H273`)

`pg_trgm` ships both `gist_trgm_ops` (GiST) and `gin_trgm_ops` (GIN) operator classes:

- **Operator coverage**: Both operator classes accelerate `%`, `<%`, `%>`, `<<%`, `%>>`, distance ordering (`<->`, `<->>`, `<<<->`), and pattern predicates (`LIKE`, `ILIKE`, `~`, `~*`).
- **GIN vs. GiST trade-offs**: `gin_trgm_ops` typically delivers faster exact lookup for high-selectivity trigram sets and `LIKE`/`ILIKE` queries, while `gist_trgm_ops` supports KNN nearest-neighbor `ORDER BY col <-> $1 LIMIT k` plans with smaller write amplification on heavily updated tables.
- **Degenerate pattern caveat**: When a `LIKE`, `ILIKE`, or regular-expression pattern contains no extractable three-character literal trigrams (for example, very short substrings or wildcard-heavy expressions), the planner cannot prune postings and falls back to a full index scan or sequential scan.
- **Full-text search pairing**: Combining `pg_trgm` with PostgreSQL full-text search (`tsvector`/`tsquery`) provides typo-tolerant fallback lookup when exact lexeme stemming returns zero hits.

## 4. Verification Checklist for Downstream Integrators

- Confirm `CREATE EXTENSION IF NOT EXISTS pg_trgm;` availability before relying on `gin_trgm_ops` or `gist_trgm_ops` in migrations.
- Enforce minimum query length or fallback guards on user-supplied `LIKE`/`ILIKE` patterns so trigram-empty predicates do not trigger full-index scans.
- Pair `EXPLAIN (ANALYZE, BUFFERS)` checks with representative `pg_trgm.similarity_threshold` settings when benchmarking candidate selectivity.
