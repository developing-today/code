# Sheets (Excel-but-Python)

Multi-platform reactive spreadsheet with a pure Roc core (`core/App.roc`) targeting all 8 platforms declared in `app.toml`: `roc-world`, `roc-web-wasm` (`web/sheets-web.wasm`), `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`). In `app.toml`, `[platforms]` currently declares `purity = "impure"` and `permissions = ["exec.python"]` (reflecting the optional host Python helper `core/eval_py.py`, though `core/App.roc:146` currently emits `wants = |_model| "{}"`).

## Features

- Reactive `A1`..`Z99` cell grid with formula dependency extraction and deterministic Kahn topological DAG evaluation.
- Python-expression formula syntax in pure Roc: numbers, strings, cell references, ranges (`A1:A5`), arithmetic (`+`, `-`, `*`, `/`, `%`, unary `-`, parentheses), and built-ins (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `ROUND`, `ABS`, `LEN`, `UPPER`, `LOWER`).
- Direct (`A1 = =A1`) and indirect (`B1 = =B2`, `B2 = =B1`) cycle detection returning `#CYCLE!`.
- Isolated cell error handling (`#ERR: ZeroDivisionError`, `#ERR: SyntaxError`) without affecting healthy sibling cells.
- Ambient Python sandbox refusal (`__import__`, `import `, `os.`, `open(`, `subprocess`, `socket`, `eval(`, `exec(`, `__builtins__`, `sys.`) returning `#ERR: sandbox_forbidden`.
- Optional host AST sandbox helper in `core/eval_py.py`.
- Arcade challenge mode: a 7-round escalating formula-puzzle campaign over the sheet's own functions, with a state-aware `Buttons:` row, hint debt, and a frozen/preserved sheet during play (see Challenge Mode below).

## Commands

One command language on every surface: the declared `Buttons:` row, the host text box, the Quake terminal, stdio lines, and JSON events. Verbs are case-insensitive and aliases are canonicalised (`START`/`CHALLENGE` -> `PLAY`, `GUESS`/`SUBMIT` -> `ANSWER`, `CLUE` -> `HINT`, `CONTINUE` -> `NEXT`, `RESET` -> `RESTART`, `EXIT`/`LEAVE` -> `QUIT`, `SCORE`/`PROGRESS` -> `STATUS`, `DELETE`/`REMOVE` -> `UNSET`, `SHOW` -> `GET`, `PUT` -> `SET`). Every refusal (empty, unknown, extra arguments, invalid cell, frozen sheet, unknown/missing JSON command) answers `ERROR: ...` plus the current `Buttons:` row with zero change (cells, challenge, and step counter untouched) -- nothing is silently swallowed or silently mutated.

- `SET <CELL> <EXPR>` -> `SET_OK <CELL>=<VAL>` (refused with `sheet_frozen` while a challenge round is live)
- `UNSET <CELL>`, `GET <CELL>` -> `VAL <CELL>=<VAL>`, `LIST`, `EVAL`, `CLEAR` -> `CLEARED cells=<N>`
- `HELP`, `STATUS`, `QUIT` (exits the challenge while one is running, else `BYE`)
- `PLAY` (start; never wipes a live campaign), `PLAY AGAIN` (after win/lose), `RESTART`/`RESET` (explicit campaign reset, sheet setup preserved)
- `ANSWER <number>` (or just type the number, optionally `=68` style; bare `ANSWER` prompts without using a try)
- `HINT` (30 points, one per round), `NEXT` (harder round), `RETRY` (retry a failed round)

## Challenge Mode

