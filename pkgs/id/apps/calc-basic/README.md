# Calculator (`calc-basic`)

Exact base-10 calculator, the first app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Arithmetic uses Roc `Dec` (128-bit fixed point, 18 decimal places), so `0.1 + 0.2` is exactly `0.3`. Results keep 18 fractional digits and drop trailing zeros; decimal conformance vectors in `core/App.roc` pin the scale, the rounding of digits past the 18th, and the overflow edge (#22988).

## Commands

The same line protocol works on every surface:

- an expression such as `2 + 2`, `(1 + 2) * 3`, `50 * 10%` or `ans / 4`: `+ - * /` with the usual precedence, unary minus, parentheses, postfix `%` (divide by 100), `ans` (the last result) and `mem` (the memory register)
- `eval <expression>`: the same thing, spelled as a command
- `mc`, `mr`, `m+`, `m-`: clear, recall, add the display to, or subtract it from memory
- `clear`: reset the display and the tape and keep memory
- `ac`: reset everything
- `challenge`, `check`, `hint`, `next`: scored target rounds (below)
- `reset`: back to a fresh calculator; `help` / `usage`: list commands

Commands are exact and case-insensitive, so the declared `[Challenge] [Check] [Hint] [Next] [Help]` buttons work verbatim on the text and terminal surfaces alike. A zero-argument command with extra words (`reset now`, `check now`), an unknown word, and empty input all report an error instead of acting or staying silent.

Values stay within plus or minus 10^19. A result outside that range is reported as an overflow error, and division by zero is an error; neither crashes the app. The tape keeps the last 8 calculations.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf '0.1 + 0.2\n' | ./stdio/calc-basic-stdio
```

Build outputs are gitignored.

## Manifest metadata

`app.toml` declares `id = "calc-basic"` (`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/calc-basic"`) and supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/calc-basic-web.wasm"`. `core/App.roc` emits `wants = |_model| "{}"` and contains 75 inline `expect` tests.

## Challenge mode

`challenge` starts a scored target round (make `ans` exactly 42 using both `*` and `+`, then exact-decimal, parenthesis, percent and memory rounds; the five target kinds scale up every cycle, so round 6 wants 52, round 7 wants 0.6, and so on). The goal line always shows the target, score and lives, with `DANGER last life` at one life. Use the calculator freely, then `check` submits the display — only an expression entered during the current round counts, so a result staged before the round started cannot win it, and checking with no fresh expression costs no life. A wrong check costs one of 3 lives; the first `hint` each round costs 25 off that round's payout (even at score 0, and repeats are free and say so); winning banks 100 + 25 per remaining life minus any hint debt and earns a grade (S/A/B/C from lives and hint use). `next` escalates after a win and retries the same round after a loss; pressing `challenge` mid-round no longer wipes the run. The view declares `[Challenge] [Check] [Hint] [Next] [Help]` buttons for the default-controls deck, auto text box and Quake terminal, plus semantic actions for eval/memory/clear/ac/reset; challenge state (round, score, lives, state, grade) is in records and snapshots. Snapshot game state is additive (`round:score:lives:state:hints:fresh`): legacy snapshots with no game field or the older 4-field form restore as before, and a malformed game string falls back to calculator-only instead of breaking the round cycle.
