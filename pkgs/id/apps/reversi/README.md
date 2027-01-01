# Roc Reversi world

A two-player (or solo vs CPU) Reversi world program for `id`, sharing the
platform in `../../examples/roc-world`. The board is eight rows of eight,
opening with two X and two O pieces crossed in the centre, and X moves first.
Players send a cell as two digits, row then column (`23` is row 2, column 3),
or click it: a click-classified primary pointer `release` on cell (`x`, `y`) of
the board (rows 0-7 of the view) plays that cell. A move must close at least
one line of the opponent's pieces, which all flip; a cell that flips nothing is
ignored. A player with no legal move is passed over, and when neither side can
move the game ends and whoever holds more pieces wins, or it is a draw.

It is the starter library's Reversi witness for turn-taking over shared state
(#21553): one move can change pieces anywhere along eight lines, and the turn
is not simply the move count's parity, because a player with no move is
skipped. Every peer has to apply the same flip and pass rules to agree.

## Controls & CPU Mode

Legal moves render as `*` on the board, and the view displays a `hint=<rc>`
suggestion (the `hint` command is a no-op). Commands accepted by `update`
(`game/Game.roc`):

- `<row><col>` (two digits `00`–`77`) or pointer click on rows 0–7: play cell.
- `solo` / `cpu`: enable CPU mode (`O` played by CPU; if it is already `O`'s
  turn, CPU replies immediately). Round 1 uses a greedy corner/mobility
  heuristic (`best_move`); round 2+ uses minimax search (`search_value`) at
  depth `min(round, 3)`.
- `versus` / `2p`: switch back to two-player hotseat mode.
- `next`: after a game finishes, start a fresh board keeping mode and win
  totals while advancing `round`.
- `reset` / `RESET`: restart the board keeping mode and win totals (also
  advances `round` if the game has already finished).

## Records, Wants & Snapshots

`wants` (`game/Game.roc:214-215`) returns `"{}"` (no host capabilities requested,
matching `purity = "pure"` and `permissions = []` in `app.toml`; see
[WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).

Records are published as JSON with keys `choices` (array of legal cell indices
for touch hosts), `board`, `turn`, `plays`, `winner`, `cpu`, `round`, `score`
(`X` piece count), and an `app_result` block (`app_id: "reversi"`,
`result_kind: "match"`, `players: ["X", "O"]`, `outcome`, `summary`), so
`id world records` and `id world mirror` show the board and can replicate it
peer-to-peer.

`snapshot` emits a 69-character string: the side to move (`X`, `O`, or `-` once
the game is over), the 64-cell board, `c`/`h` for CPU vs two-player mode, and
three single-digit fields (`round % 10`, `wins_x % 10`, `wins_o % 10`).
`restore` accepts 69-character snapshots (with `round` digit `1`–`9` and
`wins_x`/`wins_o` digits `0`–`9`), as well as backward-compatible 66-character
(`turn` + board + `c`/`h`) and legacy 65-character (`turn` + board) snapshots.
Any snapshot that play could not leave (unknown cells, an empty centre cell, a
side to move with no legal move, a finished game that still has moves, or an
invalid suffix) restores a new game (`init(0)`).

## Platforms, build, and test

`app.toml` declares `id = "reversi"`, `name = "Reversi"`, `version = "0.1.0"`,
`primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]`
`kind = "roc-world"` / `source = "program/"`, `[interfaces.web]`
`mode = "adapter"` / `route = "/reversi"`, and
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/reversi-web.wasm"`, `purity = "pure"`, `permissions = []`;
`game/Game.roc:214-215` emits `wants = |_model| "{}"`). See
[ABI.md](../../examples/roc-world/ABI.md) and
[WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) for the host ABI and
capability-request contracts. `stdio/main.roc` wraps `Game.program` via
`Inspect.stdio_turns(Game.program, "reversi", summary, seat)` (`READY`/`OK`/`ERR:`/`RESET`/`BYE`
line protocol with `records`/`state`, `reset`, and `quit`), and `web/build.sh` enforces
a zero-argument guard (`exit 2`) and `wasm_size_budget`. `game/Game.roc` contains 47 `expect` tests and
`stdio/main.roc` contains 6 `expect` tests (53 total). Run from the repository root using the pinned `pkgs/id` Nix development shell:

```sh
# Unit tests (47 expects in game/Game.roc + 6 expects in stdio/main.roc)
nix develop ./pkgs/id --command roc test pkgs/id/apps/reversi/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/reversi/stdio/main.roc

# roc-world module (program/reversi.wasm)
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reversi && bash program/build.sh'

# roc-web-wasm bundle (web/reversi-web.wasm)
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reversi && bash web/build.sh'

# native roc-stdio binary (stdio/reversi-stdio)
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/reversi && bash stdio/build.sh'
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/reversi.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 3233  (plays row 2, column 3)
```

## Host ABI & Platform Contracts

`reversi` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/reversi"`, `wasm_bundle = "web/reversi-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for wasm32 host execution (`program/reversi.wasm`) and text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/reversi`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio_turns(Game.program, "reversi", summary, seat)` via `id-midway-kit`): Bridges the shared `Game.program` contract to the native `x64musl` line-mode stdio CLI (`stdio/reversi-stdio`).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:214-215`)**: `wants = |_model| "{}"` emits an empty capability request object on every state, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T21:19:26Z` (`origin/main` `92e7948af908`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                     | Verified source / contract alignment                                                                                                                                                                                                           |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "reversi"`, `name = "Reversi"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`                                                                                          | Matches `records` `app_id = "reversi"` (`game/Game.roc:263`) and directory `pkgs/id/apps/reversi/`.                                                                                                                                            |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                     | [`program/main.roc`](program/main.roc) (`L13`) binds `Game.program` (`game/Game.roc:41`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/reversi.wasm`.             |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/reversi"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L13`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/reversi-web.wasm`.                                            |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/reversi-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) binds `Inspect.stdio_turns(Game.program, ...)` via `id-midway-kit`; standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/reversi-stdio`. `game/Game.roc` has 47 inline `expect` checks (`L515-638`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                           | `wants = \|_model\| "{}"` (`game/Game.roc:214-215`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                   |
