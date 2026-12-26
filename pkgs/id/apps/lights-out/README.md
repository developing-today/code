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

| Surface     | Action                                                                            |
| ----------- | --------------------------------------------------------------------------------- |
| stdio, text | `press <row> <col>`                                                               |
| stdio, text | `par` shows or hides the par line; it is not a press                              |
| stdio, text | `reset` repeats the deal; `new <seed> [3-10]` deals again                         |
| web, world  | Primary click presses a light. Pointer `x` is the column and `y` the row, from 0. |

The move counter counts presses. Illegal moves (out of range, malformed,
or any press after the win) leave the state unchanged.

## State

`snapshot` holds the seed, the number of deal presses, the move history,
the lights and the press count; `restore` re-deals, replays the history,
and restores a fresh seed-zero game if any move does not apply or the
checks disagree. `records` shows the lights, the counts and par; the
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

## Manifest metadata (`app.toml`)

- **App:** `lights-out` (`Lights Out`, `0.1.0`), `primary_genre = "indie"`, `genres = ["indie", "strategy"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/lights-out"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lights-out-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`; 20 `expect` tests in `game/Game.roc`, plus `test-web.mjs`)
