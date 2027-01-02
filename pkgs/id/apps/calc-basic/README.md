# Calculator (`calc-basic`)

Exact base-10 calculator, the first app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Arithmetic uses Roc `Dec` (128-bit fixed point, 18 decimal places), so `0.1 + 0.2` is exactly `0.3`. Results keep 18 fractional digits and drop trailing zeros; decimal conformance vectors in `core/App.roc` pin the scale, the rounding of digits past the 18th, and the overflow edge (#22988).

## Commands

The same line protocol works on every surface:

- an expression such as `2 + 2`, `(1 + 2) * 3`, `50 * 10%` or `ans / 4`: `+ - * /` with the usual precedence, unary minus, parentheses, postfix `%` (divide by 100), `ans` (the last result) and `mem` (the memory register)
- `eval <expression>`: the same thing, spelled as a command
- `round <places> <mode> <expression>`: explicit 0–18 decimal places, `half-even`, `half-up`, `floor` or `ceiling`. For example, `round 2 half-even 1.005` gives `1.00`, while `round 2 half-up 1.005` gives `1.01`. It rounds the evaluated exact Dec result, preserves the selected scale in the display and tape, and is unavailable during active scored challenges. Ordinary expressions retain compact display. Launchpad’s Round form exposes all precisions and modes.
- `mc`, `mr`, `m+`, `m-`: clear, recall, add the display to, or subtract it from memory
- `clear`: reset the display and the tape and keep memory
- `ac`: reset everything
- `challenge`, `check`, `hint`, `next`: scored target rounds (below)
- `reset`: back to a fresh calculator, preserving the seed setup; `help` / `usage`: list commands

Commands are exact and case-insensitive, and the view's state-aware `Buttons:` row lists exactly the live typed commands (dead presses omitted), so the default-controls deck, text box and Quake terminal all agree. A zero-argument command with extra words (`reset now`, `check now`), an unknown word, and empty input all report a loud `ERROR` and change no state at all, not even the step counter; no-op challenge presses report `NOTICE` likewise. The init seed picks the starting challenge round (`1 + seed % 5`), and `reset` preserves that seed.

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

[`app.toml`](app.toml) declares:

- **App Identity (`[app]`)**: `id = "calc-basic"`, `name = "Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program Entry (`[program]`)**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface (`[interfaces.web]`)**: `mode = "adapter"`, `route = "/calc-basic"`
- **Platforms (`[platforms]`)**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-basic-web.wasm"`
- **Purity & Permissions (`[platforms]`)**: `purity = "pure"`, `permissions = []`

## Host ABI & Platform Contracts

Calculator implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md), and the [Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol):

- **Core Package (`core/main.roc`, `core/App.roc`)**: Exports `State` (`core/App.roc:66`), `program = { init, update, view, layout, records, wants, snapshot, restore }` (`core/App.roc:68-78`), and `stdio_program` (`core/App.roc:80-85`), with `83` inline `expect` tests (`core/App.roc:893-1114`).
- **Wants Subscription (`core/App.roc:804-805`)**: `wants = |_model| "{}"`, matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).
- **`roc-world` Adapter (`program/main.roc`, `program/build.sh`)**: Binds `program = App.program` against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc). `bash program/build.sh` runs a standalone `wasm32` build (`--wasm-memory=8454144`), `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate` to produce `program/calc-basic.wasm`.
- **`roc-web-wasm` Adapter (`web/main.roc`, `web/build.sh`)**: Binds `program = App.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc). `bash web/build.sh` runs the same `wasm32`/`wasm-opt`/`wasm-tools` pipeline plus `wasm_size_budget calc-basic calc-basic-web.wasm` ([`../../examples/wasm-size-budget.sh`](../../examples/wasm-size-budget.sh)) to produce `web/calc-basic-web.wasm`.
- **`roc-stdio` Adapter (`stdio/main.roc`, `stdio/build.sh`)**: Binds `program = App.stdio_program` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc). `bash stdio/build.sh` compiles `stdio/calc-basic-stdio` (`--target=x64musl`).

## Challenge mode

`challenge` starts a scored target round (make `ans` exactly 42 using both `*` and `+`, then exact-decimal, parenthesis, percent and memory rounds; the five target kinds scale up every cycle, so round 6 wants 52, round 7 wants 0.6, and so on; the seed chooses which kind a run opens on). The goal line always shows the target, score and lives, with `DANGER last life` at one life, above a verbatim state-aware `Buttons:` row. Use the calculator freely, then `check` submits the display — only an expression entered during the current round counts, so a result staged before the round started cannot win it, and checking with no fresh expression costs no life. Anti-oracle rules close the echo cheats: the qualifying entry may not use `ans`, may not use `mem` outside the memory round, may not contain the target as a literal, and may not pad with identity operations (`* 1`, `/ 1`, `* 0`, `* 100%`); in the memory round the stored value must differ from the target, so `100`, `m+`, `mem * 10` wins round 5 but staging 1000 and echoing it does not. A wrong check costs one of 3 lives (2 from round 11); the first `hint` each round costs 25 off that round's payout, 25 more per cycle (even at score 0, and repeats are free and say so); winning banks 100 + 25 per remaining life + 25 per completed cycle minus any hint debt and earns a grade (S/A/B/C/D from lives lost and hint use, F for a loss, also in records). `next` escalates after a win and retries the same round after a loss; pressing `challenge` mid-round is a `NOTICE` no-op that never wipes the run, and junk input is a loud `ERROR` with zero state change. Semantic actions for eval/memory/clear/ac/reset sit alongside the `Buttons:` row; challenge state (round, score, lives, state, grade, seed) is in records and snapshots. Snapshot game state is additive (`round:score:lives:state:hints:fresh`, plus `seed` and a `check` checksum over seed/steps/ans/mem/tape/game): legacy snapshots with no game field or the older 4-field form restore as before, a malformed or implausible game string (score not a multiple of 25 or above the maximum bankable for its round, lives above the round's cap) falls back to calculator-only, fresh credit with an empty tape is revoked, and a current snapshot whose checksum does not match has its challenge discarded instead of trusting forged score/lives.
