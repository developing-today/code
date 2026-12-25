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
- `challenge`: start a challenge run (aliases `play`, `game`); `challenge off` leaves it
- `answer <n>`: answer the current challenge question (alias `guess`); evaluating any expression with the answer as its value also counts
- `hint`: buy a clue about the challenge answer for 5 points
- `next`: after a win or loss, start the next, harder challenge level, keeping the banked score
- `quit`: leave challenge mode and return to the calculator

Values stay within plus or minus 10^19. A result outside that range is reported as an overflow error, and division by zero is an error; neither crashes the app. The tape keeps the last 8 calculations.

## Challenge mode

`challenge` starts a run of escalating arithmetic questions (`+`, `-`, `*`, generated deterministically from the step counter when the run starts, so the same history replays the same run). Answer with `answer <n>` or by evaluating an expression whose value is the answer; the display and tape update as usual. A correct answer scores 20 points plus a 5-point bonus per consecutive correct answer (the streak); a wrong answer loses one of 3 lives and resets the streak, and a syntax error costs nothing. Reaching the goal score (100 points at level 1, 40 more per level) wins the run; losing all 3 lives loses it. `hint` costs 5 points and reveals the answer's parity and tens range, never the answer itself. After a win or loss, `next` starts the next level — higher goal, larger operands — with the banked score kept. `quit` (or `challenge off`) returns to the calculator; quitting mid-run forfeits that run's unbanked points, while quitting after a win or loss banks them and arms the harder level. The view always shows the challenge state, score, goal, lives, streak, round and level, plus a `[Challenge] [Hint] [Next] [Clear]` button row. Outside a run, every calculator command behaves exactly as before.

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

`app.toml` declares `id = "calc-basic"` (`version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/calc-basic"`) and supports `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/calc-basic-web.wasm"`. `core/App.roc` emits `wants = |_model| "{}"` and contains 63 inline `expect` tests.
