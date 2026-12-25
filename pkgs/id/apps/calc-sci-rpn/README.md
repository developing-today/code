# Scientific RPN calculator (`calc-sci-rpn`)

A scientific calculator with an RPN stack and an algebraic mode, the fifth app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Every number is a Roc `Dec`. Square root, `exp`, `ln`, `log`, the trig functions and their inverses are computed in pure Roc (Newton steps and Taylor or atanh series on `Dec`), so results are the same on every target. Results are shown rounded to 10 decimal places while the stack keeps full precision, so `0.1 0.2 +` is exactly `0.3`.

## Commands

The same line protocol works on every surface.

RPN mode (the default) takes space-separated words, applied left to right; a line either applies whole or not at all:

- numbers push; `push 3` also works
- `+ - * / ^ hypot swap` take two numbers
- `neg inv sqrt sq abs sin cos tan asin acos atan ln log exp` take one
- `dup drop clear`, and `sum mean sd` (sample standard deviation) over the whole stack
- `pi e` push constants
- `sto <name>` stores the top of the stack; `rcl <name>` or a bare `<name>` pushes it

Algebraic mode (`alg`) evaluates expressions such as `2 + 3 * 4`, `-2^2`, `hypot(x, 4)`, `sin(30)` or `pow(2, 10)`, assigns with `r = 5`, and reads the top of the stack as `ans`. Results are pushed onto the same stack.

- `rpn` / `alg`: switch mode
- `deg` / `rad`: angle units (radians by default)
- `eval <expr>`: evaluate algebraically in either mode
- `undo`, `redo`: walk the journal of changes
- `journal`: count the journal's entries
- `reset`: clear the stack and variables

## Journal

Every change, including mode and angle switches, is a journal entry holding the line that made it. `undo` and `redo` move along the journal, and a new line clears what was undone. The journal keeps the last 64 entries; older ones fold into the starting state. A snapshot stores that starting state and the journal's lines, and restore replays them, so the restored state is exactly the one the journal describes.

The design's host-backed `journal.append` / `journal.read` capability is not yet wired for Roc apps, so this slice keeps the journal in the app's own state and declares no permissions.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf '3 4 hypot\ndeg\n30 sin\nundo\nalg\n2 + 3 * 4\n' | ./stdio/calc-sci-rpn-stdio
```

Build outputs are gitignored.

### Declared Manifest (`app.toml`)

- **App & Program:** `id = "calc-sci-rpn"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/calc-sci-rpn"`, `wasm_bundle = "web/calc-sci-rpn-web.wasm"`
- **Purity, Permissions & Tests:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 70 inline `expect` checks in `core/App.roc`)

## Challenge mode

`challenge` starts a scored target round (leave one stack value, 5, finishing with `hypot`, then sqrt, degree-sin, power and log rounds). Use the stack freely, then `check` submits it: a wrong check costs one of 3 lives, `hint` costs 25 points, winning banks 100 + 25 per remaining life, and `next` escalates after a win or retries after a loss. The view declares `[Challenge] [Check] [Hint] [Next] [Help]` buttons for the default-controls deck, auto text box and Quake terminal; challenge state is in records and snapshots (legacy snapshots restore calculator-only).
