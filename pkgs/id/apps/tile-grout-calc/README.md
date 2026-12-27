# Tile & Grout Coverage Estimator

[Open Tile & Grout Calculator](https://id-launchpad.developing-today.workers.dev/try/#tile-grout-calc) or enter `tile 3 4 30 10 3 10 12`. A 3 x 4 m floor with 30 x 30 cm tiles at 10% waste needs 147 tiles: 12 m2 / 0.09 m2 per tile = 133.33, x 1.1 for waste = 146.67, rounded up. At 12 tiles per box that is 13 boxes, and 3 mm joints 10 mm deep take 2.40 L of grout under the model below. Single-line commands are bounded to 160 UTF-8 bytes (`core/App.roc`).

Enter floor length and width in metres (0.01-99.99), a square tile size in centimetres (1-200), a whole waste percentage (0-100), joint width (1-50 mm) and depth (1-100 mm), and tiles per box (1-999). Waste applies before rounding up to whole tiles. Grout volume model: the joints form a two-direction grid, so grout volume = floor area x 2 x joint width x joint depth / tile size, reported in litres - a planning estimate, not a substitute for the grout maker's coverage chart.

Use `example` for the sample, `help` for usage, or `reset` to clear it. `core/App.roc` also includes `id-utility-kit` workspace commands (`samples`, `sample <name>`, `preset save|load|del <name>`, `presets`, `history`, `history clear`, `undo`, `redo`, `pin a|b|clear`, `compare`, and `export csv|md|json|graph`). Saved inputs store the last valid `tile <length> <width> <tile_cm> <waste> <joint_mm> <depth_mm> <per_box>` command string and restore the last valid calculation (non-`tile ` snapshots fall back to `init(0)`). The same local Roc program runs across all declared hosts.

## Arcade challenge

Type `play` (or tap **play**) to start an 8-job tiling campaign: each job gives a floor size, tile size and waste percentage (some jobs ask for boxes at a given tiles-per-box), and you must order the exact count - too low leaves the floor short, too high over-orders. Tiles needed is `ceil(area / tile area x (1 + waste%))` and boxes is `ceil(tiles / per-box)`, the same rounding as the calculator. Jobs escalate from a small floor in large tiles through waste and box conversions to a 10 x 8 m floor in 45 cm tiles at 10% waste, 6 per box. Job inputs deliberately differ from the example and the built-in samples, so the calculator never leaks a job answer.

You get 3 tries per job and 3 lives per campaign: three misses on one job cost a life and retry it (hints already used still count, and the answer is not revealed), and losing the last life ends the campaign. A miss breaks your streak. A correct answer scores `50 + 25 x job + 25 x unused tries + 10 x streak - 15 x hints`; a miss costs 10 points. Commit an answer with `answer <n>`, a bare number, or `+` / `-` to set your pick then `answer`. The declared row `Buttons: [play] [answer] [+] [-] [hint] [undo] [next] [quit] [reset]` lists exact commands the parser accepts, so the button deck, text box and terminal all drive the same commands; command words are case-insensitive and extra words are rejected with a DANGER notice instead of being silently ignored. `hint` gives up to 3 staged hints per job (a fourth is refused), `undo` restores only your pick - tries, hints, lives and score stand, so it cannot refund a miss or revive a loss - `score` shows the standings, `next` restarts after a win or loss, and `quit` leaves the game. `reset` during or after a campaign clears only the campaign, keeping your calculator result and workspace; idle `reset` clears everything. The calculator and workspace are paused mid-job - quit first - and using the calculator after a win or loss clears the campaign. Campaign state rides in a `game ...` suffix on the snapshot, so older snapshots without it restore exactly as before; implausible campaign lines (a win before job 8, a score above the perfect campaign, a running job with no lives) are rejected.

## Platforms and capabilities

Declared in `app.toml`:

- Identity & program: `id = "tile-grout-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- Route: `/tile-grout-calc` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/tile-grout-calc-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Tests and builds

Run in the pinned ID build environment from `pkgs/id/apps/tile-grout-calc/`:

```sh
roc test core/main.roc        # 31 expect checks in core/App.roc
bash program/build.sh         # builds program/tile-grout-calc.wasm
bash web/build.sh             # builds web/tile-grout-calc-web.wasm
bash stdio/build.sh           # builds stdio/tile-grout-calc-stdio
```
