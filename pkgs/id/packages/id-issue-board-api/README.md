# `id-issue-board-api`

Public pure-Roc contract for `issue-board` (issues, keys, workflow statuses, board URIs, and legacy `jira` URI aliases).

## Exported module

- `IssueBoardApi`:
  - Types: `Status`, `IssueRef`
  - `status_tag`, `parse_status`: canonical status string conversion
  - `issue_uri`, `board_uri`, `wikilink`: canonical URI and link builders
  - `parse_issue_ref`, `parse_board_ref`: parses canonical `id.issue-board/v1:...`, legacy `id.jira/v1:...`, or shorthand `issue:...`/`board:...`
  - `to_graph_record`: emit newline-delimited ID-graph triples for an issue ref
  - `to_hint`: build an `AutoHints.Hint` item

## Test

```sh
roc test --no-cache pkgs/id/packages/id-issue-board-api/package.roc
roc test --no-cache pkgs/id/packages/id-issue-board-api/tests/package.roc
```
