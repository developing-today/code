# Stitch & Row Counter

Track row and stitch counts with buttons or the line commands `row` and `stitch`. Set a repeat size with `counter 8`; each eighth row shows a repeat reminder, and `repeat 3` advances three complete repeats.

Enter a square swatch gauge in millimetres with `gauge <stitches> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>`. For example, `gauge 20 10 100 500 500` means 20 stitches and 10 rows over a 100 mm swatch. A 500 mm panel needs 100 stitches across and 50 rows high.

Measurements are whole millimetres and counts are whole numbers. Estimated counts round to the nearest stitch or row, with exact half values rounded up. The current gauge and counter are saved together and restore to the same visible result. `example` loads the 20-stitch gauge and completes three 8-row repeats; `reset` clears them.

## Platforms and build

Declared in `app.toml` (`id = "stitch-row-counter"`, `name = "Stitch & Row Counter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/stitch-row-counter"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/stitch-row-counter-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`)
- **Tests & build scripts:** 152 inline `expect` tests in `core/App.roc`; `program/build.sh` and `stdio/build.sh` (delegating to `pkgs/id/scripts/build-midway.sh`), `web/build.sh`, `verify.sh`, `verify-browser.sh`, and `verify.test.mjs` are checked in

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
bash verify.sh
```

## Arcade pass (2026-12-24, lane TX)

**Pattern Quest** (`challenge` command or the Challenge button) layers an exact-target knitting game over the counter without touching the saved gauge or counter: quest moves advance only quest progress, and with no challenge running the app — lines, records, buttons (plus the additive Challenge button) and the legacy snapshot — is unchanged. `challenge` (re)starts a fresh quest at round 1 with banked score 0, keeping the saved gauge/counter; `reset` during a quest clears only the quest (a second reset, quest inactive, clears everything as before), and `example` loads the plain example when no quest is active.

Each of the 5 rounds asks for an exact row and stitch target within a move budget, with 3 lives. Moves are the counter's own verbs plus one new one: `row` (+1 row), `repeat` (one repeat per move, +the round's repeat size in rows; `repeat <count>` is refused in a quest so repeats cannot be bundled into one move), `stitch` (+1 stitch) and `increase` (+5 stitches). Overshooting either target frogs the move and costs a life; running out of moves or lives loses the round, and `quit` gives the round up. A DANGER line warns at 1 life, at 2 moves left, or when no spare moves remain (including an unwinnable position).

| Round | Target rows | Target stitches | Repeat size | Move budget |
| ----- | ----------- | --------------- | ----------- | ----------- |
| 1     | 8           | 10              | 4           | 6           |
| 2     | 14          | 17              | 6           | 11          |
| 3     | 21          | 23              | 7           | 12          |
| 4     | 30          | 28              | 10          | 13          |
| 5     | 44          | 37              | 11          | 15          |

Scoring: live score is banked score + 10 per quest row + 5 per quest stitch, minus hint penalties (floored at 0). `hint` costs 25 points (max 3 per round; the fourth is refused uncharged) and reports the rows/stitches remaining with a suggested move. Clearing a round banks progress points + 25 per unused move + 50 per remaining life (minus penalties) and shows a QUEST COMPLETE banner with a grade (S: no lives lost and at least 2 moves spare; A: either; B: 2 lives left; C: otherwise); losing shows QUEST FAILED and keeps the previously banked score. `next` after a win or a loss starts the next, harder round with the banked score kept; after round 5 it wraps to cycle 2, where round targets grow by 4 rows and 3 stitches per cycle and the budget grows by 2, floored at the exact-play minimum plus 2 spare moves so later cycles stay winnable. `next` mid-round, and `hint`/`next` with no challenge running, are rejected; counter moves are blocked once a round is won or lost until `next` or `challenge`.

Snapshots encode the quest only while it is active, appended to the usual state as ` quest <status> <round> <cycle> <rows> <stitches> <moves-left> <lives> <banked> <penalty>` (status 1 playing, 2 won, 3 lost), so a quest with no saved gauge/counter snapshots as `state 0 0 0 0 0 0 0 0 quest …`. Inactive snapshots are byte-identical to the legacy format, and restore validates quest ranges and status consistency (a won round is exactly on target, a lost round is out of moves or lives, hint penalties are multiples of 25, and banked score is bounded by a generous per-round award times the rounds that could have been cleared) before accepting the appended form; legacy snapshots, including ones with more than 3 paid hints, still restore unchanged. The pass adds 54 inline `expect` tests (88 total) covering start, progress/scoring, overshoot and budget losses, DANGER, hint cost, clean and scrappy win grades, `next` after win/loss, cycle wrap, buttons/goal lines, snapshot round-trips, and legacy behaviour unchanged.

Second pass (lane UL tranche DH): the view lines always declare the text button row `[Challenge] [Row] [Stitch] [Hint] [Next] [Example] [Help] [Reset]` (65 columns), and typing any button word (`challenge`, `row`, `stitch`, `hint`, `next`, `example`, `help`, `reset`) runs it in the state where it applies. `again` is an alias for `challenge`, restarting Pattern Quest at round 1 with the banked score cleared; the help text mentions both. Snapshot format is unchanged. The pass adds 11 inline `expect` tests (99 total) covering the button row in the view, the `again` restart, and each button command being accepted.

Arcade-quarter second pass (lane XW): the view/stdio/records declare a state-aware `GOAL:` line and verbatim `Buttons:` row — `challenge | row | stitch | repeat | example | help | reset` inactive, `row | stitch | repeat | increase | hint | quit | challenge | help | reset` while playing, `next | challenge | help | reset` after a win or loss — and the layout buttons carry the same labels. Every label works typed verbatim in the text box/terminal; all commands are canonicalised case-insensitively (bracketed labels, `again`/`restart`, `giveup`/`forfeit`, and the old multi-word labels like `add row` / `increase +5` also work). Unknown, empty and extra-word inputs get explanatory feedback naming the current Buttons row and change nothing. `gauge`, `counter` and `example` are locked while a quest is active so the saved setup cannot be silently rewritten mid-round. The pass adds 53 inline `expect` tests (152 total), including exact-play wins of all five rounds to completion (2745 banked) and a lose-to-completion path (budget exhausted, `next`, `quit`, restart).

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)):** `program/main.roc:10` binds `App.program` (`core/App.roc:18`, via `Panel.keep_status`) against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)):** `web/main.roc:10` binds `App.program` (`core/App.roc:18`) against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/stitch-row-counter-web.wasm"`, web adapter route `/stitch-row-counter`).
- **`roc-stdio` platform ([`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)):** `stdio/main.roc:10` binds `App.stdio_program` (`core/App.roc:25`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) for the Zig stdio host ([`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) (`default_surface = "semantic"`, `line_mode = true`).
- **Core ABI hooks & capability contract ([`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc` exports `wants = |_model| "{}"` (`core/App.roc:108-109`), `layout` (`core/App.roc:123-124`), `records` (`core/App.roc:158-159`), `snapshot` (`core/App.roc:682-683`), and `restore` (`core/App.roc:766-767`).
