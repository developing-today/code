# Roc tic-tac-toe world

A two-player tic-tac-toe world program for `id`, sharing the platform in
`../../examples/roc-world`. Players send a cell digit (`0`-`8`) or click a cell:
a click-classified primary pointer `release` on column `x` of the board's row
(row 0 of the view) plays cell `x`, so an Android tap on the board is a move
(#18751). The ply parity decides
whether the move is X or O, so `update` is a pure function of the event and
the journal replays it exactly. Occupied cells, off-board cells, non-digits,
and moves after a win are ignored.

Records are published as JSON: `{"board": "XXXOO----", "plays": 5,
"winner": "X"}`, so `id world records` and `id world mirror` show the board
and can replicate it peer-to-peer.

## Build

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/tic-tac-toe.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 34  (plays cell 4)
```

## Standalone browser WASM (`roc-web-wasm`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`),
shared between `program/main.roc` (`roc-world` for `id` CLI/server) and
`web/main.roc` (`../../examples/roc-web-wasm/` for direct browser execution):

```sh
cd web
ROC=/path/to/roc ZIG=zig ./build.sh
# Or build and stage all four browser games together:
bash ../../examples/roc-web-wasm/build-apps.sh
```

