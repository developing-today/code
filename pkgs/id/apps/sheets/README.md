# Sheets (Excel-but-Python)

Multi-platform reactive spreadsheet with a pure Roc core (`core/App.roc`) targeting all 8 platforms declared in `app.toml`: `roc-world`, `roc-web-wasm` (`web/sheets-web.wasm`), `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`). In `app.toml`, `[platforms]` currently declares `purity = "impure"` and `permissions = ["exec.python"]` (reflecting the optional host Python helper `core/eval_py.py`, though `core/App.roc` currently emits `wants = |_model| "{}"`).

## Features

- Reactive `A1`..`Z99` cell grid with formula dependency extraction and deterministic Kahn topological DAG evaluation.
- Python-expression formula syntax in pure Roc: numbers, strings, cell references, ranges (`A1:A5`), arithmetic (`+`, `-`, `*`, `/`, `%`, unary `-`, parentheses), and built-ins (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `ROUND`, `ABS`, `LEN`, `UPPER`, `LOWER`).
- Direct (`A1 = =A1`) and indirect (`B1 = =B2`, `B2 = =B1`) cycle detection returning `#CYCLE!`.
- Isolated cell error handling (`#ERR: ZeroDivisionError`, `#ERR: SyntaxError`) without affecting healthy sibling cells.
- Ambient Python sandbox refusal (`__import__`, `import `, `os.`, `open(`, `subprocess`, `socket`, `eval(`, `exec(`, `__builtins__`, `sys.`) returning `#ERR: sandbox_forbidden`.
- Optional host AST sandbox helper in `core/eval_py.py`.
- Arcade challenge mode: a 7-round escalating formula-puzzle campaign over the sheet's own functions (see Challenge Mode below).

## Commands

- `SET <CELL> <EXPR>` -> `SET_OK <CELL>=<VAL>`
- `GET <CELL>` -> `VAL <CELL>=<VAL>`
- `LIST`
- `EVAL`
- `CLEAR`
- `QUIT`
- `PLAY` / `CHALLENGE` (start or restart the challenge campaign)
- `ANSWER <number>` / `GUESS <number>` (or just type the number, optionally `=60` style)
- `HINT` (costs 30 points), `NEXT`, `QUIT` (exits the challenge while one is running)

## Challenge Mode

`PLAY` starts a 7-round arcade campaign: each round shows a mini sheet and a formula, and you answer with the exact value the formula would display. Rounds escalate from `SUM` through `MIN`/`MAX` precedence, `ROUND` with decimals, sparse-range `SUM` + `COUNT`, `LEN` + `ABS`, a `SUM`/`COUNT`/`MAX`/`MIN` composite, and finally a multi-cell dependency chain.

- 3 tries per round with `TOO HIGH` / `TOO LOW` feedback and a `DANGER` warning on the last try; 3 lives — failing a round costs a life and `NEXT` retries it, losing the last life ends the campaign (`*** GAME OVER ***`).
- Scoring: base 100–400 points by round, +25 per unused try, +10 × current streak; `HINT` costs 30 points. Solving round 7 wins (`*** YOU WIN! ***`) with a grade (S ≥ 2100, A ≥ 1800, B ≥ 1400, C ≥ 1000, else D).
- The view declares a `[Play] [Answer] [Hint] [Next] [Quit]` button row (plus matching semantic actions), so the host default-controls deck, the auto text box, and the Quake terminal can all drive it. JSON events work too: `{"cmd":"PLAY"}`, `{"cmd":"ANSWER","answer":"60"}`, `{"cmd":"HINT"}`, `{"cmd":"NEXT"}`, `{"cmd":"QUIT"}`.
- Sheet commands keep working during a campaign, and `QUIT` exits the challenge instead of the app while one is running. Challenge state rides in the snapshot as a trailing `challenge` object only while active, so legacy snapshots and inactive behaviour are byte-identical; legacy snapshots restore with the challenge off.

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
python3 core/eval_py.py --self-test
```

Remove one literal or formula with `UNSET A1` or `{"cmd":"UNSET","cell":"A1"}`. Dependent formulas recalculate using the normal sparse-cell rules. `CLEAR` still empties the whole sheet.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/sheets/app.toml` (`id = "sheets"`, `version = "0.1.0"`, `route = "/sheets"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/sheets-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["exec.python"]` (note: `core/App.roc` currently returns `wants = |_model| "{}"` and evaluates formulas in pure Roc alongside the optional host Python helper `core/eval_py.py`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, `core/eval_py.py`, and `core/App.roc` (12 `expect` checks via `roc test pkgs/id/apps/sheets/core/main.roc`)
