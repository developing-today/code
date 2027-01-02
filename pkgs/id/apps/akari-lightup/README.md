# Akari Light Up

A deterministic 7 by 7 Akari (Light Up) puzzle for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh` (matching [`app.toml`](app.toml)). Place bulbs on white cells so
that every white cell is lit, no bulb shines on another bulb, and every
numbered wall touches exactly that many bulbs. A bulb lights its own cell and
every cell along its row and column until a wall. Solving must land within a
move budget: par is the answer's bulb count plus four, and the budget adds
slack that shrinks as the level rises (18 moves at level 1, down to 6 from
level 7). Running past the budget loses the attempt.

## Controls

Inputs are case-insensitive and capped at 200 UTF-8 bytes (longer inputs get a
notice). Coordinates use row letters `A`–`G` and column digits `1`–`7`:

- `bulb b3` puts a bulb in row B, column 3, `mark b3` marks it as no bulb, and
  `clear b3` empties it. `b3` alone (or `toggle b3`) toggles a bulb; a JSON
  primary pointer release click event
  (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":...,"y":...}`)
  on a cell in the text view (`x >= 4`, `y >= 1`) also toggles a bulb.
- A cursor starts on the first white cell and is shown in the status line.
  The `[<] [^] [v] [>]` buttons, direction words (`left`/`right`/`up`/`down`),
  and WASD move it, wrapping around the edges; `go b3` jumps it to a cell.
  `bulb`, `mark`/`x`, and `clear` alone act on the cursor cell, as do
  `toggle`/`place`/`space`/`enter`.
- `hint` names the first cell that disagrees with the unique answer and says
  why (dark cells it would light, a hungry or overfilled wall, glare), for
  50 score **and one move** — never free, even at score 0, and a hint can
  spend the last move and lose. At most **3 distinct hinted cells per
  puzzle**; asking again about the same cell is free, and `reset` does not
  refund hint debt (same puzzle), so hints cannot be farmed through resets.
  `hint B3` is junk (`ERROR:`), not a targeted oracle.
- `undo` (or `u`) takes back the last change and refunds its move; it also
  reopens a solved puzzle and recovers an out-of-moves attempt.
- `next`/`new` (or `skip`/`continue`/`deal`): after a win, a fresh puzzle one
  level harder (cap 9); after running out of moves, the same puzzle retried
  one level easier (floor 1); mid-game, a skip to a fresh puzzle at the same
  level costing 100 score and a grade penalty (recorded as `skip`).
- `reset` (or `restart`) restarts the _current_ puzzle at the _current_
  level, clearing marks and moves — but not hint debt, and each reset counts
  against the win grade.
- `help`/`rules` and `status`/`score`/`goal`/`par` explain the goal and the
  current position.

Every rejected press answers loudly instead of silence — junk input, a wall
cell, an already-set mark, an empty undo, and an exhausted hint limit get an
`ERROR:` notice with zero mark/move change; a change attempted after
solving/running out of moves is refused too. Only empty input and non-click
pointer traffic stay silent. The view carries a goal line (white cells, par,
budget, moves left) and a status line that reads `on track`, `DANGER` with
reasons (glare, overfilled or starved walls, stranded dark cells, a nearly
spent budget), `SOLVED`, or `OUT OF MOVES`. The verbatim, state-aware
`Buttons:` row matches typed commands exactly: while solving
`Buttons: [<] [^] [v] [>] [Bulb] [Mark] [Clear] [Hint] [Undo] [Next] [Reset]`
(arrows move the cursor, Bulb/Mark/Clear act on it), once solved
`Buttons: [Next] [Reset] [Undo]`, once out of moves
`Buttons: [Undo] [Next] [Reset]`.

Winning earns an **S–F grade**: spare moves past the answer's bulb count,
plus two per hint, one per reset of the puzzle, and two per skipped puzzle
(S ≤ 1, A ≤ 4, B ≤ 8, C ≤ 12, D ≤ 16, else F). S is reachable by placing
only the bulbs with at most one spare move and no hints, resets, or skips.

The board shows walls as their numbers, bulbs as `@` (or `!` when a bulb
shines on another), lit cells as `+`, no-bulb marks as `x` and dark cells as
`.`. Walls cannot be marked. Once solved or out of moves, further changes
are refused with a notice until Undo, Next, or Reset.

## Generation

Each puzzle number seeds a xorshift generator. Every cell in the top half is a
wall with a one in four chance, mirrored through the centre. The white cells
are then visited in a shuffled order and each one that is still dark gets a
bulb, and every wall is numbered with its count of neighbouring bulbs. A small
solver counts the answers to that puzzle; when there is more than one, the
next number in the seed's chain is tried, so every dealt puzzle has exactly
one answer (after forty tries the last puzzle is kept). The puzzle number shown
is the one that was kept.

## State, records, and snapshots

