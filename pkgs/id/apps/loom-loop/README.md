# Loom Loop

Loom Loop is a six-level arcade campaign over strand crossings. Each level
hides its target weave: the view never prints the goal pattern, and the only
feedback is how many crossings currently match it. Every weave costs one move
from the level's budget, clearing a level banks points for the moves left
over, and running out of moves ends the attempt — retrying the level keeps
the score banked so far. Clearing all six levels wins the campaign. The seed
is normalized modulo 100; an odd seed flips every target crossing
over <-> under, so the same campaign plays mirrored. The pure Roc game
package is shared by the ID world, browser WASM and line-oriented host.

| Level | Crossings | Move budget |
| ----- | --------- | ----------- |
| 1     | 3         | 10          |
| 2     | 4         | 12          |
| 3     | 5         | 14          |
| 4     | 5         | 13          |
| 5     | 6         | 16          |
| 6     | 6         | 15          |

Crossings are named by strand pair (`A/B`, `A/C`, `B/C`, `A/D`, `B/D`,
`C/D`); a level shows only its first crossings from that list. Clearing a
level scores `100 + 10` per unused move, so a perfect campaign — every
crossing woven with the fewest possible taps — totals 970 points. The view
lists the crossing rows first (so pointer rows line up with crossings), then
a `LOOM LOOP  Level n/6  Score s` header, a status line with the correct
count (`x/L`) and moves left, a notice line, and the controls. The notice
repeats the correct-count feedback after each weave, announces level clears
with the points banked, and calls out the out-of-moves and champion states.

## Controls

- `a` / `left` and `d` / `right` move the cursor across the level's
  crossings, wrapping at both ends.
- `flip` / `enter` / `space` cycles the selected crossing from open (`?`) to
  over (`O`) to under (`U`) and back to open (`?`), costing one move.
- `tap:0` through `tap:5` cycle a crossing directly (a tap past the level's
  last crossing does nothing). A primary pointer release click JSON event
  (`type: "pointer"`, `event: "release"`, `button: "primary"`,
  `is_click: true`, `x < 28`) on one of the first `L` crossing rows
  (`y < L`) does the same.
- `u` / `U` / `undo` / `UNDO` undoes one weave (history retains up to the
  last 64 weaves); the move is not refunded.
- `r` / `R` retries the current level with a fresh loom and move budget,
  keeping the banked score. When a level is lost (out of moves),
  `enter` / `space` / `r` / `R` retry it the same way. Once the campaign is
  won, only `reset` / `RESET` applies, restarting the whole campaign from
  level 1 with the same seed; `reset` / `RESET` does that at any time.

Text labels identify each strand pair and `OPEN`/`OVER`/`UNDER` state without
relying on color.

## Platform contract, state, and records

`app.toml` registers `loom-loop` (`primary_genre = "indie"`,
`genres = ["indie", "strategy"]`) on `/loom-loop` (`mode = "adapter"`) for
`roc-world`, `roc-web-wasm` (`wasm_bundle = "web/loom-loop-web.wasm"`),
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` with `default_surface = "text"`, `line_mode = true`,
`purity = "pure"`, `permissions = []`, and `[accessibility]` declarations
(`input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`,
`colour_dependence = "none"`, `text_alternatives = "full"`). `wants` returns
`"{}"`.

The versioned save from `snapshot` is
`LL2:<seed, two digits>:<level>:<score>:<moves>:<loom>`, where the loom uses
`?`, `O`, or `U` per crossing. `restore` validates the save (level 1-6, loom
length matching the level, moves within budget, score at most 2000) and
derives the phase: won only for a solved level 6, lost when the budget is
spent on an unsolved loom, otherwise in progress; a solved non-final loom is
non-canonical because play would already have advanced. Restored games start
with `cursor = 0` and empty undo history, and anything malformed or
non-canonical resets to the initial state (`init(0)`). Legacy `LL1:<three
crossing marks>` saves still restore as a level-1 game on seed 0, except a
solved legacy loom, which advances to a fresh level 2 with 160 points (as if
cleared in four moves).

`records` emits JSON with `app_id`, `save_version` (`2`), `level`, `score`,
`moves`, `loom`, `solved` (true only once the campaign is won), and
`app_result` (`app_id: "loom-loop"`, `result_kind: "puzzle"`, `players: []`,
`outcome: "in_progress" | "lost" | "won"`, `score`, `summary`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/loom-loop/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/stdio/build.sh
```

The campaign's golden path — a perfect 970-point run, plus the level-1
clear, the out-of-moves retry, snapshot/restore round-trips, and the legacy
save migration — is the Roc expect suite in `game/Game.roc` (26 inline
`expect` tests). The build scripts emit `program/loom-loop.wasm`,
`web/loom-loop-web.wasm`, and `stdio/loom-loop-stdio`.
