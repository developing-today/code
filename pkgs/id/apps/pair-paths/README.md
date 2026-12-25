# Pair Paths (pair-paths)

A Numberlink-style path puzzle on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. Join each pair of matching letters with a path of orthogonal steps. Paths may not cross, and together they must fill every cell of the grid.

The game is pure: it reads no clock and no random source. The deal comes from the seed alone, so the same seed and the same moves give the same game on every surface.

## Rules

- The grid is 5x5 to 8x8. Each pair of capital letters (`A`, `B`, ...) is two endpoints of one colour.
- A path starts at one of its pair's endpoints and steps up, down, left or right. It may not repeat a cell, enter another pair's endpoint, or run on past its own other endpoint.
- Drawing a path over another colour's path cuts that path back to just before the crossing.
- The puzzle is solved when every pair is joined and every cell is covered.

## Deals

A deal starts from a path that snakes through every cell, shuffles it with backbite moves (join an end of the path to a neighbouring cell and reverse the loop that makes), then cuts it into segments of three or more cells. Each segment's two ends become a pair, so every deal has at least one full solution. The seed picks the size (5 to 8) unless `new <seed> <size>` names one.

## Controls

| Surface | Control                                                                                                                                |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Text    | `draw <letter> <row,col> ...` replaces that letter's path, starting at one of its endpoints                                            |
| Text    | `clear <letter>`, `reset`, `new <seed> [5\|6\|7\|8]`                                                                                   |
| Pointer | Tap an endpoint to start its path, tap next to the tip to extend it, tap a path cell to cut back to it, tap the far endpoint to finish |
| Pointer | A secondary tap clears the path under it                                                                                               |

Rows and columns are numbered from 1, so `draw a 1,1 1,2 2,2` runs from the top-left corner.

## Views and records

The text view shows endpoints as capital letters, path cells as small letters and empty cells as dots, with the number of joined pairs, filled cells and moves. Records carry the grid, each path, those counts and whether the puzzle is won. They never carry the routes the deal was cut from.

## Snapshot

A snapshot encodes a JSON object (`version: 1`) holding `seed`, `size_pref` (`0` or `5`–`8`), and `history`, with `grid` and `won` as checks. `restore` re-deals and replays the moves, and falls back to `init(0)` if the JSON is malformed, any move fails, or a check disagrees.

## Platforms and capabilities

Declared in `app.toml` (`id = "pair-paths"`, `name = "Pair Paths"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`):

- Route: `/pair-paths` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/pair-paths-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/pair-paths/game/main.roc        # 23 expect checks in game/Game.roc
bash apps/pair-paths/program/build.sh         # builds program/pair-paths.wasm
bash apps/pair-paths/web/build.sh             # builds web/pair-paths-web.wasm
bash apps/pair-paths/stdio/build.sh           # builds stdio/pair-paths-stdio
node apps/pair-paths/test-web.mjs
```
