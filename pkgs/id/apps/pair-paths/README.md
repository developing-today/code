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
| Text    | `draw <letter> <row,col> ...` replaces that letter's path, starting at one of its endpoints (aliases: `path`, `route`, `line`)          |
| Text    | `clear <letter>` (aliases: `erase`, `remove`), `reset` (alias: `restart`), `new <seed> [5\|6\|7\|8]`                                   |
| Text    | `up`/`down`/`left`/`right` extend the active path one step from its tip; also `north`/`south`/`east`/`west`, `arrowup` etc., `↑↓←→`, `w`/`a`/`s`/`d`, and `extend`/`step`/`go`/`move <direction>` |
| Text    | `hint` (alias: `?`), `undo` (alias: `back`), `next` (alias: `continue`, after a win only)                                             |
| Pointer | Tap an endpoint to start its path, tap next to the tip to extend it, tap a path cell to cut back to it, tap the far endpoint to finish |
| Pointer | A secondary tap clears the path under it                                                                                               |

Rows and columns are numbered from 1, so `draw a 1,1 1,2 2,2` runs from the top-left corner. The view footer carries a `[Hint] [Undo] [Next] [Reset]` button row; the bracketed labels are accepted as commands too. Aliases and direction words are canonicalised to `draw`/`clear` before they are recorded, so the move history only ever holds canonical moves.

## Score, hints, undo, next

The live score is 10 points per filled cell, 150 per joined pair and 500 for solving, minus 50 per hint, floored at zero. `hint` shows the next step of the first unfinished colour as a copyable `draw` command (a path that has wandered off its route is restarted from its endpoint); it is charged once while showing and clears on the next move. `undo` drops the last recorded move and replays the rest — it works after a win too, and hints already paid for stay paid. After a win, `next` deals the next seed on a grid one size larger (up to 8x8) at the next level; `reset` restarts the same puzzle at the same level with a fresh score.

## Views and records

The text view shows endpoints as capital letters, path cells as small letters and empty cells as dots, with the live score, level, joined pairs, filled cells, moves and hints, any hint currently showing, and the `[Hint] [Undo] [Next] [Reset]` button row. Records carry the grid, each path, those counts, the score, hint count, level and whether the puzzle is won. They never carry the routes the deal was cut from, nor the current hint text.

## Snapshot

A snapshot encodes a JSON object (`version: 1`) holding `seed`, `size_pref` (`0` or `5`–`8`), and `history`, with `grid` and `won` as checks, plus `hints`, `hint_shown` and `level`. The last three are optional: a legacy snapshot without them restores with no hints taken, no hint showing and level 1. The hint text is never stored — it is a deterministic function of the replayed state, so `hint_shown` alone rebuilds it. `restore` re-deals and replays the moves, range-checks the arcade fields, and falls back to `init(0)` if the JSON is malformed, any move fails, or a check disagrees.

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
roc test apps/pair-paths/game/main.roc        # 29 expect checks in game/Game.roc
bash apps/pair-paths/program/build.sh         # builds program/pair-paths.wasm
bash apps/pair-paths/web/build.sh             # builds web/pair-paths-web.wasm
bash apps/pair-paths/stdio/build.sh           # builds stdio/pair-paths-stdio
node apps/pair-paths/test-web.mjs
```
