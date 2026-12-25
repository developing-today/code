# Jira Tracker

Multi-platform Roc issue & project tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Kanban columns (`backlog`, `todo`, `in_progress`, `review`, `done`) with strict adjacent-step transition enforcement.
- Multi-blocker hard dependency DAG (`blocks` / `parent`) rejecting self-loops, 2-node, and N-node transitive cycles while permitting soft `relates_to` links.
- Labels, priorities, sprint filter, immutable audit count, and role-based edit guards.
- Composable `id-layout` sidebar + Kanban board rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`create`, `move`, `link`, `board`, `quit`).

## Manifest Contract (`app.toml`)

- **App ID / Version**: `jira` (`0.1.0`), genres `social`, `collaboration` (`primary_genre = "social"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/jira"`, `wasm_bundle = "web/jira-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["issues", "layout.self"]` (`core/App.roc` `wants` subscribes to `["issues"]` with empty `requests`, and `layout.self` authorizes composable `id-layout` self-layout rendering)

## Build & Verification

- Pure tests (`6` inline `expect` assertions in `core/App.roc`): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/jira.wasm`
  - `bash web/build.sh` → `web/jira-web.wasm`
  - `bash stdio/build.sh` → `stdio/jira`
