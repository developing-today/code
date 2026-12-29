# Note — PostgreSQL `citext` vs ICU nondeterministic collations (#25761)

Refs #25761, #21513. Primary sources: PostgreSQL docs Appendix F.9 `citext`
(https://www.postgresql.org/docs/current/citext.html) and §23.2 Collation
Support (https://www.postgresql.org/docs/current/collation.html). Related
in-tree supplement:
`doc/20261214174000_research_supplement-postgresql-citext-case-insensitive-string-limitations/`.

## Comparison

| Dimension               | `citext` (contrib extension)                                                                                                                                                                 | ICU nondeterministic collation                                                                                                                                                                                                                       |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Mechanism               | `text`-like type; comparison/pattern operators fold operands via `lower()`                                                                                                                   | Plain `text` column with `COLLATE "case_insensitive"` created `provider = icu, deterministic = false, rules = '@colStrength=secondary'` (or `ks-level2`)                                                                                             |
| Equality semantics      | Case-insensitive `=`, `<>`, ordering, `UNIQUE`/`PRIMARY KEY` via ordinary B-tree                                                                                                             | Case-insensitive equality; ordering follows ICU rules; `UNIQUE` works, but nondeterministic collations cannot be used where determinism is required (see caveats)                                                                                    |
| Index support           | Standard B-tree; no functional `lower(col)` index needed; no B-tree deduplication (only `text` dedups)                                                                                       | B-tree on the collated column; equality lookups use it                                                                                                                                                                                               |
| LIKE / ILIKE            | `LIKE` is case-insensitive (folds both sides); regex needs `"c"` flag or cast to `text` for case-sensitive match                                                                             | `LIKE` is **not supported** with nondeterministic collations (pattern matching requires deterministic collation); `ILIKE` on a plain column remains available but won't use the collated index the same way                                          |
| Determinism caveats     | Deterministic type; usable everywhere `text` is                                                                                                                                              | Cannot be used in: `LIKE`/regex, some `GROUP BY`/`DISTINCT` optimisations, partition keys in some cases, `text_pattern_ops`-style operator classes; equality ≠ byte equality can surprise joins/`IN` semantics                                       |
| Unicode folding         | `lower()` under database `LC_CTYPE`; attached `COLLATE` applies only after folding; `search_path` must include the extension schema or operators silently fall back to case-sensitive `text` | Full ICU case folding per collation rules, independent of `LC_CTYPE`                                                                                                                                                                                 |
| Performance             | Copies + lowercases on every comparison; slower than `text`, slightly faster than query-time `lower()`                                                                                       | ICU comparison cost; index entries collation-ordered                                                                                                                                                                                                 |
| Portability / migration | Needs `CREATE EXTENSION citext` (trusted, non-superuser with DB CREATE); type travels with dumps; not available on every managed offering                                                    | Needs ICU provider compiled in (standard since PG 10 builds vary) and a **pinned collation version**: ICU library upgrades can change sort order, requiring `REINDEX` and `ALTER COLLATION ... REFRESH VERSION`; version mismatch warnings otherwise |

## Recommendation

- **New schemas:** prefer the ICU nondeterministic collation on plain `text`
  when you need case-insensitive equality/uniqueness _and_ correct Unicode
  folding, and you don't need `LIKE` on that column. It avoids an extension
  dependency and the `search_path` trap. Pin and monitor the collation
  version; budget a reindex on ICU upgrades.
- **Need case-insensitive `LIKE`/prefix search on the same column:** neither
  is ideal — use `citext`, or plain `text` + a `lower(col)` functional index
  - `pg_trgm` for substring search.
- **Existing `citext` deployments:** stay unless hitting its concrete limits
  (Unicode folding edge cases, `LC_CTYPE` mismatch, managed-service
  unavailability). Migration is a column-type rewrite plus index rebuilds and
  an audit of every `LIKE`/regex call site; the payoff is rarely worth it
  for working schemas.
