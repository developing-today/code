# Notebook (Jupyter `.ipynb` v4 + Roclet)

Multi-platform reactive notebook supporting Jupyter `.ipynb` v4 and Roclet topological DAG execution in pure Roc.

## Features

- Markdown and code cells with explicit `deps` and automatic variable dependency detection.
- Roclet mode executes code cells in topological Kahn DAG order regardless of document position; `ipynb` mode executes in document order.
- Monotonic `execution_count` (`1`, `2`, ...) and structured cycle detection (`cycle_detected`, `cycle_nodes`).
- Safe expression & assignment evaluator (`var = expr`, `+`, `-`, `*`, `/`, `%`, `sum`, `round`, `abs`, `min`, `max`, `len`) with Jupyter v4 error output isolation (`ZeroDivisionError`, `SandboxError`, `SyntaxError`, `NameError`).
- Exports to `.ipynb` (nbformat 4 JSON), `.html` (`<!doctype html>...`), and `.roc` (`app [main]...`), plus `import_ipynb <json>`.
- Arcade challenge: 5 escalating rounds predicting notebook execution, with score/lives/streak, escalating hints, and a declared `[Challenge] [Hint] [Next] [Help]` button row.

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
- `challenge [seed]` (alias `play`)
- `answer <value>` (alias `guess`)
- `hint`
- `next`
- `restart`
- `quit` (leaves an active challenge; plain `BYE` when idle)
- `help`

## Challenge: Reactive Cell Gauntlet

`challenge [seed]` (default seed `42`, deterministic per seed) starts five
escalating rounds over the notebook's own domain: (1) a value after Roclet
dependency reordering, (2) a `sum([...])` total, (3) which cell gets
`execution_count=1` in a dependency chain, (4) an `abs`/modulo expression,
and (5) a four-cell `a -> b -> c -> d` chain. The view shows the goal, the
current prompt (never the answer), and live `score`/`lives`/`streak`/`round`,
plus the declared button row `[Challenge] [Hint] [Next] [Help]` (also Ui
actions) for default-controls/text-box/Quake-terminal surfaces; keyboard/text
commands work everywhere.

- Correct answer: `80 + round*20` points plus a streak bonus of `10` per
  consecutive correct answer before it, minus hint costs spent this round;
  then `next` advances (round 5 correct is `WIN`; a perfect no-hint run
  scores `800`).
- Wrong answer: named feedback (`OvershootError` / `UndershootError` /
  `OrderError` / `SyntaxError`), streak resets, one of 3 lives is lost, and
  the same round is retried; at 1 life a `DANGER` warning shows, and losing
  the last life is `GAME OVER`.
- `hint` escalates concept -> method -> parity/range (or first letter) and
  costs `15` / `25` / `40` points off that round's award.
- `restart` replays the same seed from round 1; `quit` leaves an active
  challenge (idle `quit` still replies plain `BYE`), and normal notebook
  commands keep working during and after a game.
- Challenge state is excluded from the `NB1` snapshot (and `records`):
  legacy snapshots restore idle exactly as before, and a snapshot taken
  mid-challenge restores the notebook with the game dropped.

## ID Graph

- Permissions: `["exec.python", "graph", "graph.read"]` (`purity = "impure"`).
- `graph` returns a summary (`GRAPH cells=<n> deps=<e>`).
- `graph export` emits newline-delimited `id.notebook/v1` triples (`subject<TAB>predicate<TAB>json_object`) for every cell (`type`, `id`, `cell_type`, `mode`, `execution_count`, `source`) and explicit/automatic dependency edge (`depends_on`). Empty notebooks return `GRAPH_EXPORT empty`.
- `records(model)` includes the same triple stream under the non-breaking `"graph_records"` JSON field (empty string when no cells exist).
- Subject identifiers use `id.notebook/v1:cell:<encoded_id>` with percent-encoding for bytes outside `[A-Za-z0-9._-]`.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/notebook/app.toml` and verified against `core/App.roc` and the host adapters (see the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "notebook"`, `name = "Notebook"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/notebook"`), `wasm_bundle = "web/notebook-web.wasm"`.
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity, Permissions & `wants`:** `app.toml` declares `purity = "impure"` and `permissions = ["exec.python", "graph", "graph.read"]`, while `core/App.roc:147` currently returns `wants = |_model| "{}"` (asserted at `core/App.roc:2418`; cells evaluate inside the built-in Roc expression evaluator and emit passive `graph_records` / `graph export` triples rather than host capability requests; 16 inline `expect` tests).
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`.

## Build & Test

`core/App.roc` defines 16 inline `expect` tests. From repository root:

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/notebook/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/notebook/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/notebook/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/notebook/stdio/build.sh
```
