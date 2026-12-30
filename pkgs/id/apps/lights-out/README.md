# Lights Out

A deterministic single-player light-toggling puzzle targeting all eight
`app.toml` platforms (`roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`; #26148).

The board is a 5×5 grid of lights. Pressing a light toggles it and its
orthogonal neighbours. Turn every light off to win.

## Deals

Starting from all lights off, the seed presses a set of 3 to 10 distinct
cells, so every deal can be solved. `init(seed)` picks how many presses
from the seed; `new <seed> <presses>` picks it directly. Pressing a cell
twice cancels it and the order of presses never matters, so a deal is
solved by pressing a set of cells once each. On 5×5 three non-empty press
patterns change nothing, so every deal has exactly four solving sets; par
is the size of the smallest.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                |
| ----------- | --------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `press <row> <col>` (aliases `p <row> <col>`, `press <row><col>`, `<row><col>`, `<row>,<col>`)                        |
| stdio, text | `hint` (`h`) names a press from a smallest remaining solving set, −100 score                                          |
| stdio, text | `undo` (`u`) takes the last press back                                                                                |
| stdio, text | `par` shows or hides the par line; it is not a press                                                                  |
| stdio, text | `retry`/`reset` repeats the deal; `next` after a win deals one press harder (max 10); `new <seed> [3-10]` deals again |
| web, world  | Primary click presses a light. Pointer `x` is the column and `y` the row, from 0.                                     |

The move counter counts presses (undo lowers it). A deal has a press
budget of par + 6: spend it without turning every light out and the deal
is lost — press, hint, undo and `next` then refuse, and `retry` re-deals
the same game. The view warns when three or fewer presses remain, and
earlier when the smallest remaining solving set no longer fits the
budget (a dead end unless presses are undone). Score is 1000 for a par
solve with no hints, −50 per press over par and −100 per hint, floored
at 100; it grades S (1000), A (≥900), B (≥750), C (≥550), D (≥350) or F,
shown live as grade pace and final on a win; a lost deal is always F.
Retry, `next` and `new` keep the par-display setup. Illegal moves (out
of range, malformed, or any press after the win or loss) leave the state
unchanged.

## State

`snapshot` holds the seed, the number of deal presses, the move history,
the lights and the press count; `restore` re-deals, replays the history,
and restores a fresh seed-zero game if any move does not apply or the
checks disagree. The budget, presses left, lost flag and grade are
derived from par and the press count, so the version-1 snapshot schema
is unchanged; replay does not enforce the budget, so a pre-budget
snapshot that pressed past it restores to its recorded board (as a win,
or as lost with retry open) instead of being dropped. `records` shows
the lights, the counts, par, budget, presses left, lost and grade; the
solving set is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lights-out/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lights-out/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lights-out/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lights-out/stdio/build.sh
node pkgs/id/apps/lights-out/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity & metadata:** `id = "lights-out"`, `name = "Lights Out"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program entrypoint:** `[program]` `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/lights-out"`, `wasm_bundle = "web/lights-out-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & I/O:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:432` sets `wants = |_model| "{}"`; 24 inline `expect` tests plus [`test-web.mjs`](test-web.mjs))

## Host ABI & Platform Contracts

- **`roc-world` & `roc-web-wasm`:** [`program/main.roc`](program/main.roc) and [`web/main.roc`](web/main.roc) bind the 8-field `Game.program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **`roc-stdio`:** [`stdio/main.roc`](stdio/main.roc) binds `Game.stdio_program` directly for line-mode terminal play.
- **Host build scripts:** [`program/build.sh`](program/build.sh), [`web/build.sh`](web/build.sh), and [`stdio/build.sh`](stdio/build.sh) build `program/lights-out.wasm`, `web/lights-out-web.wasm`, and `stdio/lights-out-stdio`.
