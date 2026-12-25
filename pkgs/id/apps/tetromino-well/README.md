# Tetromino Well

Deterministic 7-bag Tetromino stacker wrapping [`id-tetromino`](../../packages/id-tetromino/package.roc) (`Game`, `Well`, `Bag`, `PieceCells`, `Replay`, `Score`) and [`id-replay-overlay`](../../packages/id-replay-overlay/package.roc) (`Overlay`).

Pure multi-platform Roc app targeting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

## Manifest & Capabilities

From `app.toml` and `game/Game.roc`:

- **App metadata**: `id = "tetromino-well"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "puzzle", "replay-overlay"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/tetromino-well"`)
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tetromino-well-web.wasm"`
- **Manifest purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]`
- **Runtime `wants` envelope**: `Game.program.wants` returns `{"v":1,"subscribe":[],"requests":[]}` (zero host capability requests; `id.tetromino-well/v1:` graph triples are emitted inline in `records` and the `graph` view)

## Controls

| Command                   | Action                                                                                                         |
| ------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `left` / `a` / `h`        | Move cursor left (clamped to `0`)                                                                              |
| `right` / `d` / `l` / `r` | Move cursor right (clamped to piece width in active facing)                                                    |
| `rot`/`cw`/`q`/`e`/`w`/`up` | Rotate clockwise (`PieceCells.clockwise`), clamping cursor column                                            |
| `ccw` / `z`               | Rotate counter-clockwise, clamping cursor column                                                               |
| `drop`/`space`/`x`/`s`/`down` | Hard drop current piece at selected facing and column                                                      |
| `place <rot> <col>`       | Direct deterministic drop (`rot`: `0`–`3`, `spawn`, `right`, `reverse`, `left`; `col`: `0`–`9`)                |
| `hint`                    | Simulate every facing/column, move cursor to safest drop (most clears, lowest stack, fewest holes) |
| `pause` / `p` / `resume`  | Freeze/unfreeze board (move/rotate/drop/hint refused while paused) |
| `next`                    | After top-out only: archive attempt and start seed+1 (keeps best) |
| `audit`                   | Show `Score.audit` breakdown and `Replay.play` verification                                                    |
| `trace`                   | Show simultaneous multi-attempt ghost replay overlay (`id.replay-overlay/v1`)                                  |
| `graph`                   | Show `id.tetromino-well/v1:...` graph triples                                                                  |
| `retry [seed]`            | Archive current attempt to replay overlay, preserve `best_score`, and start a fresh run                        |
| `reset`                   | Reset board, `best_score`, and overlay on the current seed                                                     |
| `seed <N>`                | Start a fresh run with canonical unsigned 64-bit seed `N`                                                      |
| `help`                    | Show controls reference                                                                                        |
| `legend`                  | Show ASCII well, overlay, and scoring legend                                                                   |
| `board` / `play` / `back` | Return to the 20×10 well view                                                                                  |
| `records`                 | (`stdio_program`) Show canonical JSON export until the next non-`records` command (exact lowercase after trim) |

Declared button row for the default-controls deck: `[< left] [> right] [Rot rot] [CCW ccw] [Drop drop] [Hint hint] [Pause pause]` while playing, `[Resume pause] ...` while paused, and `[Retry retry] [Next next] [Trace trace] [Audit audit] [Reset reset]` after top-out.

**Goal / escalation / feedback:** clear lines and level up every 10 lines (`LVL`, sidebar `GOAL`, `LEVEL UP!` notice on crossing; level is a milestone ladder, not a score multiplier — `Score.audit` owns points, and this turn-based well has no gravity clock to speed up). The board view always shows a goal/status line, switching to `DANGER: stack N/20` at stack height 15+ and to a `GAME OVER` final summary (score/best/lines/level/turns) on top-out, when the cursor locks. Sidebar shows `STACK: N/20`.

Note: `Replay.play` enforces a 256-drop limit per attempt; drops past turn 256 are refused with a prompt to `retry` or `reset`.

## Well & Overlay Legend

- **20×10 Well**
  - `@` — Active piece positioned at the top-left spawn cursor before drop
  - `:` — Projected hard-drop landing preview (ghost shadow)
  - `#` — Locked settled tetromino block
  - `.` — Empty cell
- **Sidebar**
  - `NEXT:` — Next three pieces from `Game.next_three` (crosses bag boundaries without mutating state)
  - `BAG+:` — Full next 7-piece permutation from `Bag.draw(state.seed)`
- **Replay Overlay (`trace`)**
  - `1`–`9` — Drop landing coordinate `(col, row)` recorded by a single attempt
  - `*` — Overlapping landing coordinate visited by multiple attempts
  - `X` — Top-out failure marker (`cause = "top_out"`)

## Scoring Audit

No level multipliers or hidden credits. Live counters are reconciled against `Score.audit(seed, moves)`:

