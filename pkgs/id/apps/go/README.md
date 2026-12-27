# Roc Go world

A Go world program for `id` on a 9x9 board, sharing the platform in
`../../examples/roc-world`, for two players or against the CPU playing O.
X (black) moves first. Players send a point as two digits, row then column
(`44` is the centre), or click it: a click-classified primary pointer
`release` on point (`x`, `y`) of the board (rows 0-8 of the view) plays it.
Commands are case-insensitive: `pass`; `hint`, which notes the best move for
the side to move (captures first, then liberties, contact and centre play,
avoiding landing in atari without capturing); `cpu`, which toggles the CPU
playing O — it replies inside the same update after a human move or pass,
moving at once if toggled on during O's turn, and passes when no move is
legal or the game reaches 140 plays; `resign`, which ends the game for the
other side; `next`, which starts a new game once this one is over, keeping
the CPU setting and the series score; `help`; and `reset`, which clears
everything including the series. The view keeps the nine board rows first
(for click mapping), then a status line with the move count, passes and side
to move or the winner, the live area score including komi, the series wins
and the CPU setting, a `[Pass] [Hint] [Cpu] [Resign] [Next] [Reset]` button
row, any note (a hint, the CPU's move, an error), and a `DANGER` line when
the side to move has a group in atari. A stone that takes the last liberty
of an opponent group captures it. A move that leaves its own group without
liberties (suicide), or that recreates the board from before the opponent's
last move (ko), is ignored, as are occupied points and anything that is not a
point. Two passes in a row end the game, scored by area: each side counts its
stones plus the empty regions only its stones border, and O adds a komi of 7.
An equal score is a draw. The winner of a finished game, by score or
resignation, takes one series win.

It is the starter library's Go witness for turn-taking over shared state
(#21553): a capture removes a whole connected group found by flood fill, and
the ko rule depends on the board before the last move, so every peer has to
keep the same history to agree on which moves are legal.

Records are published as JSON: `{"board": "...", "turn": "O", "passes": 0,
"plays": 3, "winner": "", "cpu": false, "wins_x": 0, "wins_o": 0}` with an
`app_result` block, so `id world records` and `id world mirror` show the
board and can replicate it peer-to-peer. A snapshot is the side to move
(`X`, `O`, or `-` once the game is over), the passes in a row, the board, the
board before the last move, then the move count and a `|cpu|wins_x|wins_o`
suffix (cpu as one digit); a resignation winner and a non-empty note ride
after that as `|winner` and `|winner|note`. Older snapshots without the
suffix still restore, with the CPU off and no series wins. One that play
could not leave (a group with no liberties, or a side to move after two
passes) restores a new game.

## Platforms, build, and test

`app.toml` declares `id = "go"` (`version = "0.1.0"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/go"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/go-web.wasm"`,
`purity = "pure"`, `permissions = []`, `wants` returns `"{}"`). `game/Game.roc` contains 47 `expect` tests and `stdio/main.roc` contains 6 `expect` tests (53 total).

```sh
# Unit tests (47 in game/Game.roc via game/main.roc; 6 in stdio/main.roc)
roc test game/main.roc
roc test stdio/main.roc

# roc-world module (program/go.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/go-web.wasm)
bash web/build.sh

# native roc-stdio binary (stdio/go-stdio)
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the
[`id roc game`](../../../../.github/workflows/id-roc-game.yml) workflow's
`board-games` job (scheduled daily at `17 7 * * *` UTC plus
`workflow_dispatch`, `timeout-minutes: 60`, running
`roc test` on [`program/main.roc`](program/main.roc) and
`bash` on [`program/build.sh`](program/build.sh); tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/go.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 3434  (plays the centre)
```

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
  (`Inspect.stdio_turns(Game.program, "go", summary, seat)`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "go"`, `name = "Go"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/go"`, `wasm_bundle = "web/go-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `game/Game.roc:142` (`wants = |_model| "{}"`).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/go/game/main.roc` (47 inline `expect` checks in `game/Game.roc`)
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/go/stdio/main.roc`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/go/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/go/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/go/stdio/build.sh`
