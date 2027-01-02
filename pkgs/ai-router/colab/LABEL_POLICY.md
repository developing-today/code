# Label policy — version 1 (2027-01-02)

Versioned; every change appends changelog entry + bumps schema version.
Classifier sees full label list (search_query.SCHEMAS) and may suggest
new labels; suggestions are NEVER applied directly. A larger LLM
(gpt-6-sol, medium) reviews each against this policy; approve/reject/
merge-into-existing, with reason recorded.

## Criteria

- Recurring concept across many files/repos, not one-off or filename.
- Not covered by existing label or synonym of one (merge instead).
- Dimension fit: topic/sensitivity/kind/language; sensitivity enum
  is closed (public<internal<private<sensitive) — never expanded.
- Name: lowercase kebab, singular noun, no project/product names.
- Prefer broader label over narrow; split only when search filters
  demonstrably need the distinction.

## Changelog

- v1 2027-01-02: initial policy; label boost halved (LABEL_POINT 0.01).
