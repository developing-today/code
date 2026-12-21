# Sheets (Excel-but-Python)

Multi-platform reactive spreadsheet built in pure Roc (`roc-world`, `roc-web-wasm`, `roc-stdio`, plus semantic adapters).

## Features

- Reactive `A1`..`Z99` cell grid with formula dependency extraction and deterministic Kahn topological DAG evaluation.
- Python-expression formula syntax in pure Roc: numbers, strings, cell references, ranges (`A1:A5`), arithmetic (`+`, `-`, `*`, `/`, `%`, unary `-`, parentheses), and built-ins (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `ROUND`, `ABS`, `LEN`, `UPPER`, `LOWER`).
- Direct (`A1 = =A1`) and indirect (`B1 = =B2`, `B2 = =B1`) cycle detection returning `#CYCLE!`.
- Isolated cell error handling (`#ERR: ZeroDivisionError`, `#ERR: SyntaxError`) without affecting healthy sibling cells.
- Ambient Python sandbox refusal (`__import__`, `import `, `os.`, `open(`, `subprocess`, `socket`, `eval(`, `exec(`, `__builtins__`, `sys.`) returning `#ERR: sandbox_forbidden`.
- Optional host AST sandbox helper in `core/eval_py.py`.

## Commands

- `SET <CELL> <EXPR>` -> `SET_OK <CELL>=<VAL>`
- `GET <CELL>` -> `VAL <CELL>=<VAL>`
- `LIST`
- `EVAL`
- `CLEAR`
- `QUIT`

## Build & Test

```bash
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
python3 core/eval_py.py --self-test
```

Remove one literal or formula with `UNSET A1` or `{"cmd":"UNSET","cell":"A1"}`. Dependent formulas recalculate using the normal sparse-cell rules. `CLEAR` still empties the whole sheet.
