# Notion Workspace

Multi-platform Roc workspace & structured database pages app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Workspace pages with typed blocks (`heading`, `todo`, `bullet`, `text`).
- Structured database rows with status filters and numeric point rollups.
- Idempotent markdown / external-ID import.
- Composable `id-layout` sidebar + workspace view rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`page`, `open <page_id>`, `block`, `row`, `filter`, `import`, `list`, `quit`).

Use a page ID from the workspace sidebar (for example `p1`) to select that page with `open p1` or `{"kind":"OpenPage","page_id":"p1"}`. Block commands without an explicit JSON page ID write to the selected page.

## Platforms and build

`app.toml` (`id = "notion"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`, web route `/notion`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["notes", "layout.self"]`, and `wasm_bundle = "web/notion-web.wasm"`. In `core/App.roc`, `wants` subscribes to `["notes"]` (`{"v":1,"subscribe":["notes"],"requests":[]}`, without emitting runtime `layout.self` requests) and defines 6 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