`records()` emits JSON containing `app_id`, `seed`, `puzzle`, `walls`, `cells`,
`lit`, `white`, `glare`, `walls_right`, `moves`, `level`, `par`, `budget`,
`moves_left`, `cursor`, `hints_used`, `hints_left`, `skips`, `resets`, `grade`, `score`, `won`, `lost`, `message`,
`board`, `hash`, `history_length`, and `app_result` (`app_id`,
`result_kind: "puzzle"`, `players: ["player"]`,
`outcome: "won" | "lost" | "in_progress"`, `summary`). The answer never
appears in `records()` or `view()`.

`snapshot()` emits JSON `{"version":1,"seed":<u64>,"history":[...],"hash":"<u64>"}`
holding the seed, every state-changing canonical command (cursor moves and
rejection notices included, each spelled so it replays to the same state),
and the state digest. The hash formula is unchanged from earlier versions, so
legacy snapshots — including bare `hint` history entries — still verify;
level, cursor, and lost are re-derived by replay. `restore()` requires
`version == 1`, replays `history` (rejecting any no-op or divergent replay),
verifies `hash`, and falls back to `init(0)` on any failure.

## Platforms and manifest

Declared in `app.toml` (`id = "akari-lightup"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/akari-lightup"`; 28 inline `expect` checks in `game/Game.roc`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/akari-lightup-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                                           |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `akari-lightup` / `Akari Light Up` / `0.1.0`                                                                          | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L866`, `L894`; `28` col-0 `expect` checks `L1192–1432`)                               |
| `app.primary_genre` / `genres`            | `puzzle` / `["puzzle", "logic"]`                                                                                      | Matches puzzle catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                                               |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L15`) exposes `Game.program` (`game/Game.roc:71-81`)                                                            |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/akari-lightup"`                                                                        | [`web/main.roc`](web/main.roc) (`L8`) exposes `Game.program`; builds `web/akari-lightup-web.wasm`                                                        |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L8`) exposes `Game.stdio_program` (`game/Game.roc:82-87`); standalone build scripts in `program/`, `web/`, `stdio/` |
| `platforms.default_surface` / `line_mode` | `text` / `true`                                                                                                       | Text-first line-oriented command interface in `game/Game.roc`                                                                                            |
| `platforms.purity` / `permissions`        | `pure` / `[]` (`app.toml:22-23`)                                                                                      | Matches `wants = \|_model\| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` in [`game/Game.roc`](game/Game.roc) (`L798-799`)                               |

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/akari-lightup/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/akari-lightup/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/akari-lightup/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/akari-lightup/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/akari-lightup/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/akari-lightup/stdio/main.roc
python3 pkgs/id/scripts/roc_app_census.py --check --app akari-lightup
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/program/build.sh
node pkgs/id/apps/akari-lightup/test-web.mjs
```

[`game/Game.roc`](game/Game.roc) carries 28 col-0 inline `expect` assertions (with 0 in `game/main.roc` and the three platform entrypoints). [`test-web.mjs`](test-web.mjs) is a lockstep JavaScript port of `game/Game.roc` (level,
budget, cursor, hints, grade, buttons, messages, records, and view included):
it plays random sessions on five seeds — bulbs, marks, cursor buttons, hints,
resets, skips, junk, and clicks — places the hidden bulbs to win, escalates,
and tries illegal input, comparing the browser build with the port after
every command.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:71-81`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program` at `game/Game.roc:82-87`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (built as `x64musl` by `stdio/build.sh`)
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:71-81` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with `wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` (`game/Game.roc:798-799`), conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) ([`app.toml`](app.toml) `app.toml:22-23`: `purity = "pure"`, `permissions = []`).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)):

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — `id`, daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).

### Latest Manifest (`app.toml`) Audit Log

- **Run:** `20270102-171700z` (`2027-01-02T17:17:00Z` / `2027-01-02T11:17:00-06:00`)
- **Model:** `Gemini (executing runtime only exposes the generic name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T17:17:00Z`
- **Base SHA:** `fa7052e9f50c04833019754ad60ee6a9b466543d`
- **Parity:** `id = "akari-lightup"`, `name = "Akari Light Up"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `purity = "pure"`, `permissions = []`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `wasm_bundle = "web/akari-lightup-web.wasm"`; verified against `game/Game.roc` (1,448 lines, 28 col-0 `expect` checks at `L1192-1432`, `program` `L71-81`, `stdio_program` `L82-87`, `wants` `L798-799` returning `{"v":1,"subscribe":[],"requests":[]}`, `records` `L812-813` wrapping `id_raw_records` via `Cohort.inject_fields_json` / `id_scale_records_score` with `app_id: "akari-lightup"` at `L866,894`, `snapshot` `L1032-1033`, `restore` `L1121-1122`), platform entrypoints (`program/main.roc:15`, `web/main.roc:8`, `stdio/main.roc:8`), and build scripts (`program/build.sh:16`, `web/build.sh:16`, `stdio/build.sh:14`).
- **Notes:** Zero semantic or schema drift found between `app.toml` and `game/Game.roc`; refreshed line references, `Cohort` difficulty wrappers, and col-0 `expect` count (`26 -> 28`).
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
