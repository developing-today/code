# Roc Mancala world

Mancala against a CPU rival playing O (press `v` before the first move for two-player hotseat; reset after a finished game starts the next round and the CPU minimax deepens 3/5/6 plies) — a Roc world program for `id`, played by the Kalah rules and
sharing the platform in `../../examples/roc-world`. Each side has six pits of
four seeds and a store; X's row runs along the bottom and O's along the top.
The mover sends one of their pits as a digit `1`-`6`, counted in sowing order,
or clicks it: a click-classified primary pointer `release` on a pit of their
own row (row 2 of the view for X, row 0 for O, three cells per pit) plays it.
The seeds are sown one per pit counter-clockwise, skipping the opponent's
store. A last seed in the mover's own store earns another turn, and a last seed
in one of the mover's empty pits captures it and the pit opposite, if that pit
holds seeds. When either row runs out, both sides bank what is left on their
own row and the bigger store wins, or it is a draw. Empty pits, the other
side's pits and moves after the game ends are ignored.

It is the starter library's Mancala witness for turn-taking over shared state
(#21553): seeds travel around the whole board from one move, and a move that
ends in the mover's store keeps the turn, so every peer has to apply the same
sowing, capture and extra-turn rules to agree.

Records are published as JSON: `{"pits": [4, ...], "turn": "O", "plays": 3,
"winner": ""}` with an `app_result` block, so `id world records` and
`id world mirror` show the board and can replicate it peer-to-peer. A snapshot
is the side to move (`X`, `O`, or `-` once the game is over), the fourteen
counts as two digits each, then the move count. One that play could not leave
(seeds other than 48, a side to move when a row is empty, or a finished game
with seeds still in the pits) restores a new game.

## Platforms, build, and test

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/mancala-web.wasm"`,
`route = "/mancala"`, `purity = "pure"`, `permissions = []`). `game/Game.roc` contains 49 `expect` tests and `stdio/main.roc` contains 7 `expect` tests (56 total).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/mancala.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/mancala-web.wasm)
bash web/build.sh

# native roc-stdio binary (stdio/mancala-stdio)
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/mancala.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 33  (sows the mover's third pit)
```
