# `id-qotd-api`

Public pure-Roc contract for `qotd` (Quote of the Day), enabling cross-app referencing, transclusion directives, and `AutoHints` integration without importing `apps/qotd`.

## Exported module

- `QotdApi`:
  - Types: `QuoteRef`, `QuoteEntry`, `QuoteItem`
  - `default_quotes`, `daily_index`, `quote_for_date`, `quote_for_date_from`: deterministic daily quote selection via `Primitives.hash_seed`
  - `to_uri`, `parse_quote_ref`, `make_ref`: canonical `id.qotd/v1:daily:<date_seed>` URI helpers
  - `to_transclude_ref`: emit live `@ref(target="id.qotd/v1:daily:quote", date="...")`
  - `to_graph_record`: emit newline-delimited ID-graph triples for a quote entry
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-qotd-api/package.roc
roc test --no-cache pkgs/id/packages/id-qotd-api/tests/package.roc
```
