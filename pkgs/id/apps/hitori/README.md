# Hitori

A deterministic single-player shading puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26231).

Shade cells of the digit grid so that no digit repeats among the unshaded
cells of any row or column, no two shaded cells touch side by side, and the
unshaded cells stay connected side by side. Any shading that meets all three
rules wins.

## Deals

The seed builds a Latin square (each digit once per row and column) by
seeded row, column and digit shuffles, grows a shading in a seeded order
that keeps shaded cells apart and the rest connected, and gives each shaded
cell a copy of another digit in its row or column. The same seed and size
always give the same deal; `init(seed)` picks 5×5, 6×6, 7×7 or 8×8 from the
seed so every size is reachable.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                                     |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `shade <row> <col>`, `circle <row> <col>` (mark as kept), `clear <row> <col>`, `select <row> <col>`                                        |
| stdio, text | On the selected cell: `s` or `#` shades, `o` circles, `.` or `0` clears                                                                    |
| stdio, text | `reset` repeats the deal; `new <seed> [5\|6\|7\|8]` deals again                                                                            |
| web, world  | Primary click shades a cell or clears a shade; secondary click circles it or clears the circle. `x` is the column and `y` the row, from 0. |

The view marks with `!` every unshaded digit that still repeats in a line
and every shaded cell that touches another, and the status line says whether
the unshaded cells are connected or split. Illegal moves (out of range,
malformed, no change, or any move after the win) leave the state unchanged.

## State

`snapshot` holds the seed, the size, the move history, the marks and the win
flag; `restore` re-deals and replays the history, and restores a fresh
seed-zero game if any move does not apply or a check field disagrees.
`records` shows the digits, your marks and the rule highlights. The
generator's shading is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hitori/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hitori/stdio/build.sh
node pkgs/id/apps/hitori/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.
