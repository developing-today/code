# Chomper Maze

Multi-stage pure 7×7 Pac-Man-style maze-chase game written in Roc, wrapping
[`id-chomper-maze`](../../packages/id-chomper-maze/README.md) for deterministic
chase/flee rules and
[`id-replay-overlay`](../../packages/id-replay-overlay/README.md) for
simultaneous multi-attempt ghost replay traces and failure markers.

## Controls

| Command                    | Action                                                                                                                                                |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `w`/`up`/`n`/`north`/`^`   | Move North (`w` always maps to North)                                                                                                                 |
| `s`/`down`/`south`/`v`     | Move South                                                                                                                                            |
| `a`/`left`/`west`/`<`      | Move West                                                                                                                                             |
| `d`/`right`/`e`/`east`/`>` | Move East                                                                                                                                             |
| `.`, `wait`                | Wait one turn (ghost still moves)                                                                                                                     |
| `hint`                     | Suggest a move from the visible board only (no ghost simulation): -(25+5×heat) pts, max 6 per session; debt survives retry/reset/stage-select/restore |
| `stage <1-5>`              | Practice-jump to stage 1-5 (records `"switch"`; banking restarts at 0, grade capped at C, best & assist debt kept)                                    |
| `retry`, `restart`         | Restart current stage, 3 lives (earlier banked score, best & trace kept); after won/lost it is a continue: +50 pts debt, `continues` +1               |
| `next`, `continue`         | Advance after `stage_clear` (heat +1 from the clear, lives carry over — no refill); before a clear it explains what is left                           |
| `reset`                    | Stage 1, same seed, ranked, 3 lives, 0 turns, heat cooled (best, trace & assist/continue debt kept — losing first cannot launder debt)                |
| `trace`                    | Toggle simultaneous replay overlay view (`id-replay-overlay`)                                                                                         |
| `graph`                    | Toggle `id.chomper-maze/v1:...` graph triple view                                                                                                     |
| `help`                     | Toggle controls and scoring summary                                                                                                                   |
| `legend`                   | Toggle ASCII tile legend                                                                                                                              |
| `play`, `back`             | Return to board view from any panel                                                                                                                   |
| `records` (`roc-stdio`)    | Show JSON export view until the next non-`records` command                                                                                            |

Commands are case-insensitive and whitespace-trimmed; aliases are canonicalised
before anything is recorded on the snapshot tape. Every view (board and all
panels) declares verbatim, state-aware button rows (playing: `Buttons: [w] [a]
[s] [d] [.] [hint] [retry] [reset] [help] [legend] [trace] [graph]`, panels
append `[play]`, plus `Buttons: [stage 1] [stage 2] [stage 3] [stage 4]
[stage 5]`; after a clear `[next]` leads, after won/lost `[retry] [reset]`
lead) and every label works exactly as typed, as do the same commands in the
text box / terminal — nav and core are button-drivable from every panel.
Blocked, unknown, empty, out-of-range, or mistimed commands are an `ERROR:`
notice with zero gameplay/navigation change (no turn, ghost does not move,
open panel stays open). The HUD always shows `GOAL:`/`SCORE:`/`GRADE:`/
`DANGER:` (LOW/WATCH/HIGH/POWERED/NONE), seed, heat, and grace; the board also
shows turns, hints used, continues, and tape usage.

## Maze Legend

| Glyph | Meaning                                                                       |
| ----- | ----------------------------------------------------------------------------- |
| `#`   | Wall (closed outer border)                                                    |
| `@`   | Player (Chomper)                                                              |
| `G`   | Ghost (chasing — unpowered contact costs 1 life)                              |
| `g`   | Ghost (frightened — catch for +200 and respawn)                               |
| `X`   | Collision / replay failure marker                                             |
| `.`   | Pellet (+10)                                                                  |
| `O`   | Power pellet (+50; 4 power turns including pickup; stored as `o` in raw maps) |
| ` `   | Open floor                                                                    |

## Scoring

