# `id-workspace-pages-api`

Public pure-Roc contract for `workspace-pages` (pages, blocks, trees, and legacy `notion` URI aliases).

## Exported module

- `WorkspacePagesApi`:
  - Types: `PageRef`, `BlockRef`
  - `page_uri`, `block_uri`, `tree_uri`: canonical URI builders
  - `parse_page_ref`: parses canonical `id.workspace-pages/v1:page:...`, legacy `id.notion/v1:page:...`, or `page:...`
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-workspace-pages-api/tests/package.roc
```
