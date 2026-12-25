# Notion Workspace

Multi-platform Roc workspace & structured database pages app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Workspace pages with typed blocks (`heading`, `todo`, `bullet`, `text`).
- Structured database rows with status filters and numeric point rollups.
- Idempotent markdown / external-ID import.
- Composable `id-layout` sidebar + workspace view rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`page`, `open <page_id>`, `block`, `row`, `filter`, `import`, `list`, `quit`).
- Opt-in `challenge` mode: 6 escalating workspace rounds (first page id, block-kind normalization, markdown heading import, filter rollup, idempotent external-id skip, JSON `AddBlock` active-page fallback) with 3 lives, `hint` -25 once/round, streak scoring, win at 4/6 with S/A/B/C grade, and `next` banking the score into a harder run; `answer <n>` or bare `1`-`4`, `challenge off`/`quit` exits, HUD + `[Challenge] [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]` buttons in the view. Workspace behaviour is untouched while off; state rides in the additive `game` field (records + snapshot, legacy snapshots restore off).

Use a page ID from the workspace sidebar (for example `p1`) to select that page with `open p1` or `{"kind":"OpenPage","page_id":"p1"}`. Block commands without an explicit JSON page ID write to the selected page.

## Platforms and build

`app.toml` (`id = "notion"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "collaboration"]`, web route `/notion`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["notes", "layout.self"]`, and `wasm_bundle = "web/notion-web.wasm"`. In `core/App.roc`, `wants` subscribes to `["notes"]` (`{"v":1,"subscribe":["notes"],"requests":[]}`, without emitting runtime `layout.self` requests) and defines 12 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
