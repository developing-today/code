# Jira Tracker

Multi-platform Roc issue & project tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Kanban columns (`backlog`, `todo`, `in_progress`, `review`, `done`) with strict adjacent-step transition enforcement.
- Multi-blocker hard dependency DAG (`blocks` / `parent`) rejecting self-loops, 2-node, and N-node transitive cycles while permitting soft `relates_to` links.
- Labels, priorities, sprint filter, immutable audit count, and role-based edit guards.
- Composable `id-layout` sidebar + Kanban board rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`create`, `move`, `link`, `board`, `quit`).
