# File Explorer

Multi-platform two-pane File Explorer composed with `id-layout` (`Layout.preset_side_panel` + `Layout.solve`). Declared in `app.toml` (`id = "file-explorer"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/file-explorer`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/file-explorer-web.wasm"`, `purity = "impure"`, `permissions = ["client.file.read"]`), it supports all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `core/App.roc` returns `wants = |_model| "{}"` and includes 7 inline `expect` tests.

## Features

- Composable two-pane layout (tree sidebar + preview pane) via `packages/id-layout`.
- Content-addressed ID store items with 64-hex BLAKE3 digests, tags, MIME types, sizes, and `open_with` dispatch (`.md`->`docs-viewer`, `.deck.md`->`decks`, `.png`->`image-viewer`, `.vtt`->`media-viewer`, `.sheet`->`sheets`, `.ipynb`->`notebook`, `.html`->`html-viewer`).
- Scoped local filesystem strictly gated behind explicit `client.file.read` grant (zero local files exposed by default; ungranted reads fail with `missing_file_read_grant`).
- Strict path traversal refusal rejecting `../`, `..`, `%2e%2e`, `%2E%2E`, leading `/`, `\`, and `escape-link` symlink escapes with `path_traversal_refused` and zero leaked bytes.

## Commands

- `list`
- `select <name>`
- `read <path>`
- `grant client.file.read`
- `revoke`
- `tag <name> <tag>`
- `open <name>`
- `filter <tag>`
- `quit`

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
