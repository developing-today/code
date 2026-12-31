# `id-productivity-api`

Unified pure-Roc cross-app contract for personal productivity apps: `contacts`, `bookmarks`, `checklist`, `timers`, and `cal-personal`.

## Exported module

- `ProductivityApi`:
  - Types: `Domain`, `ItemRef`
  - `domain_app_id`, `domain_kind`, `parse_domain`: canonical domain mapping
  - `ref_uri`, `parse_item_ref`: canonical URI formatting and parsing
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-productivity-api/tests/package.roc
```
