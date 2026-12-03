# Obsidian Vault

Multi-platform Roc Zettelkasten vault and wiki app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Verbatim YAML frontmatter preservation (leading `---\n...\n---` only; mid-doc and unclosed `---` stay ordinary markdown).
- `[[wikilinks]]` extraction, derived backlink index, and graph edge counts.
- Composable 3-pane `id-layout` (`multi_side_panel`: vault files, editor, backlinks/graph) adapting to viewport breakpoints (`XL`/`LG`/`MD`/`SM`).
- Lossless UTF-8 `snapshot`/`restore` totality and Semantic JSON v1 (`Ui.render_json`) rendering.
- Escape-free line-oriented `roc-stdio` CLI (`note`, `get`, `backlinks`, `graph`, `list`, `quit`).
