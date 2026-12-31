# `id-qotd-api`

Public pure-Roc contract for `qotd` (Quote of the Day), enabling cross-app referencing, transclusion directives, and `AutoHints` integration without importing `apps/qotd`.

## Exported module

- `QotdApi`:
  - Types: `QuoteRef`, `QuoteEntry`
  - `daily_index`: deterministic daily selection via `Primitives.hash_seed`
  - `to_uri`: canonical `id.qotd/v1:daily:<date_seed>` URI
  - `make_ref`: typed `QuoteRef` constructor
  - `to_transclude_ref`: emit live `@ref(target="id.qotd/v1:daily:quote", date="...")`
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-qotd-api/tests/package.roc
```
