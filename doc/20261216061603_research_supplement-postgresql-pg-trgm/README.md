# Research Supplement: PostgreSQL `contrib/pg_trgm` Trigram Matching and Indexing (H313-H315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track H (`H313`-`H315`)
- **Batch / Seat**: `21513-b238` (`code-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation (`F.37. pg_trgm`): https://www.postgresql.org/docs/current/pgtrgm.html
  - Postgres Fuzzy Search and Autocomplete with `pg_trgm`: https://encore.dev/articles/postgres-trigram-search

## 1. Trigram Model, Functions, and Operators

`pg_trgm` decomposes alphanumeric text into overlapping three-character sequences (trigrams) and measures string similarity in the range `[0, 1]` by counting shared trigrams.

- **`similarity(text, text) -> real`** and **`%` operator**: Whole-string trigram similarity; `%` returns true when similarity exceeds `pg_trgm.similarity_threshold` (default `0.3`).
- **`word_similarity(text, text) -> real`** and **`<%` / `%>` operators**: Computes greatest similarity between the first string's trigrams and any continuous extent of ordered trigrams in the second string (ideal for autocomplete or matching a short query inside a multi-word title); controlled by `pg_trgm.word_similarity_threshold` (default `0.6`).
- **`strict_word_similarity(text, text) -> real`** and **`<<%` / `%>>` operators**: Restricts matching to whole-word boundaries; controlled by `pg_trgm.strict_word_similarity_threshold` (default `0.5`).
- **`show_trgm(text) -> text[]`**: Diagnostic helper returning the extracted trigram array for a string.

Deprecated helper functions (`show_limit()`, `set_limit()`) are superseded by `SHOW` / `SET pg_trgm.similarity_threshold`.

## 2. GIN and GiST Index Acceleration (`LIKE`, `ILIKE`, Regex)

`pg_trgm` provides both GIN (`gin_trgm_ops`) and GiST (`gist_trgm_ops`) operator classes:

- **Unanchored pattern acceleration**: Unlike B-tree indexes, which require left-anchored prefixes, trigram indexes extract trigrams from arbitrary substrings and accelerate `LIKE '%foo%bar'`, `ILIKE`, and POSIX regular expression (`~`, `~*`) queries. Effectiveness improves as the search pattern contains more distinct trigrams.
- **GiST signature tuning (`siglen`)**: `gist_trgm_ops` approximates each row's trigram set as a fixed bitmap signature (`siglen` defaults to `12` bytes, configurable from `1` to `2024` bytes). Larger `siglen` values reduce false-positive heap page fetches at the cost of a larger index.
- **GIN vs. GiST trade-off**: GIN indexes store exact trigram posting lists (typically faster for read-heavy exact substring and similarity lookups), whereas GiST indexes support KNN distance ordering (`<->`) directly in the index and generally incur lower write amplification on update-heavy tables.

## 3. Connection-Pool GUC Safety

Because `pg_trgm.*_threshold` GUCs are session-level settings, tuning thresholds for a specific search endpoint behind a connection pooler must use `SET LOCAL pg_trgm.word_similarity_threshold = ...` inside an explicit transaction so the custom threshold does not leak into subsequent pooled queries.

## 4. Spec-Gen Design Implications

1. **Choose `word_similarity` for search boxes**: For short queries against multi-word fields, whole-string `similarity()` under-scores valid matches; specify `word_similarity` (`<%`) with a transaction-scoped `SET LOCAL` threshold.
2. **Avoid full-table `ILIKE` scans**: Database schema specs requiring case-insensitive substring search should pair `CREATE EXTENSION pg_trgm` with an explicit `USING gin (col gin_trgm_ops)` or `USING gist (col gist_trgm_ops)` index.