- **Pellet (`.`)**: `+10`
- **Power pellet (`O`)**: `+50`, activates power for 4 turns including the pickup turn (`Power: 3` remaining after pickup)
- **Caught frightened ghost (`g`)**: `+200`, ghost respawns at spawn cell
- **Stage clear bonus**: `100 + (stage - 1) * 50 + (seed % 25) + heat * 25` (seed `0`, heat `0`: `+100` to `+300`); each clear raises heat (max 5), which also raises hint cost and widens the danger radius, and lives no longer refill on `next` — winning escalates
- **Lives**: `3` per run, carried across stages; losing a life keeps eaten pellets/points, respawns both actors, drops heat by 1, and grants a grace turn (ghost held on your next move) — losing eases. Losing all lives is `lost` (grade shown, typically F); `retry` then continues at +50 pts debt
- **Hint**: -(25+5×heat) pts each, max 6 per session, chosen from the visible board only (never simulates the ghost); penalty/cap survive `retry`/`reset`/`stage <1-5>`/`restore`, including reset after won/lost
- **Grade**: F/D/C/B/A/S at score 0/100/400/800/1200/1800, shown in the view and `records`; practice (stage-jump) runs are capped at C
- **Banking**: clearing banks points + bonus; `retry` keeps earlier stages' banked score but cannot re-farm the current clear; stage-select restarts banking at 0
- **Best score**: preserved across `retry`, `reset`, and `stage <1-5>`

## Stages

All 5 handcrafted 7×7 mazes pass `Maze.from_map` validation (closed `#` border,
exact single `P`/`G`, full connectivity from `P`). Non-zero seeds rotate the
stage order via `(stage - 1 + seed % 5) % 5`.

1. **Pebble Hall** — 17 pellets (1 power pellet), open gallery intro
2. **Twin Pillars** — 19 pellets (2 power pellets), central loop choke points
3. **Crossroads** — 18 pellets (2 power pellets), tight center wall standoff
4. **Vault Loop** — 18 pellets (1 power pellet), guarded inner vault
5. **Citadel Ring** — 19 pellets (2 power pellets), final ring chase

## Export Schemas

### `records` JSON

`Game.program.records` (and the `records` inspection command in `Game.stdio_program`, which stays active until any other command is entered) emits
valid compact JSON containing:

- Summary fields: `app_id`, `seed`, `stage`, `stage_count`, `stage_name`, `score`, `best_score`, `lives`, `power`, `pellets_left`, `turns`, `hints_used`, `penalty`, `grade`, `heat`, `grace`, `continues`, `practice`, `attempts`, `phase` (heat/grace/continues/practice are additive)
- `graph_records`: array of `{"subject":"id.chomper-maze/v1:seed:<seed>:...","predicate":"...","object":"..."}` triples covering live state and every committed attempt
- `replay_trace`: `id.replay-overlay/v1` timeline emitted by `Overlay.encode_json`, containing player `(tick, x, y, state)` frames and terminal outcomes (`"cleared"` or `"failed"` with cause `"caught"`, `"retry"`, or `"switch"`)
- `app_result`: `{"app_id":"chomper-maze","result_kind":"completion","players":["p1"],"score":...,"outcome":...,"summary":...}`

### `wants`

`Game.program.wants` (`game/Game.roc:1042`) unconditionally returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) — zero runtime capability subscriptions or requests. Note the code-level discrepancy that `app.toml` pairs `purity = "pure"` with `permissions = ["graph", "graph.read"]` alongside static `graph_records` output in `records`.

### `snapshot` / `restore`

Canonical versioned command-log format:

```
CM1:<seed>:<tokens>
```

