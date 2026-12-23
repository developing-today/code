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

## Manifest & Platform Summary (`app.toml`)

- **App ID / Name / Version:** `obsidian` / Vault / `0.1.0`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/obsidian"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`
- **Web WASM bundle:** `web/obsidian-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["notes", "graph", "graph.read", "layout.self"]` (note: `core/App.roc` `wants` currently subscribes only to `["notes"]` with empty `requests`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/obsidian/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/obsidian/stdio/build.sh
```

`core/App.roc` includes 10 inline `expect` checks covering frontmatter, wikilinks, backlinks, and graph triple export.
