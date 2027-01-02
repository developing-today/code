# `id-workspace-pages-api`

Public pure-Roc contract for `workspace-pages` (pages, blocks, trees, and legacy `notion` URI aliases).

## Exported module

- `WorkspacePagesApi`:
  - Types: `PageRef`, `BlockRef`
  - `page_uri`, `block_uri`, `tree_uri`, `wikilink`: canonical URI and link builders
  - `parse_page_ref`, `parse_block_ref`: parses canonical `id.workspace-pages/v1:...`, legacy `id.notion/v1:...`, or shorthand `page:...`/`block:...`
  - `to_graph_record`: emit newline-delimited ID-graph triples for a workspace page
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-workspace-pages-api/package.roc
roc test --no-cache pkgs/id/packages/id-workspace-pages-api/tests/package.roc
```
