# Roc Connect Four world

A Connect Four world program for `id`, sharing the platform in
`../../examples/roc-world`. The board is six rows of seven columns. Players
send a column digit (`0`-`6`, also `col N` / `drop N`) or click a column: a
click-classified primary pointer `release` anywhere in column `x` of the
board (rows 0-5 of the view) drops a piece there. The piece falls to the
lowest empty row, four in a row across, down, or along either diagonal wins
the round, and a full board with no line is a draw. The ply parity decides
whether the piece is X or O, so `update` is a pure function of the event and
the journal replays it exactly.

It is the starter library's Connect Four witness for turn-taking over shared
state (#21553): unlike tic-tac-toe, a move names a column and the board
decides the row, so every peer must apply the same gravity rule to agree.

## Play

The view shows the board, a status line (`plays=`, `next=`/`winner=`/`draw`,
`score=`, `round=`, match tally, hint/undo usage, and `danger=` when the
opponent of the side to move has an immediate winning column), `GOAL:` and
`DANGER:` lines, a `Notice:` line explaining the last input, and the declared
button rows:

```
Buttons: [0] [1] [2] [3] [4] [5] [6] [hint] [undo]
Buttons: [ai easy] [ai medium] [ai hard] [ai off] [ai-move] [help] [reset] [next]
```

Every label works exactly as typed, bare or bracketed and in any case
(`hint`, `[hint]`, `HINT`), from the button deck, the text box, or the
terminal; `help` lists the commands. Nothing fails silently: a full or
off-board column, a move after the round ends, an unknown command or AI
level, and every other refusal leaves the board unchanged and explains
itself in the notice.

- **Opponent:** two-player by default (`ai off`). On a fresh board,
  `ai easy|medium|hard` makes O a deterministic alpha-beta AI that replies
  after each X drop; `ai-move` moves for it on its own turn. The level locks
  once play starts, so a round cannot be relabelled after the fact.
- **Match:** rounds are tallied and the first side to 3 round wins takes the
  match. A result banks exactly once when the round ends. After a win or
  draw, `next` starts the next round with a rolled seed, escalating the AI a
  level after an X win and easing it after an AI win. `reset` abandons the
  current round but preserves the setup (AI level, seed, round, tally).
- **Score:** deterministic, from the board and the level the round was
  played at — a level bonus plus a speed bonus for a win, 50 for a draw, and
  a small threat-based provisional score while play is in progress. `hint`
  and `undo` are each capped at 3 per round, cost 25 score apiece, and mark
  the round adjusted (leaderboard-ineligible); re-asking for the hint already
  on screen is free.

Records are published as JSON (`records : Model -> Str` at [`game/Game.roc`](game/Game.roc) `L1057-1104`), so `id world records` and `id world mirror` show the game and can replicate it peer-to-peer:

| Group                      | Exact JSON Keys & Types (`game/Game.roc:1057-1104`)                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Core board & match state   | `board` (string), `plays` (number), `winner` (string), `moves` (number[]), `win_line` (number[]), `ai` (string), `hint_col` (number), `score` (number), `danger` (boolean, `danger_col <= 6`), `grade` (string), `debt` (number), `forfeits` (number), `adjusted` (boolean), `notice` (string), `hints_used` (number), `undos_used` (number), `round` (number), `x_wins` (number), `o_wins` (number), `draws` (number), `banked` (boolean) |
| Run & persistence metadata | `run_schema` (`"id.run/v1"`), `seed` (number), `persistence_hint` (`"auto_saved"`), `autosave_milestone` (boolean, `winner != "" or plays >= 42`), `state_hash` (string), `graph_proposal` (string)                                                                                                                                                                                                                                        |
| `app_result` object        | `app_id` (`"connect-four"`), `result_kind` (`"match"`), `players` (`["X", "O"]` or `["X", "AI-<level>"]`), `outcome` (string), `leaderboard_eligible` (boolean), `summary` (string)                                                                                                                                                                                                                                                        |

Snapshots (`snapshot` at `game/Game.roc:1120-1150`, `restore` at `game/Game.roc:1152-1161`) emit v2 JSON (`v = 2`) with 14 base keys (`v`, `board`, `moves`, `ai`, `seed`, `adjusted`, `notice`, `hints_used`, `undos_used`, `round`, `x_wins`, `o_wins`, `draws`, `banked`), conditional additive keys (`debt`, `forfeits`, `hint_col`) omitted at defaults, and a non-pristine FNV-1a 64-bit tamper-evident `chk` (`snapshot_checksum` at `game/Game.roc:1111-1118`). `restore` enforces a 2048-byte UTF-8 cap (`Str.count_utf8_bytes(raw) > 2048 => init(0)`), falls back to `restore_legacy_board` (`L1163+`) on non-JSON 42-character boards, and resets unreachable states (a floating piece, invalid X/O parity, or a move log that does not replay to the board) to a fresh game.

## Platforms, build, and test

Declared in `app.toml` (`id = "connect-four"`, `name = "Connect Four"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/connect-four"` (`wasm_bundle = "web/connect-four-web.wasm"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, capabilities & tests:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `game/Game.roc:987-988` (`103` inline `expect` tests; plus `7` inline `expect` tests in `stdio/main.roc`, `110` total)

From the repository root, through Fleet:

```sh
# Unit tests and type/manifest checks (game/Game.roc via game/main.roc, and stdio/main.roc)
nix develop ./pkgs/id --command roc test pkgs/id/apps/connect-four/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/connect-four/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/connect-four/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/connect-four/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/connect-four/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app connect-four

# roc-world module (program/connect-four.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/connect-four/program/build.sh

# roc-web-wasm bundle (web/connect-four-web.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/connect-four/web/build.sh

# native roc-stdio binary (stdio/connect-four-stdio)
nix develop ./pkgs/id --command bash pkgs/id/apps/connect-four/stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the
[`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) workflow's
`board-games` job (`17 7 * * *` UTC and `workflow_dispatch`,
`timeout-minutes: 60`), running `roc test` on [`program/main.roc`](program/main.roc)
and `bash` on [`program/build.sh`](program/build.sh) (see
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/connect-four.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 33  (drops in column 3)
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
  (local `{ init, update, view }` adapter at `stdio/main.roc:19` wrapping `Game.program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:987-988` returns `wants = |_model| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`, `purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:72-82`, 103 inline `expect` checks).

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `5e8aba6169de`:

- **Identity & routing:** `id = "connect-four"`, `name = "Connect Four"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/connect-four"`, `wasm_bundle = "web/connect-four-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`game/Game.roc:987-988`) with zero host capability requests, `103` inline `expect` assertions in `game/Game.roc:1501-1894`, and `7` inline `expect` assertions in `stdio/main.roc:88-119` (`110` total); `program/main.roc:13`, `web/main.roc:13`, and `stdio/main.roc:19` bind `Game.program` with zero code-level manifest drift.
