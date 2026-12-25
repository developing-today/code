# Roc Go world

A Go world program (two-player, or solo against the CPU) for `id` on a 9x9 board, sharing the platform in
`../../examples/roc-world`. X (black) moves first. Players send a point as two
digits, row then column (`44` is the centre), or click it: a click-classified
primary pointer `release` on point (`x`, `y`) of the board (rows 0-8 of the
view) plays it. They can also send `pass`, `solo`/`cpu` to toggle a CPU opponent playing O (it captures, defends groups in atari, presses weak groups and passes when ahead), `hint` for the strongest point for the side to move, and `next` for a fresh board after a finished game. The view always shows the live area score and capture tally. A stone that takes the last liberty
of an opponent group captures it. A move that leaves its own group without
liberties (suicide), or that recreates the board from before the opponent's
last move (ko), is ignored, as are occupied points and anything that is not a
point. Two passes in a row end the game, scored by area: each side counts its
stones plus the empty regions only its stones border, and O adds a komi of 7.
An equal score is a draw.

It is the starter library's Go witness for turn-taking over shared state
(#21553): a capture removes a whole connected group found by flood fill, and
the ko rule depends on the board before the last move, so every peer has to
keep the same history to agree on which moves are legal.

Records are published as JSON: `{"board": "...", "turn": "O", "passes": 0,
"plays": 3, "winner": ""}` with an `app_result` block, so `id world records`
and `id world mirror` show the board and can replicate it peer-to-peer. A
snapshot is the side to move (`X`, `O`, or `-` once the game is over), the
passes in a row, the board, the board before the last move, then the move
count. One that play could not leave (a group with no liberties, or a side to
move after two passes) restores a new game.

## Platforms, build, and test

`app.toml` declares `id = "go"` (`version = "0.1.0"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/go"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/go-web.wasm"`,
`purity = "pure"`, `permissions = []`, `wants` returns `"{}"`). `game/Game.roc` contains 44 `expect` tests and `stdio/main.roc` contains 6 `expect` tests (50 total).

```sh
# Unit tests (44 in game/Game.roc via game/main.roc; 6 in stdio/main.roc)
roc test game/main.roc
roc test stdio/main.roc

# roc-world module (program/go.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/go-web.wasm)
bash web/build.sh

# native roc-stdio binary (stdio/go-stdio)
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/go.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 3434  (plays the centre)
```