`PLAY` starts a 7-round arcade campaign under a declared `GOAL:` line (solve all 7 rounds before losing 3 lives): each round shows a mini sheet and a formula, and you answer with the exact value the formula would display. Rounds escalate by theme and base points (100–400) from `SUM` basics through `MIN`/`MAX` precedence, `ROUND` with decimals, sparse-range `SUM` + `COUNT`, `LEN` + `ABS`, a `SUM`/`COUNT`/`MAX`/`MIN` composite, and finally a multi-cell dependency chain; `NEXT` announces the harder round it advances to. Round numbers are dealt per attempt and scaled by tier (attempt 0 is the original campaign), so quit/restart/replay never deals the identical campaign; values differ from the seeded sheet, hints state method only (no intermediate results), and the spreadsheet itself is frozen while a round is live or waiting on `NEXT`/`RETRY` -- your setup is preserved untouched and cannot be used as a formula oracle (`GET`/`LIST`/`EVAL` still show it; `SET`/`UNSET`/`CLEAR`/bulk-cells are refused with a `sheet_frozen` notice).

- 3 tries per round (2 at tier 3) with `TOO HIGH` / `TOO LOW` plus close/not-close feedback; every prompt declares `GOAL:`, `SCORE:`/`GRADE:`, and `DANGER:` lines (last try, last life, outstanding hint debt). 3 lives — failing a round costs a life and `RETRY` (or `NEXT`) retries it with score/debt/used-hint kept plus one mercy try (loss eases), losing the last life ends the campaign (`*** GAME OVER ***`). Winning raises the next campaign's tier (larger numbers, +25 base points/round, cap 3); losing eases it; quitting/restarting keeps it.
- Scoring: base 100–400 points by round, +25 per unused try, +10 × current streak. `HINT` is capped at one per round and always costs 30 points: what score cannot pay becomes hint debt repaid from the next award, so a hint at score 0 is never free and repeats are refused without charge. Debt cannot be laundered: `RESTART`/`QUIT` mid-campaign carry the larger of unpaid debt and hint cost spent (cap 90, since the score reset would otherwise refund a paid hint), win/lose carry the unpaid remainder into `PLAY AGAIN`, and even an invalid/forged snapshot restore carries claimed debt; outstanding debt caps the grade at B. Solving round 7 wins (`*** YOU WIN! ***`); win and lose both report score and grade (S ≥ 2100, A ≥ 1800, B ≥ 1400, C ≥ 1000, else D).
- The view and every challenge reply declare a state-aware `Buttons:` row with matching semantic actions -- `Buttons: [Play] [Help] [List] [Eval] [Status] [Quit]` when off, `[Answer] [Hint] [Status] [Help] [Restart] [Quit]` while answering (no `[Hint]` once used, no `[Next]` until solved), `[Next] …` after a solve, `[Retry] …` after a failure, `[Play Again] [Restart] [Status] [Help] [Quit]` after win/lose -- so the host default-controls deck never offers a dead button and every label typed verbatim in the text box or Quake terminal works. JSON events use the same canonical commands (aliases and `play_again`-style names included): `{"cmd":"PLAY"}`, `{"cmd":"ANSWER","answer":"68"}`, `{"cmd":"HINT"}`, `{"cmd":"NEXT"}`, `{"cmd":"QUIT"}`.
- `PLAY` during a campaign refuses instead of silently wiping it; `RESTART`/`RESET` is the explicit setup-preserving reset, and `QUIT` exits the challenge instead of the app while one is running. Challenge state rides in the snapshot as a trailing `challenge` object while active or while phase-0 debt/attempt/tier carry between campaigns, with additive `debt`/`hint_round`/`attempt`/`tier` fields omitted while zero, so legacy and debt-free snapshots (including pre-debt challenge snapshots) restore byte-identically. Forged/inconsistent challenge snapshots (phase/round/solved/tries/lives disagreement, score above what solved rounds could earn, unbounded streak/hints/debt) are discarded with a `RESTORED:` notice and the sheet restored; steps, cell count, and transcript length are capped on restore.

