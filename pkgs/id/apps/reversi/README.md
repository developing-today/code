# Roc Reversi world

A two-player Reversi world program for `id`, sharing the platform in
`../../examples/roc-world`. The board is eight rows of eight, opening with two
X and two O pieces crossed in the centre, and X moves first. Players send a
cell as two digits, row then column (`23` is row 2, column 3), or click it: a
click-classified primary pointer `release` on cell (`x`, `y`) of the board
(rows 0-7 of the view) plays that cell. A move must close at least one line of
the opponent's pieces, which all flip; a cell that flips nothing is ignored.
A player with no legal move is passed over, and when neither side can move the
game ends and whoever holds more pieces wins, or it is a draw.

It is the starter library's Reversi witness for turn-taking over shared state
(#21553): one move can change pieces anywhere along eight lines, and the turn
is not simply the move count's parity, because a player with no move is
skipped. Every peer has to apply the same flip and pass rules to agree.

Records are published as JSON: `{"board": "...", "turn": "O", "plays": 8,
"winner": ""}` with an `app_result` block, so `id world records` and
`id world mirror` show the board and can replicate it peer-to-peer. A snapshot
is the side to move (`X`, `O`, or `-` once the game is over) followed by the
64-cell board. One that play could not leave (an empty centre cell, a side to
move with no legal move, or a finished game that still has moves) restores a
new game.

## Build and test

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
roc test main.roc
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/reversi.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 3233  (plays row 2, column 3)
```
