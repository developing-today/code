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
- **Tests:** 13 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane SF: `[<] [>] [Play] [Hint] [Auto] [Undo]` button row (left/right/enter/space aliases), hint points at the Hard-rated move, undo replays all but the last turn, `[Next]` after a match deals seed+1 keeping humans/level, reset keeps humans/level, selected-move flip count shown.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

Lane XF: declared verbatim button row in every state (e.g. `Buttons: [humans] [level] [left] [right] [play] [hint] [auto] [reset] [help]` at setup, `[cpu] ...` on computer turns, `[next] [undo] [reset] [help]` after a match) — the default-controls deck, text box and Quake terminal (`~`) all send the same commands, and capitalised/bracketed forms (`[Play]`, `PLAY`) canonicalise to them instead of dying silently. Rejected input (unknown command, wrong-state command, locked setup, illegal cell, empty undo) answers with a notice line; only the host `tick` heartbeat is silent. Cells play directly by coordinate (`c3`). The view always shows `GOAL stage N: A wins by M+` with grade pace and a `DANGER:` line (rival corner threat, rival lead, endgame), plus the selected cell and its flip count. Assists are priced into the S/A/B/C/D/F grade: 3 hints per match (spent only when the cursor actually moves), undo/auto/reset charged per use, and reset keeps the counters so it cannot wash a grade. `next` after a match escalates the stage and target margin when A won (banking the win) and retries the same stage after a loss/draw; Enter advances in every state. Snapshots are now `F2` (notice, assist counters, stage/wins in the header); legacy `F1` snapshots still restore with fresh counters.
