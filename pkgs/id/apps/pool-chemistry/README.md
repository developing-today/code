# Pool Chemistry Calculator

Enter `dose` followed by three whole non-negative integers: the pool volume in litres (`100` to `1000000`) and the current and target free-chlorine levels in whole tenths of a ppm (`0` to `100`, representing `0.0` to `10.0` ppm). For example, `dose 30000 10 30` raises a 30,000 litre pool from 1.0 to 3.0 ppm: the 2.0 ppm rise needs 30,000 × 2 = 60,000 mg = 60 g of pure chlorine, which is `round_half_up(60,000 × 100 / 65 / 1,000) = 92 g` of 65% calcium hypochlorite.

A target at or below the current level reports `0.0 ppm` and `0 g` with no dose needed. Inputs are single-line and limited to 300 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous calculation intact. Always follow the safety ordering note in the results: never mix chlorine products, and add chemicals to water, never water to chemicals.

## Commands and snapshots

- `dose <litres> <current_tenths> <target_tenths>` — calculate the 65% calcium hypochlorite dose rounded half-up to the nearest gram.
- `example` — load `dose 30000 10 30`.
- `reset` — clear the current calculation and workspace. Pool Rescue setup is never dropped: level and best score survive, and a run in progress (or just finished) restarts at the same level with new pools.
- `help` — display usage help and the sample command.

`snapshot` saves the legacy calculator state in plain text (empty, the space-joined `dose ...` command words, or a `ws1` workspace block), with Pool Rescue state appended additively as described below. `restore` replays those legacy forms exactly as before and falls back to the initial empty state for anything malformed.

## Pool Rescue challenge mode

`challenge` starts Pool Rescue, an arcade dosing drill. The goal and the `DANGER` rule are on screen even while idle, above a working `[Challenge] [Help]` button row: clear 8 of 10 rounds before 3 lives run out. Each round shows a pool volume and a free-chlorine rise (shock rounds 4, 8 and 10 need a much bigger rise); `answer <grams>` — or a bare number while a round is live — guesses the grams of 65% calcium hypochlorite, checked against the same dose formula as the calculator within a tolerance that tightens as rounds and levels escalate. Three tries per round: a failed or skipped round costs a life, and a wild overdose (at least twice the exact dose) costs an extra life on the spot, with `DANGER` warnings on the last life, the last try and the overdose risk. Correct answers score for spare tries, streaks and shock rounds; `hint` narrows the answer range for 40 points (taken from the score, or held as debt against upcoming awards if the score cannot cover it — unpaid debt carries past a small award instead of being forgiven). Hinting every round still wins, but caps the grade: S requires a hint-free run and A allows at most three hints. While a round is live the calculator is locked — `dose`, `example`, and workspace replay (`preset load`, `undo`, `redo`) are refused with an explanation, because they would print the exact answer for free and make the hint cost pointless; read-only workspace commands (`history`, `presets`, `compare`, `export`) still work, and the calculator unlocks between runs. Winning or losing grades the run S/A/B/C; `next` then starts a harder level after a win or retries the same level after a loss (during a round it skips that round for a life), `challenge` restarts the current level, and `quit` (or `quit challenge`) returns to the calculator. Restarts, retries, quits and resets reshuffle the pools (the seed advances) so memorised exact doses from an abandoned run do not replay, and the best score is kept even when a run is abandoned mid-way. Unknown or malformed commands, bare numbers with no round live, and extra arguments all get explicit feedback and leave the run untouched. While a round is live the view shows the goal, live score, lives, streak, tries and cleared count above a `[Challenge] [Hint] [Next] [Quit] [Help]` button row; the win/lose screens drop the dead `[Hint]` button and show `[Challenge] [Next] [Quit] [Help]`. Button labels work verbatim, and the same commands typed in the text box or terminal (lowercase, capitalised, or shouted) do the same thing.

Rounds derive deterministically from the program seed, level and round number. Snapshots stay additive: the legacy calculator snapshot (empty, a `dose ...` command, or a `ws1` workspace block) is written exactly as before, with Pool Rescue state appended as one extra `pool-rescue-v1` tab-separated line only when a run, level, best score, seed or quit state needs remembering. Legacy snapshots without that line restore exactly as they always did, and inconsistent challenge lines (for example a loss claiming 8 cleared rounds) are rejected rather than restored into a broken run.

## Platforms and manifest

Declared in `app.toml` (`id = "pool-chemistry"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/pool-chemistry`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pool-chemistry-web.wasm"`
- **Purity, permissions & tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` and defines 46 inline `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `dose 30000 10 30`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.
