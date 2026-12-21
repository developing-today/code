# Obsidian Vault

Multi-platform Roc Zettelkasten vault and wiki app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Verbatim YAML frontmatter preservation (leading `---\n...\n---` only; mid-doc and unclosed `---` stay ordinary markdown).
- `[[wikilinks]]` extraction, derived backlink index, and graph edge counts.
- Composable 3-pane `id-layout` (`multi_side_panel`: vault files, editor, backlinks/graph) adapting to viewport breakpoints (`XL`/`LG`/`MD`/`SM`).
- Lossless UTF-8 `snapshot`/`restore` totality and Semantic JSON v1 (`Ui.render_json`) rendering.
- Escape-free line-oriented `roc-stdio` CLI (`note`, `get`, `backlinks`, `graph [export]`, `list`, `quit`).

## ID Graph

- Permissions: `["notes", "graph", "graph.read", "layout.self"]` (`purity = "impure"`).
- `graph` keeps returning the summary (`GRAPH notes=<n> edges=<e>`).
- `graph export` emits newline-delimited `id.obsidian/v1` triples (`subject<TAB>predicate<TAB>json_object`) for every note (`type`, `name`, `policy`, `has_frontmatter`, `link_count`) and outgoing wikilink edge (`links_to`). Note bodies are omitted to match `records(model).notes`. Empty vaults return `GRAPH_EXPORT empty`.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no notes exist).
- Subject identifiers use `id.obsidian/v1:note:<encoded_name>` with percent-encoding for bytes outside `[A-Za-z0-9._-]`.

