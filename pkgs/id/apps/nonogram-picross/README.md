# Nonogram Picross

A deterministic single-player picture-logic puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26126).

Each row and column has a clue: the lengths of its runs of filled cells, in
order. Fill the grid so every line matches its clue; the filled cells draw
a hidden picture. The game is won when the filled cells equal the picture.
Marking a cell empty is optional and only helps you keep track.

## Deals

The seed picks a picture from the bank (5×5, 10×10 and 15×15) and one of
its eight rotations and reflections. At deal time a line solver must settle
every cell from the clues alone, which proves the clues have exactly one
solution; a picture that fails the check is skipped. The same seed and size
always give the same deal. `init(seed)` deals from every size.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                           |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `fill <row> <col>`, `mark <row> <col>`, `clear <row> <col>`                                                                      |
| stdio, text | `row <row> <pattern>`: set a whole row, `#` filled, `x` marked, `.` unknown                                                      |
| stdio, text | `reset` repeats the deal; `new <seed> [5\|10\|15]` deals again                                                                   |
| stdio, text | `undo` takes back a move; `hint` fills one picture cell (costs score); `next` after a win deals the next size up              |
| web, world  | Button row under the grid: `[Undo] [Hint] [Next] [Reset] [New 5] [New 10] [New 15]` by tap/click                                |
| web, world  | Tap a cell (primary) to fill or clear it; secondary click marks or clears it. Pointer `x` is the column and `y` the row, from 0. |

The view prints the column clues above the grid and the row clues to its
left, with `ok` beside every line whose filled cells already match its clue.
Live arcade score: +10 per correct fill, +25 per finished line, −15 per
wrong fill, −30 per hint, plus a size bonus on the win; mistakes and
finished lines are shown in the status line.
Illegal moves (out of range, malformed, a cell already in that state, or
any move after the win) leave the state unchanged.

## State

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`size_pref` (`0`, `5`, `10`, or `15`), `history`, `cells`, and `won`.
`restore` validates `version == 1`, numeric `seed`, and a valid `size_pref`,
re-deals and replays `history`, and checks that both `cells` and `won` match
the replayed state; otherwise it restores `init(0)`.

`records` emits JSON containing `app_id` (`"nonogram-picross"`), `seed`,
`size`, `row_clues`, `col_clues`, `cells`, `moves`, `won`, `picture` (empty
string `""` until won, then the picture's name), and `app_result` (`app_id`,
`result_kind: "completion"`, `players: ["player"]`, `outcome: "won" |
"in_progress"`, `summary: "<size>x<size> in <moves> moves"`).

## Manifest and capabilities

In `app.toml`, `nonogram-picross` (`version = "0.1.0"`, `[program] kind =
"roc-world"`, `source = "program/"`) declares `[interfaces.web]` `mode =
"adapter"`, `route = "/nonogram-picross"`, `supported = ["roc-world",
"roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini",
"roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/nonogram-picross-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `wants` returns `"{}"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 36 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nonogram-picross/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/stdio/build.sh
node pkgs/id/apps/nonogram-picross/test-web.mjs
```

The build scripts emit `program/nonogram-picross.wasm`,
`web/nonogram-picross-web.wasm`, and `stdio/nonogram-picross-stdio`. All
game rules live in `game/Game.roc`; the three entrypoints only expose it.
