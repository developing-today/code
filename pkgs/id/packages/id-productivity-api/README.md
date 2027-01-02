# `id-productivity-api`

Unified pure-Roc cross-app contract for personal productivity apps: `contacts`, `bookmarks`, `checklist`, `timers`, and `cal-personal`.

## Exported module

- `ProductivityApi`:
  - Types: `Domain`, `ItemRef`
  - `domain_app_id`, `domain_kind`, `parse_domain`: canonical domain mapping
  - `ref_uri`, `item_uri`, `contact_uri`, `bookmark_uri`, `checklist_uri`, `timer_uri`, `event_uri`, `make_ref`: canonical URI formatting and constructors
  - `parse_item_ref`, `parse_shorthand_ref`: canonical and shorthand ref parsing
  - `to_graph_record`: emit newline-delimited ID-graph triples for a productivity item
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-productivity-api/package.roc
roc test --no-cache pkgs/id/packages/id-productivity-api/tests/package.roc
```
