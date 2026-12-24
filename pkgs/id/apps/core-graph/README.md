# Core Graph

Multi-platform Roc Rummager collections + Cobweb transclusion + multi-parent graph objects app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Multi-parent graph objects addressed via `id://<id>` URIs.
- Rummager collections filtering private members out of public views with zero metadata leak.
- Cobweb live and snapshot transclusion slots (live tracks source edits; snapshot stays pinned; private targets render `unavailable`).
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

## Export public parent links

`graph-plan` in the stdio app prints a native graph proposal on one line.
A Roc host can obtain the same projection with `App.graph_plan(state)`.
Both forms are pure. Saving an object, rendering a view and exporting
a proposal leave the native collection untouched.

Use raw portable descriptor IDs as the object names for the child and
parent. In the stdio session, replace `CHILD` and `PARENT` with those
IDs, then enter the following commands.

```text
object CHILD Child note
object PARENT Parent note
parent CHILD PARENT
graph-plan
```

Only parent links with two public endpoints in the model and canonical
descriptor-shaped IDs are included. Private and missing endpoints, local
nicknames, object bodies and owner metadata stay out of the proposal.
The shape check cannot distinguish a descriptor ID from a byte hash.
The native collection must contain both actual descriptors. The app
refuses oversized plans instead of silently dropping links.

Save only the JSON response line to `proposal.json`. Review the proposed
relationships before applying them to an authorized local collection.

```sh
id graph --store PATH apply < proposal.json
```

For a preview without storage, use the [pure graph package](../../packages/id-graph/README.md)
and an authorized descriptor map with `id graph eval`.

## Manifest contract (`app.toml`)

- **App:** `id = "core-graph"`, `name = "Core Graph"`, `version = "0.1.0"`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/core-graph"`
- **Platforms:** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/core-graph-web.wasm"`
- **Capabilities:** `purity = "impure"`, `permissions = ["graph", "graph.read"]` (note: `core/App.roc` `wants` currently subscribes only to `"graph"` with `"requests": []`)

## Build and test

```sh
roc test core/main.roc  # 4 inline expects in core/App.roc
bash program/build.sh   # roc-world module (program/core-graph.wasm)
bash web/build.sh       # standalone roc-web-wasm module (web/core-graph-web.wasm)
bash stdio/build.sh     # native x64musl roc-stdio binary (stdio/core-graph-stdio)
```
