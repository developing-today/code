# Killer Sudoku

A deterministic single-player number-placement puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26165).

Fill the 9×9 grid so every row, column and 3×3 box holds the digits 1 to 9
once each, and the digits in each dashed cage add up to the cage's total
without repeating. The game is won when every cell is filled, nothing
repeats and every cage adds up.

## Deals

The seed builds a full solution from a base pattern by relabelling the
digits and shuffling bands, stacks, rows within bands and columns within
stacks, with an optional transpose. The grid is then cut into cages: cells
are visited in a seeded order, and each unassigned cell starts a cage of a
seeded size from 2 to 4 that grows one seeded neighbour at a time, never
taking a digit it already holds (a cage boxed in by other cages stays
smaller, down to a single cell). Given digits are then removed in a seeded
order, and a digit stays removed only while a solver that knows the cages
still finds exactly one solution. Easy keeps 24 given digits, medium 12 and
hard as few as 6 (more when no further digit can go without a second
solution). The same seed
and level always give the same deal; `init(seed)` picks the level from the
seed so every level is reachable.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                        |
| ----------- | --------------------------------------------------------------------------------------------- |
| stdio, text | `place <row> <col> <1-9>`, `note <row> <col> <1-9>` toggles a candidate, `clear <row> <col>`  |
| stdio, text | `select <row> <col>`, then `1`-`9` places, `0` or `.` clears and `n<1-9>` toggles a candidate |
| stdio, text | `reset` repeats the deal; `new <seed> [easy\|medium\|hard]` deals again (defaults to `easy`)  |
| stdio, text | `hint` fills the selected (or first unfinished) cell for 30 score; `undo` takes back the last move; `next` after a win deals the next seed at the same level |
| web, world  | The view's `[Hint] [Undo] [Next] [Reset]` button row sends those same text commands. |
| web, world  | Tap a cell (primary) to select it, secondary click clears it; type digits as above.           |

The text view draws the digits beside a cage map, where each cage has a
letter, and lists each cage's total. Selecting a cell shows its cage's total,
the digits placed in it so far and what is still to go.

`clear` removes a digit, or the candidates when the cell has no digit. A
placement that repeats a digit in the same row, column, box or cage, or
takes its cage past its total (or fills the cage to a different total),
counts as a mistake and is marked `!` until changed, with a conflict line
naming the clashing cells. Illegal moves (a given cell, out of
range, malformed, no change, or any move after the win) leave the state
unchanged.

Score is live in the view and records: 10 per placed digit that clashes
with nothing, 25 per completed cage the player touched, and a win bonus of
200 per level, less 15 per mistake and 30 per hint, never below zero. It is
worked out from the board, so it never reveals whether a quiet digit is
right. Undoing a hint does not refund its cost.

## Platform contract, state, and records

`app.toml` registers `killer-sudoku` on `/killer-sudoku` (`mode = "adapter"`)
for `roc-world`, `roc-web-wasm` (`wasm_bundle = "web/killer-sudoku-web.wasm"`),
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` with `default_surface = "text"`, `line_mode = true`,
`purity = "pure"`, and `permissions = []`. `wants` returns `"{}"`.

`snapshot` emits JSON `{"version":1,"seed":...,"level":...,"givens":[...],"history":[...],"cells":[...],"mistakes":...,"hints":...,"won":...}` (hint moves replay from `history` as `hint <row> <col> <digit>`; `hints` is optional on restore, so snapshots written before hints existed still restore)
(with `givens` and `cells` as 9-row strings of digits and `.`). `restore`
rebuilds the seed's solution and cages, checks that the saved givens are digits
of it and at least the level's count, and replays the history; it restores a
fresh seed-zero game (`init(0)`) if any of that fails or a check field
disagrees.

`records` emits JSON with `app_id`, `seed`, `level`, `givens`, `cage_of`,
`cage_sums`, `cells`, `notes`, `selected`, `conflicts`, `mistakes`, `hints`,
`score`, `moves`,
`won`, and `app_result` (`app_id: "killer-sudoku"`, `result_kind: "completion"`,
`players: ["player"]`, `outcome: "won" | "in_progress"`, `summary`). The
solution is never included.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/killer-sudoku/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/killer-sudoku/stdio/build.sh
node pkgs/id/apps/killer-sudoku/test-web.mjs
```

All game rules live in `game/Game.roc` (which includes 27 inline `expect`
tests); the three entrypoints only expose it. The build scripts emit
`program/killer-sudoku.wasm`, `web/killer-sudoku-web.wasm`, and
`stdio/killer-sudoku-stdio`.
