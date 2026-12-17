# Peg Solitaire (peg-solitaire)

Peg Solitaire on the 33-hole English cross board, on `roc-world`, `roc-web-wasm` and `roc-stdio`.

The game is pure: it reads no clock and no random source, so the same seed and the same moves give the same game on every surface.

## Rules

- The board is a 7x7 square with its four 2x2 corners cut away, leaving 33 holes. All holes but one start with a peg.
- A peg jumps up, down, left or right over a neighbouring peg into the empty hole just beyond it. The jumped peg is removed.
- The game ends when no jump is left. One peg left in the centre is a perfect finish.

| Pegs left at the end | Finish                         |
| -------------------- | ------------------------------ |
| 1, in the centre     | Perfect                        |
| 1, elsewhere         | One peg left                   |
| 2 or 3               | Excellent                      |
| 4 or 5               | Good                           |
| 6 or more            | The number of pegs left        |

## Seeds

The seed picks the hole that starts empty. Seed 0, and every multiple of 33, is the classic centre start. Seeds 1 to 32 pick the other holes in reading order, from the top row down.

## Controls

| Surface | Control                                                                 |
| ------- | ----------------------------------------------------------------------- |
| Text    | `jump <row,col> <row,col>` jumps from the first hole to the second       |
| Text    | `undo`, `reset`, `new <seed>`                                           |
| Pointer | Click a peg that can jump to select it, then click a highlighted hole   |
| Pointer | Click the selected peg again to deselect it; a secondary click undoes   |

Rows and columns are numbered from 1, so the centre is `4,4`.

## Views and records

The text view shows pegs as `o`, empty holes as `.`, the selected peg as `@` and the holes it can jump into as `+`, with the pegs left, the jumps available and the moves made. Records carry the board, those counts, whether the game is over and the finish.

## Snapshot

A snapshot holds the seed, the jump history and the selection, with the board as a check. A restore re-deals and replays the jumps, and falls back to a fresh seed-zero game if any jump fails or a check disagrees.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/peg-solitaire/game/main.roc
bash apps/peg-solitaire/program/build.sh
bash apps/peg-solitaire/web/build.sh
bash apps/peg-solitaire/stdio/build.sh
```
