# Chomper Maze

Multi-stage pure 7×7 Pac-Man-style maze-chase game written in Roc, wrapping
[`id-chomper-maze`](../../packages/id-chomper-maze/README.md) for deterministic
chase/flee rules and
[`id-replay-overlay`](../../packages/id-replay-overlay/README.md) for
simultaneous multi-attempt ghost replay traces and failure markers.

## Controls

| Command                   | Action                                                                                              |
| ------------------------- | --------------------------------------------------------------------------------------------------- |
| `w`, `up`, `n`, `north`   | Move North (`w` always maps to North)                                                               |
| `s`, `down`, `south`      | Move South                                                                                          |
| `a`, `left`, `west`       | Move West                                                                                           |
| `d`, `right`, `e`, `east` | Move East                                                                                           |
| `.`, `wait`               | Wait one turn (ghost still moves)                                                                   |
| `stage <1-5>`             | Switch directly to stage 1–5 (records `"switch"` failure on open attempt)                           |
| `retry`                   | Restart the current stage with 3 lives (records `"retry"` failure; keeps best score & replay trace) |
| `next`                    | Advance to the next stage after `stage_clear`                                                       |
| `reset`                   | Reset to Stage 1 with 3 lives and 0 turns (keeps best score & replay trace)                         |
| `trace`                   | Toggle simultaneous replay overlay view (`id-replay-overlay`)                                       |
| `graph`                   | Toggle `id.chomper-maze/v1:...` graph triple view                                                   |
| `help`                    | Toggle controls and scoring summary                                                                 |
| `legend`                  | Toggle ASCII tile legend                                                                            |
| `play`, `back`            | Return to board view from any panel                                                                 |
| `records` (`roc-stdio`)   | Show JSON export view until the next non-`records` command                                          |

Commands are case-insensitive and whitespace-trimmed. Blocked wall moves and
unknown commands leave the game state untouched and take no turn.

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
- **Stage clear bonus**: `100 + (stage - 1) * 50 + (seed % 25)` (for seed `0`: `+100` to `+300`)
- **Lives**: `3` per run; losing a life keeps eaten pellets and points on the current stage and respawns both actors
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

- Summary fields: `app_id`, `seed`, `stage`, `stage_count`, `stage_name`, `score`, `best_score`, `lives`, `power`, `pellets_left`, `turns`, `attempts`, `phase`
- `graph_records`: array of `{"subject":"id.chomper-maze/v1:seed:<seed>:...","predicate":"...","object":"..."}` triples covering live state and every committed attempt
- `replay_trace`: `id.replay-overlay/v1` timeline emitted by `Overlay.encode_json`, containing player `(tick, x, y, state)` frames and terminal outcomes (`"cleared"` or `"failed"` with cause `"caught"`, `"retry"`, or `"switch"`)
- `app_result`: `{"app_id":"chomper-maze","result_kind":"completion","players":["p1"],"score":...,"outcome":...,"summary":...}`

### `wants`

`Game.program.wants` (`game/Game.roc`) returns `{"v":1,"subscribe":[],"requests":[]}` — zero runtime capability subscriptions or requests. (`app.toml` declares `permissions = ["graph", "graph.read"]` alongside static `graph_records` output in `records`.)

### `snapshot` / `restore`

Canonical versioned command-log format:

```
CM1:<seed>:<tokens>
```

Enforces `5 <= byte_len <= 4096` (`max_snapshot_bytes = 4096`), `CM1:` prefix, canonical `U64` seed, exact single-byte token replay, and `snapshot(replayed) == raw` round-trip verification. Tokens: `N` (North), `E` (East), `S` (South), `W` (West), `.` (Wait), `R` (`retry`),
`X` (`next`), `Z` (`reset`), `1`–`5` (`stage 1`–`5`), `t`/`g`/`h`/`l`/`p` (panel toggles).
Malformed, truncated, out-of-range, wrong-version, non-canonical, or unknown-token inputs fall
back to `init(0)`.

## Verified Seed-0 Run

Initial board (`init(0)`, snapshot `CM1:0:`):

```text
CHOMPER MAZE  S1/5 Pebble Hall  [PLAYING]
Score: 0  Best: 0  Lives: 3  Power: 0  Pellets: 17
#######
#@...G#
#.###.#
#O....#
#.###.#
#.....#
#######
Eat pellets, avoid G. O frightens G for 4 turns.
WASD/arrows/N,E,S,west | . wait | stage 1-5 | retry | next | reset | trace | graph | help | legend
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

`game/Game.roc` defines 28 inline `expect` tests; `web/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to build `web/chomper-maze-web.wasm` (no `program/build.sh` or `stdio/build.sh` scripts exist).

```bash
roc test pkgs/id/apps/chomper-maze/game/main.roc
roc check pkgs/id/apps/chomper-maze/program/main.roc
roc check pkgs/id/apps/chomper-maze/web/main.roc
roc check pkgs/id/apps/chomper-maze/stdio/main.roc
bash pkgs/id/apps/chomper-maze/web/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app chomper-maze
```
