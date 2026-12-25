# Compass Flip

Place one disc to surround a continuous line of rival discs between it and your own color. Diagonals count. A bracket can contain two or three rival colors. Every bracketed line flips at once. Only legal moves are selectable. If you have none, your turn passes automatically.

Play ends when no seat can move. Each disc scores one point. The highest total wins and a shared lead draws. Easy chooses a legal move using the seed and turn. Normal maximizes immediate flips, while Hard prizes corners and edges and avoids giving away free corners.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. Enter `reset` to start over with the original seed.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Platforms and build

Declared in `app.toml` (`id = "compass-flip"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/compass-flip"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/compass-flip-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `{"v":1,"subscribe":[],"requests":[]}` from `wants`)
- **Tests:** 8 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane SF: `[<] [>] [Play] [Hint] [Auto] [Undo]` button row (left/right/enter/space aliases), hint points at the Hard-rated move, undo replays all but the last turn, `[Next]` after a match deals seed+1 keeping humans/level, reset keeps humans/level, selected-move flip count shown.
