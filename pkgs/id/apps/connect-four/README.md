# Roc Connect Four world

A two-player Connect Four world program for `id`, sharing the platform in
`../../examples/roc-world`. The board is six rows of seven columns. Players
send a column digit (`0`-`6`) or click a column: a click-classified primary
pointer `release` anywhere in column `x` of the board (rows 0-5 of the view)
drops a piece there. The piece falls to the lowest empty row, four in a row
across, down, or along either diagonal wins, and a full board with no line is
a draw. The ply parity decides whether the piece is X or O, so `update` is a
pure function of the event and the journal replays it exactly. Full columns,
off-board clicks, non-digits, and moves after a win are ignored.

It is the starter library's Connect Four witness for turn-taking over shared
state (#21553): unlike tic-tac-toe, a move names a column and the board decides
the row, so every peer must apply the same gravity rule to agree.

Records are published as JSON: `{"board": "...", "plays": 7, "winner": "X"}`
with an `app_result` block, so `id world records` and `id world mirror` show
the board and can replicate it peer-to-peer. A snapshot is the 42-character
board; one that play could not reach (a floating piece, or the wrong count of
X and O) restores a new game.

## Platforms, build, and test

`app.toml` registers `connect-four` (`primary_genre = "board"`,
`genres = ["board", "strategy"]`) on `/connect-four` (`mode = "adapter"`) and
declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/connect-four-web.wasm"`,
`purity = "pure"`, `permissions = []`). `game/Game.roc` contains 40 `expect` tests and `stdio/main.roc` contains 7 `expect` tests (47 total).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/connect-four.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/connect-four-web.wasm)
bash web/build.sh

# native roc-stdio binary (stdio/connect-four-stdio)
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/connect-four.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 33  (drops in column 3)
```
