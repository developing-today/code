# Research Supplement: PostgreSQL `pg_trgm` -- Trigram Similarity, GIN vs GiST & KNN Ordering

- **Batch**: `21513-b177` (`code-producer-seat`)
- **Track / Cells**: Track H (`H232`-`H234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: F.37. `pg_trgm`](https://www.postgresql.org/docs/current/pgtrgm.html), covering trigram extraction and similarity functions, GUC threshold parameters, `gin_trgm_ops` vs `gist_trgm_ops` (including `siglen` tuning and KNN `<->` ordering), and query-plan pitfalls for `LIKE` and regular-expression searches.

## 2. Trigram Similarity Functions & GUC Thresholds (`H232`)

- **Trigram concept**: `pg_trgm` decomposes alphanumeric strings into overlapping 3-character sequences (inspectable via `show_trgm(text)`) and scores similarity in `[0, 1]`:
  - `similarity(text, text)` and `%` operator: compares whole-string trigram overlap against `pg_trgm.similarity_threshold` (default **`0.3`**).
  - `word_similarity(text, text)` and `<%` / `%>` operators: compares the first string's trigrams against the best matching continuous extent in the second string using `pg_trgm.word_similarity_threshold` (default **`0.6`**).
  - `<<%` / `%>>` operators: strict word-boundary similarity controlled by `pg_trgm.strict_word_similarity_threshold`.
- **Use GUC parameters, not deprecated functions**: Prefer `SHOW` / `SET pg_trgm.similarity_threshold` over legacy `show_limit()` / `set_limit()`.

## 3. `gin_trgm_ops` vs `gist_trgm_ops` & KNN `<->` Ordering (`H233`)

- **GIN (`USING GIN (t gin_trgm_ops)`)**: Inverted index mapping exact trigrams to matching heap tuples. Typically faster for exact substring (`LIKE '%foo%'`), regex, and threshold `%` lookups on large static/read-heavy tables, but slower to update and does **not** support index-ordered KNN distance scans.
- **GiST (`USING GIST (t gist_trgm_ops)`)**: Approximates each row's trigram set as a fixed-width bitmap signature whose byte length is tunable via `siglen` (default **12 bytes**, valid range **1 to 2024 bytes**). Increasing `siglen` reduces false positives at the cost of larger index size.
- **KNN top-K queries require GiST**: Queries of the form `SELECT t, t <-> 'word' AS dist FROM test_trgm ORDER BY dist LIMIT 10;` execute efficiently via GiST KNN index scans, whereas GIN cannot satisfy `ORDER BY dist LIMIT 10` directly from the index.

## 4. `LIKE` / Regex Full-Index-Scan Pitfall (`H234`)

- **Patterns with zero extractable trigrams**: Both GIN and GiST trigram indexes accelerate `LIKE`, `ILIKE`, and POSIX regex (`~`, `~*`) predicates only when PostgreSQL can extract at least one concrete trigram from the pattern. Short patterns (e.g., `LIKE '%ab%'` or wildcard-heavy regexes) with no extractable trigrams degenerate into a **full index scan**.

## 5. Actionable Engineering Takeaways

1. **Choose `gist_trgm_ops` for top-K fuzzy autocomplete (`ORDER BY col <-> $1 LIMIT 10`) and `gin_trgm_ops` for substring `ILIKE '%term%'` filtering**: Aligns the index access method with actual query shape.
2. **Tune `siglen` on `gist_trgm_ops` for long text columns**: Raising `siglen` above the 12-byte default cuts signature collisions and heap rechecks when indexing multi-word titles or descriptions.
3. **Enforce a minimum 3-character query length before hitting `pg_trgm` `ILIKE` routes**: Prevents 1-2 character user inputs from triggering full trigram index scans.

## 6. References

- [PostgreSQL Documentation: F.37. `pg_trgm` -- Support for Similarity of Text Using Trigram Matching](https://www.postgresql.org/docs/current/pgtrgm.html)
