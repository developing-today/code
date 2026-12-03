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
- `clear`
- `quit`

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