## Build & Test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/sheets/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sheets/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sheets/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sheets/stdio/build.sh
python3 pkgs/id/apps/sheets/core/eval_py.py --self-test
python3 -I pkgs/id/scripts/roc_app_census.py --check --app sheets
```

Remove one literal or formula with `UNSET A1` or `{"cmd":"UNSET","cell":"A1"}` (a missing cell answers `UNSET_OK A1 (already empty)`). Dependent formulas recalculate using the normal sparse-cell rules. `CLEAR` still empties the whole sheet outside a challenge and reports `CLEARED cells=<N>`.

## Manifest & Platforms

- **Manifest:** [`app.toml`](app.toml) (`pkgs/id/apps/sheets/app.toml`, `id = "sheets"`, `name = "Sheets"`, `version = "0.2.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/sheets"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/sheets-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["exec.python"]` (note: `core/App.roc:146` currently returns `wants = |_model| "{}"` and evaluates formulas in pure Roc alongside the optional host Python helper `core/eval_py.py`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, [`core/eval_py.py`](core/eval_py.py), and [`core/App.roc`](core/App.roc) (16 `expect` checks via `roc test pkgs/id/apps/sheets/core/main.roc`)

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Native world host (`program/main.roc` -> `App.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`roc-world`, plus adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `App.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/sheets-web.wasm` for route `/sheets` (`[interfaces.web] mode = "adapter"`).
- **Stdio host (`stdio/main.roc` -> `App.stdio_program`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` (`core/App.roc:146`):** `wants = |_model| "{}"` emits no runtime capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), whereas `app.toml` declares `purity = "impure"`, `permissions = ["exec.python"]` (code-level discrepancy for the optional host Python helper `core/eval_py.py`), `default_surface = "semantic"`, and `line_mode = true`.
- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "impure"`, `permissions = ["exec.python"]` vs `wants = |_model| "{}"` at `core/App.roc:146`, 16 inline `expect` checks); run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app sheets` from the repository root to re-verify.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC)

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/sheets/app.toml`, `core/App.roc` (3196 lines, 16 inline `expect` tests), `core/eval_py.py`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `1ed74ef81f81`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                                              | Status                 |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `[app].id`                    | `"sheets"`                                                                                                            | `core/App.roc:2538` (`app_id` `"sheets"` in `records`)                                                                  | Match                  |
| `[app].name`                  | `"Sheets"`                                                                                                            | `README.md` title                                                                                                       | Match                  |
| `[app].version`               | `"0.2.0"`                                                                                                             | Current manifest version                                                                                                | Match                  |
| `[app].primary_genre`         | `"productivity"`                                                                                                      | Reactive spreadsheet app                                                                                                | Match                  |
| `[app].genres`                | `["productivity", "dev-tool"]`                                                                                        | DAG formula spreadsheet and Python expression sandbox                                                                   | Match                  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `App.program` (`core/App.roc:97-107`)                                                       | Match                  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                                                       | Match                  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `App.program` to `roc-web-wasm`                                                                 | Match                  |
| `[interfaces.web].route`      | `"/sheets"`                                                                                                           | Canonical adapter route matching `app.id`                                                                               | Match                  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:109-114`)           | Match                  |
| `[platforms].default_surface` | `"semantic"`                                                                                                          | Semantic layout surface with state-aware `Buttons:` actions                                                             | Match                  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command and JSON event protocol (`SET`/`GET`/`EVAL`/`PLAY`)                                                        | Match                  |
| `[platforms].wasm_bundle`     | `"web/sheets-web.wasm"`                                                                                               | `web/build.sh:9` outputs `--output=sheets-web.wasm`                                                                     | Match                  |
| `[platforms].purity`          | `"impure"`                                                                                                            | `wants` returns `"{}"` unconditionally (`core/App.roc:145-146`, asserted at `L2824`)                                    | Discrepancy (see note) |
| `[platforms].permissions`     | `["exec.python"]`                                                                                                     | Never requested in `wants`; formulas evaluate in pure Roc while `core/eval_py.py` is an optional standalone host helper | Discrepancy (see note) |

**Discrepancy note**: `app.toml` declares `purity = "impure"` and `permissions = ["exec.python"]`, whereas `core/App.roc:145-146` returns `"{}"` unconditionally from `wants` (explicitly asserted at `core/App.roc:2824`) and evaluates formulas in pure Roc without emitting runtime `exec.python` capability requests. Tracked for maintainer decision between aligning `app.toml` to `purity = "pure"` / `permissions = []` or wiring `exec.python` capability requests in `wants`.
