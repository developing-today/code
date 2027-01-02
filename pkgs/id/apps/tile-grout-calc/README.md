# Tile & Grout Calculator

[Open Tile & Grout Calculator](https://id-launchpad.developing-today.workers.dev/try/#tile-grout-calc) or enter `tile 3 4 30 10 3 10 12`. A 3 x 4 m floor with 30 x 30 cm tiles at 10% waste needs 147 tiles: 12 m2 / 0.09 m2 per tile = 133.33, x 1.1 for waste = 146.67, rounded up. At 12 tiles per box that is 13 boxes, and 3 mm joints 10 mm deep take 2.40 L of grout under the model below. Single-line commands are bounded to 160 UTF-8 bytes (`core/App.roc`).

Enter floor length and width in metres (0.01-99.99), a square tile size in centimetres (1-200), a whole waste percentage (0-100), joint width (1-50 mm) and depth (1-100 mm), and tiles per box (1-999). Waste applies before rounding up to whole tiles. Grout volume model: the joints form a two-direction grid, so grout volume = floor area x 2 x joint width x joint depth / tile size, reported in litres - a planning estimate, not a substitute for the grout maker's coverage chart.

Use `example` for the sample, `help` for usage, or `reset` to clear it. `core/App.roc` also includes `id-utility-kit` workspace commands (`samples`, `sample <name>`, `preset save|load|del <name>`, `presets`, `history`, `history clear`, `undo`, `redo`, `pin a|b|clear`, `compare`, and `export csv|md|json|graph`). Saved inputs store the last valid `tile <length> <width> <tile_cm> <waste> <joint_mm> <depth_mm> <per_box>` command string and restore the last valid calculation (non-`tile ` snapshots fall back to `init(0)`). The same local Roc program runs across all declared hosts.

## Arcade challenge

Type `play` (or tap **play**) to start an 8-job tiling campaign: each job gives a floor size, tile size and waste percentage (some jobs ask for boxes at a given tiles-per-box), and you must order the exact count - too low leaves the floor short, too high over-orders. Tiles needed is `ceil(area / tile area x (1 + waste%))` and boxes is `ceil(tiles / per-box)`, the same rounding as the calculator. Jobs escalate from a small floor in large tiles through waste and box conversions to a roughly 10 x 8 m floor in 45 cm tiles, 6-ish per box. Job sizes are derived from the host seed (seed 0 is the classic hand-checked set) and the seed advances after every campaign, quit or reset, so answers cannot be memorised across replays; a shuffled job also never coincides with the example/sample answers or the classic answer for its job, so the tool never leaks it.

GOAL: clear all 8 jobs for a grade S-F (a perfect campaign scores 1930; S from 1750, and even a late loss can earn C/D). DANGER: you get 3 lives per campaign and 3 tries per job, dropping to 2 tries on jobs 7-8: running out of tries costs a life and retries the job (hints already used still count, and the answer is not revealed), and losing the last life ends the campaign. A miss breaks your streak and costs `5 + 5 x job` points. A correct answer scores `50 + 25 x job + 25 x unused tries + 10 x streak - (10 + 5 x job) x hints`. Commit an answer with `answer <n>`, a bare number, or `+`/`++`/`+++` and `-`/`--`/`---` to set your pick (clamped to 1-999) then `answer`. The declared `Buttons:` row is state-aware - `[play] [example] [reset]` while idle, `[+] [++] [+++] [-] [--] [---] [answer] [hint] [undo] [quit] [reset]` during a job, `[next] [quit] [reset] [example]` after a win or loss - and every label is an exact command the parser accepts, so the button deck, text box and terminal all drive the same commands; command words are case-insensitive and extra words or out-of-range numbers are rejected with a DANGER notice instead of being silently ignored or using a try. `hint` gives up to 3 staged hints per job (a fourth is refused), `undo` restores only your pick - tries, hints, lives and score stand, so it cannot refund a miss or revive a loss - `score` shows the standings and grade, `next` restarts after a win or loss with fresh job sizes, and `quit` leaves the game. `reset` during or after a campaign clears only the campaign, keeping your calculator result and workspace; idle `reset` clears the calculator but preserves the seed setup. The calculator and workspace are paused mid-job - quit first - and using the calculator after a win or loss clears the campaign. Campaign state rides in a `game ...` suffix on the snapshot plus an additive ` seed <n>` suffix, so older snapshots without the seed restore exactly as before (classic jobs, legacy score/tries caps); implausible campaign lines (a win before job 8, points banked for uncleared jobs, a running job with no lives, too many tries for the job) are rejected.

## Platforms and capabilities

Declared in `app.toml`:

- Identity & program: `id = "tile-grout-calc"`, `name = "Tile & Grout Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- Route: `/tile-grout-calc` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/tile-grout-calc-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`core/App.roc:37` returns `wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Tests and builds

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tile-grout-calc/core/main.roc  # 34 expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tile-grout-calc/program/build.sh  # builds program/tile-grout-calc.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/tile-grout-calc/web/build.sh      # builds web/tile-grout-calc-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/tile-grout-calc/stdio/build.sh    # builds stdio/tile-grout-calc-stdio
```

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports `App.program` and `App.stdio_program` with `wants = |_model| "{}"` (`core/App.roc:36-37`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** `program/main.roc` ([`roc-world`](../../examples/roc-world/ABI.md)) and `web/main.roc` ([`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), bundle `web/tile-grout-calc-web.wasm`) bind `App.program`; `stdio/main.roc` ([`roc-stdio`](../../examples/roc-stdio/README.md)) binds `App.stdio_program`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/tile-grout-calc"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).

### Manifest (`app.toml`) Audit

- **Run:** `20270102-000606z` (2027-01-02T00:06:06Z / 2027-01-01T18:06:06-06:00)
- **Model:** `Gemini` (executing runtime exposes only the generic name `Gemini`)
- **Selection seed:** `Gemini|2027-01-02T00:06:06Z|2027-01-01T18:06:06-06:00`
- **Base SHA:** `eeb891f7e24a7fb888bd1ecd81d0065652eba71b`
- **Parity:** `id = "tile-grout-calc"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `core/App.roc:37`, `34` inline `expect` checks in `core/App.roc`.
- **Notes:** No semantic or schema drift found between app.toml and core/App.roc.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