- **Hard drop**: `2` points per row fallen (`distance * 2`)
- **Line clears**: `1` line = `100`, `2` lines = `300`, `3` lines = `500`, `4` lines = `800`
- **Clear streak**: increments on consecutive clearing drops and resets on a non-clearing drop
- **Replay verification**: `audit` runs `Replay.play(seed, moves)` and checks exact agreement (`MATCH`) on `points`, `lines`, `turns`, `best_clear_streak`, and `drop_points + clear_points == points`.

## Export Schemas

### `records` JSON

`Game.program.records` (and `records` on `stdio_program`) emits canonical compact JSON validated in unit tests with `RocJson.decode`:

- `app_id`: `"tetromino-well"`
- `seed`, `attempt`, `score`, `best_score`, `lines`, `level`, `paused`, `stack_height`, `turns`, `topped_out`, `phase`, `current_piece`, `next_three`, `cursor`
- `app_result`: `{ "app_id": "tetromino-well", "result_kind": "score", "players": ["p1"], "score": <u64>, "outcome": "in_progress"|"game_over", "summary": "<str>" }`
- `score_audit`: `{ "points", "lines", "turns", "drop_points", "clear_points", "singles", "doubles", "triples", "quads", "best_clear_streak", "verified": true|false }`
- `graph_records`: array of triple strings prefixed `id.tetromino-well/v1:` (run metadata, attempt outcomes, and top-out coordinates)
- `replay_trace`: `Overlay.encode_json` payload with `"schema": "id.replay-overlay/v1"`, `"maxAttempts": 64`, `"durationTicks"`, and `"attempts"` (each frame records `{ tick, x: col, y: landing_row, state: "<piece>:<rot>:c<cleared>" }`)

### Snapshot / Restore (`TW1:...`)

Canonical format: `TW1:<seed>:<rot@col,...>` (for example, `TW1:0:` or `TW1:77:0@0,1@4,2@6,3@1,0@3`).

`restore` strictly enforces a `1536`-byte UTF-8 cap (`List.len(Str.to_utf8(raw)) <= 1536`), validates the `TW1:` prefix, canonical unsigned integers (no leading zeros), rotation indices (`0`–`3`), columns (`0`–`9`), and max 256 moves, replays through `Replay.play`, and checks canonical round-trip equality (`snapshot(replayed) == raw`). Any malformed or oversized input safely falls back to `init(0)`.

## Verified Seed-0 Run

Command:

```sh
printf 'place 0 0\nplace 0 3\nplace 0 6\nplace 0 0\nplace 0 3\nretry\ndrop\naudit\ntrace\nrecords\n' \
  | roc run pkgs/id/apps/tetromino-well/stdio/main.roc
```

Key verified output excerpts (Roc `nightly-2026-10-04-130536d`):

- Seed `0` deals bag `T Z I J L O S` (`BAG+: TSIOLJZ`).
- After attempt `#1` (`place 0 0`, `place 0 3`, `place 0 6`, `place 0 0`, `place 0 3`):
  - `SCORE: 172` (`T` r18 c0 +36, `Z` r18 c3 +36, `I` r18 c6 +36, `J` r16 c0 +32, `L` r16 c3 +32)
- After `retry` and `drop` (attempt `#2`, preserving `BEST: 172` and archiving `a1`):
  - `audit`: `Replay.play: VERIFIED (1 turns, topped_out=false)`, `points: 36`, `drop_points: 36`, `clear_points: 0`, `reconciled: MATCH`
  - `trace`:

```text
TETROMINO WELL  REPLAY OVERLAY (id.replay-overlay/v1)
Attempts: 2 (archived 1/64)  Duration: 5 ticks
  +----------+
...
16|1..1......|
17|..........|
18|1..*..1...|
19|..........|
  +----------+
   0123456789  (1-9 attempt, * overlap, X top-out)
Ghost Samples @ tick 5:
  a1 [cleared] tick=5 col=3 row=16 L:0:c0
  a2 [cleared] tick=1 col=3 row=18 T:0:c0
Top-Out Markers:
  (no top-out markers)
```

- `records`: emits valid JSON with `"best_score":172`, `"score":36`, `"result_kind":"score"`, `"score_audit":{"points":36,...,"verified":true}`, `"graph_records":["id.tetromino-well/v1:run:0:a2 has_seed 0",...]`, and `"replay_trace":{"schema":"id.replay-overlay/v1","maxAttempts":64,"durationTicks":5,...}`.

## Verification

`game/Game.roc` defines 40 inline `expect` tests; `web/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to build `web/tetromino-well-web.wasm` (no `program/build.sh` or `stdio/build.sh` scripts exist).

```sh
roc test pkgs/id/apps/tetromino-well/game/main.roc
roc check pkgs/id/apps/tetromino-well/program/main.roc
roc check pkgs/id/apps/tetromino-well/web/main.roc
roc check pkgs/id/apps/tetromino-well/stdio/main.roc
bash pkgs/id/apps/tetromino-well/web/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app tetromino-well
```
