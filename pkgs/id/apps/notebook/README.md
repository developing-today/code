# Notebook (Jupyter `.ipynb` v4 + Roclet)

Multi-platform reactive notebook supporting Jupyter `.ipynb` v4 and Roclet topological DAG execution in pure Roc.

## Features

- Markdown and code cells with explicit `deps` and automatic variable dependency detection.
- Roclet mode executes code cells in topological Kahn DAG order regardless of document position; `ipynb` mode executes in document order.
- Monotonic `execution_count` (`1`, `2`, ...) and structured cycle detection (`cycle_detected`, `cycle_nodes`).
- Safe expression & assignment evaluator (`var = expr`, `+`, `-`, `*`, `/`, `%`, `sum`, `round`, `abs`, `min`, `max`, `len`) with Jupyter v4 error output isolation (`ZeroDivisionError`, `SandboxError`, `SyntaxError`, `NameError`).
- Exports to `.ipynb` (nbformat 4 JSON), `.html` (`<!doctype html>...`), and `.roc` (`app [main]...`), plus `import_ipynb <json>`.

## Commands

- `mode <roclet|ipynb>`
- `add_md <id> <source>`
- `add_code <id> <source>`
- `dep <id> <dep_id>`
- `run`
- `export <ipynb|html|roc>`
- `import_ipynb <json>`
- `graph [export]`
- `clear`
- `quit`

## ID Graph

- Permissions: `["exec.python", "graph", "graph.read"]` (`purity = "impure"`).
- `graph` returns a summary (`GRAPH cells=<n> deps=<e>`).
- `graph export` emits newline-delimited `id.notebook/v1` triples (`subject<TAB>predicate<TAB>json_object`) for every cell (`type`, `id`, `cell_type`, `mode`, `execution_count`, `source`) and explicit/automatic dependency edge (`depends_on`). Empty notebooks return `GRAPH_EXPORT empty`.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no cells exist).
- Subject identifiers use `id.notebook/v1:cell:<encoded_id>` with percent-encoding for bytes outside `[A-Za-z0-9._-]`.


## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Platforms and manifest

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/notebook` with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["exec.python", "graph", "graph.read"]`, and `wasm_bundle = "web/notebook-web.wasm"`.
