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

## Build and test

```sh
# Run the 17 inline `expect` tests in game/Game.roc
roc test game/main.roc

cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/tic-tac-toe.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 34  (plays cell 4)
```

## Manifest & Platforms (`app.toml`)

- **App ID / Version**: `tic-tac-toe` (`0.1.0`)
- **Web Interface**: `mode = "adapter"`, `route = "/tic-tac-toe"`, `wasm_bundle = "web/tic-tac-toe-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Adapters (`roc-web-wasm` and `roc-stdio`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`),
shared between `program/main.roc` (`roc-world` for `id` CLI/server),
`web/main.roc` (`../../examples/roc-web-wasm/` for direct browser execution, producing `web/tic-tac-toe-web.wasm`),
and `stdio/main.roc` (`../../examples/roc-stdio/` for line-oriented native stdio with zero ANSI ESC bytes; accepts `0`-`8`, `reset`, `state`/`board`, `records`, and `quit`/`exit`):

```sh
cd web
ROC=/path/to/roc ZIG=zig ./build.sh
# Or build and stage tic-tac-toe via the multi-app browser builder (omit `tic-tac-toe` to build all apps):
bash ../../examples/roc-web-wasm/build-apps.sh tic-tac-toe

# Native line-oriented stdio binary:
cd ../stdio
ROC=/path/to/roc bash ./build.sh
```