Enforces `5 <= byte_len <= 4096` (`max_snapshot_bytes = 4096`), `CM1:` prefix, canonical `U64` seed (overflow/leading-zero seeds refused), exact single-byte token replay, and `snapshot(replayed) == raw` round-trip verification. The live command tape is capped at 4000 bytes (`max_history_bytes`): at the cap every further command is a zero-change `ERROR:`, so a live state can never outgrow its snapshot. A forged tape is bounded to exactly the commands it encodes — there is no direct score/state field to forge. Tokens: `N` (North), `E` (East), `S` (South), `W` (West), `.` (Wait), `R` (`retry`),
`X` (`next`), `Z` (`reset`), `1`–`5` (`stage 1`–`5`), `t`/`g`/`h`/`l`/`p` (panel toggles),
plus additive tokens `?` (`hint`), `^`/`>`/`v`/`<`/`,` (rejected move), `!` (unknown),
`_` (empty), `:` (bad stage), `x` (mistimed `next`), `P` (mistimed `play`). Legacy
tapes with only the original tokens restore exactly as before; idle snapshot
is still `CM1:<seed>:`.
Malformed, truncated, out-of-range, wrong-version, non-canonical, or unknown-token inputs fall
back to `init(0)`.

## Verified Seed-0 Run

Initial board (`init(0)`, snapshot `CM1:0:`):

```text
CHOMPER MAZE  S1/5 Pebble Hall  [PLAYING]
Score: 0  Best: 0  Lives: 3  Power: 0  Pellets: 17
GOAL: 17 pellets left | SCORE: 0 | GRADE: F | DANGER: LOW | Seed: 0 | Heat: 0 | Grace: 0
Goal: eat all 17 pellet(s) left on stage 1/5, then next. Avoid G unless powered by O.
#######
#@...G#
#.###.#
#O....#
#.###.#
#.....#
#######
Eat every pellet to clear the stage. Avoid G; O frightens G for 4 turns.
Grade: F  Turns: 0  Hints: 0/6 (-25 pts each)  Continues: 0  Tape: 0/4000
Buttons: [w] [a] [s] [d] [.] [hint] [retry] [reset] [help] [legend] [trace] [graph]
Buttons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]
```

Verified sequence on seed `0`:

1. `s`, `s` → picks up pellet (`+10`) and power pellet (`+50`); player at `(1,3)` (cell `22`), ghost at `(5,1)` (cell `12`), `Score: 60`, `Best: 60`, `Power: 3`, `Pellets: 15`, ghost renders as `g`
2. `retry` → commits attempt `a1` (`S1#1`) with failure cause `"retry"` at `t=2`, resets Stage 1 with `Lives: 3`, `Score: 0`, `Best: 60`, `Pellets: 17`
3. `d`, `d` → moves East twice into chasing ghost at `(3,1)` (cell `10`); commits attempt `a2` (`S1#2`) with failure cause `"caught"` at `t=2`, deducts life to `Lives: 2`, keeps eaten pellets (`Pellets: 15`) and `Score: 20`, `Best: 60`
4. `stage 2` → switches to Stage 2 (`Twin Pillars`), commits attempt `a3` (`S1#3`) with failure cause `"switch"`
5. `records` (in `roc-stdio`) → valid JSON with `"result_kind":"completion"`, `id.chomper-maze/v1:seed:0:...` triples, and `"replay_trace":{"schema":"id.replay-overlay/v1",...}`

## Platforms & Verification

Manifest (`app.toml`): `id = "chomper-maze"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "maze", "replay-overlay"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/chomper-maze"`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/chomper-maze-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`.

Supported platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

`game/Game.roc` defines 45 inline `expect` tests (including a full legitimate seed-0 five-stage win, a lose-to-completion run, and WIN/LOSE/junk/button/debt/heat-grace/forgery/grade closures); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh` (`web/build.sh` builds `web/chomper-maze-web.wasm`).

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/chomper-maze/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chomper-maze/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chomper-maze/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/chomper-maze/stdio/main.roc
bash pkgs/id/apps/chomper-maze/program/build.sh
bash pkgs/id/apps/chomper-maze/web/build.sh
bash pkgs/id/apps/chomper-maze/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app chomper-maze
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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:1042` emits an empty
  [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) envelope
  (`{"v":1,"subscribe":[],"requests":[]}`); `app.toml` currently declares
  `purity = "pure"` with `permissions = ["graph", "graph.read"]`.
