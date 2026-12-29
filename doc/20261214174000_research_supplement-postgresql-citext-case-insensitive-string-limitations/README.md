# Research Supplement: PostgreSQL `citext` -- Case-Insensitive Strings & Limitations

- **Batch**: `21513-b168` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H220`-`H222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: Appendix F.9 `citext` -- A Case-Insensitive Character String Type](https://www.postgresql.org/docs/current/citext.html), detailing how `citext` automates `lower()`-based comparisons and indexing, where its `LC_CTYPE`, B-tree, and `search_path` limitations bite, and when modern nondeterministic ICU collations are preferable.

## 2. Comparison Semantics & Index Enforcement (`H220`)

- **Implicit `lower()` comparison**: `citext` is a "trusted" extension (installable by non-superusers with database `CREATE` privilege) that behaves like `text` except its comparison and pattern operators (`=`, `~`, `!~`, `~~`/`LIKE`, etc.) internally fold operands via `lower()`.
- **Case-insensitive `UNIQUE` & `PRIMARY KEY`**: Unlike plain `text` (where `UNIQUE`/`PRIMARY KEY` builds a case-sensitive index and `WHERE lower(col) = ...` requires an explicit functional index), `citext` columns enforce case-insensitive uniqueness and serve case-insensitive lookups directly through standard B-tree indexes.
- **Forcing case-sensitive matches**: Pass the `"c"` flag to regex functions or explicitly cast a `citext` column to `text` when case-sensitive semantics are occasionally required.

## 3. Performance, `LC_CTYPE`, and `search_path` Caveats (`H221`)

- **Copy/fold overhead & no B-tree deduplication**: `citext` is slower than `text` because operator and B-tree comparison functions must copy and lowercase values on comparison, and only `text` supports B-tree deduplication (though `citext` remains slightly faster than calling `lower()` on `text` at query time).
- **`LC_CTYPE` vs `COLLATE` split**: Although `COLLATE` can be attached to `citext` columns, the initial lower-casing step always uses the database's `LC_CTYPE` (`COLLATE "default"`), applying the non-default collation only after folding.
- **`search_path` trap**: The schema hosting `citext` operators (typically `public`) MUST be in the active `search_path`; otherwise PostgreSQL silently falls back to standard case-sensitive `text` operators.

## 4. Unicode Case Folding & Nondeterministic Collations (`H222`)

- **Unicode edge cases**: Because `citext` relies on case mapping (`lower()`) rather than true Unicode case folding, it mishandles special cases where one uppercase character maps to multiple lowercase equivalents. PostgreSQL explicitly recommends **nondeterministic collations** (e.g., ICU case-insensitive/accent-insensitive collations) over `citext` for accurate multilingual Unicode behavior.

## 5. Actionable Engineering Takeaways

1. **Prefer ICU nondeterministic collations on `text` for new multilingual schemas**: Handles Unicode case folding accurately while avoiding `citext`'s `LC_CTYPE` and `search_path` pitfalls.
2. **Audit `search_path` in `SECURITY DEFINER` functions querying `citext` columns**: Hardening `search_path = ''` without qualifying `citext` operators silently turns comparisons case-sensitive.
3. **Maintain dual indexes only if mixed-case queries are hot**: If a column is mostly case-insensitive, store `citext` and cast to `text` for rare exact matches (or store `text` + a functional `lower(col)` index if exact matches dominate).

## 6. References

- [PostgreSQL Documentation: F.9. `citext` -- A Case-Insensitive Character String Type](https://www.postgresql.org/docs/current/citext.html)
