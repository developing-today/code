# Tetromino Well

Deterministic 7-bag Tetromino stacker wrapping [`id-tetromino`](../../packages/id-tetromino/package.roc) (`Game`, `Well`, `Bag`, `PieceCells`, `Replay`, `Score`) and [`id-replay-overlay`](../../packages/id-replay-overlay/package.roc) (`Overlay`).

Pure multi-platform Roc app targeting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

## Manifest & Capabilities

From `app.toml` and `game/Game.roc`:

- **App metadata**: `id = "tetromino-well"`, `name = "Tetromino Well"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "puzzle", "replay-overlay"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/tetromino-well"`)
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tetromino-well-web.wasm"`
- **Manifest purity & permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]`
- **Runtime `wants` envelope**: `Game.program.wants` returns `{}` (zero host capability requests; `id.tetromino-well/v1:` graph triples are emitted inline in `records` and the `graph` view)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` host guide](../../examples/roc-stdio/README.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) exposes `Game.stdio_program`.
- **Capability declarations (manifest-vs-code discrepancy noted):** `app.toml` declares `purity = "pure"` alongside non-empty `permissions = ["graph", "graph.read"]`, while `game/Game.roc:1064-1065` unconditionally returns `wants = |_m| "{}"` (all `id.tetromino-well/v1:` graph triples are emitted inline as pure strings via `records` and the `graph` view without host capability requests).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Controls

| Command                       | Action                                                                                                                                                                                                                                                                                           |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `left` / `a` / `h`            | Move cursor left (clamped to `0`)                                                                                                                                                                                                                                                                |
| `right` / `d` / `l` / `r`     | Move cursor right (clamped to piece width in active facing)                                                                                                                                                                                                                                      |
| `rot`/`cw`/`q`/`e`/`w`/`up`   | Rotate clockwise (`PieceCells.clockwise`), clamping cursor column                                                                                                                                                                                                                                |
| `ccw` / `z`                   | Rotate counter-clockwise, clamping cursor column                                                                                                                                                                                                                                                 |
| `drop`/`space`/`x`/`s`/`down` | Hard drop current piece at selected facing and column                                                                                                                                                                                                                                            |
| `place <rot> <col>`           | Direct deterministic drop (`rot`: `0`–`3`, `spawn`, `right`, `reverse`, `left`; `col`: `0`–`9`)                                                                                                                                                                                                  |
| `hint`                        | Simulate every facing/column, move cursor to safest drop (most clears, lowest stack, fewest holes). Rationed: per-attempt cap 5/4/3/2 by stage and a lifetime budget (cap + 2/win) spent as debt that reset/seed/retry cannot launder; at zero it is a loud `ERROR` and the cursor does not move |
| `pause` / `p` / `resume`      | Freeze/unfreeze board (move/rotate/drop/hint refused while paused)                                                                                                                                                                                                                               |
| `next`                        | After a win/loss only: win escalates a stage, loss eases a stage (floor 1) and forgives hint debt to one hint left; seed is mixed (not seed+1), best/meta kept. Before an ending it is a loud `ERROR`                                                                                            |
| `audit`                       | Show `Score.audit` breakdown and `Replay.play` verification                                                                                                                                                                                                                                      |
| `trace`                       | Show simultaneous multi-attempt ghost replay overlay (`id.replay-overlay/v1`)                                                                                                                                                                                                                    |
| `graph`                       | Show `id.tetromino-well/v1:...` graph triples                                                                                                                                                                                                                                                    |
| `retry [seed]`                | Archive current attempt to replay overlay and restart; abandoning a live run counts a forfeit, and best/stage/W-L/hint debt survive                                                                                                                                                              |
| `reset`                       | Restart the board on the current seed/stage only — best, overlay, stage, W/L, forfeits and hint debt survive (no laundering a farmed/losing run)                                                                                                                                                 |
| `seed <N>`                    | Restart the board with canonical unsigned 64-bit seed `N`; best/stage/W-L/forfeits/hint debt survive                                                                                                                                                                                             |
| `help`                        | Show controls reference                                                                                                                                                                                                                                                                          |
| `legend`                      | Show ASCII well, overlay, and scoring legend                                                                                                                                                                                                                                                     |
| `board` / `play` / `back`     | Return to the 20×10 well view                                                                                                                                                                                                                                                                    |
| `records`                     | (`stdio_program`) Show canonical JSON export until the next non-`records` command (exact lowercase after trim)                                                                                                                                                                                   |

Declared button row for the default-controls deck is verbatim and state-aware — every `[cmd]` is an exact command valid in that state, and dead buttons are omitted (no `[left]`/`[right]` at the clamp edge, no `[hint]` at zero budget, no move/drop/hint/pause once ended or paused, `[next]` only once ended). While playing, e.g. `Buttons: [left] [right] [rot] [ccw] [drop] [hint] [pause] [audit] [trace] [graph] [help] [legend] [board] [retry] [reset]`; while paused `Buttons: [resume] [pause] ...`; after a win/loss `Buttons: [next] [retry] [reset] [audit] [trace] [graph] [help] [legend] [board]`. Every view (board/audit/trace/graph/help/legend) ends with `GOAL:`/`DANGER:` lines plus this row. Junk, empty, extra-arg and blocked commands are loud `ERROR: ...; nothing changed.` (notice/inspect only); moving into a clamp edge is a `NOTICE:`.

**Goal / grade / escalation / feedback:** clear the stage line goal before top-out or the 256-turn cap — stage 1..9 goals are 10/15/…/50 lines, per-attempt hint caps 5/4/3/2/2…. Reaching the goal is a WIN and locks the run; top-out or the move cap is a loss. Grade is S/A/B/C on a win by hints used this attempt (0/1/2/3+) and C/D/E/F on a loss (provisionally mid-run) by fraction of the goal reached. `next` after a win escalates a stage; after a loss it eases a stage and forgives hint debt to one hint left, so neither ending is a dead end. Escalation is goal/hint pressure only — no injected garbage rows and no score multiplier, because `Score.audit`/`Replay.play` own points for `(seed, moves)` on an empty well and this turn-based well has no gravity clock. Level still milestones every 10 lines (`LVL`, `LEVEL UP!`). The board always shows `GOAL:` (stage, lines/goal, grade, hints/debt, W/L/forfeits) and `DANGER:` (stack N/20, warning at 15+) lines; sidebar shows `GRADE`/`HINT`/`STACK`/`W/L`/`DEBT`.

Note: `Replay.play` enforces a 256-drop limit per attempt; reaching it without the goal ends the run as a loss (`next` eases, `retry`/`reset` restart).

## Well & Overlay Legend

- **20×10 Well**
  - `@` — Active piece positioned at the top-left spawn cursor before drop
  - `:` — Projected hard-drop landing preview (ghost shadow)
  - `#` — Locked settled tetromino block
  - `.` — Empty cell
- **Sidebar**
  - `NEXT:` — Next three pieces from `Game.next_three` (crosses bag boundaries without mutating state). This is the only preview: the full upcoming bag is never revealed
- **Replay Overlay (`trace`)**
  - `1`–`9` — Drop landing coordinate `(col, row)` recorded by a single attempt
  - `*` — Overlapping landing coordinate visited by multiple attempts
  - `X` — Failure marker (`cause = "top_out"` / `"move_cap"` / `"abandoned"`)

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
- `seed`, `attempt`, `score`, `best_score`, `lines`, `level`, `paused`, `stack_height`, `stage`, `goal_lines`, `grade`, `hints_used`, `hints_remaining`, `hint_debt`, `wins`, `losses`, `forfeits`, `turns`, `topped_out`, `phase`, `current_piece`, `next_three`, `cursor`
- `app_result`: `{ "app_id": "tetromino-well", "result_kind": "score", "players": ["p1"], "score": <u64>, "outcome": "in_progress"|"won"|"game_over", "summary": "<str>" }`
- `score_audit`: `{ "points", "lines", "turns", "drop_points", "clear_points", "singles", "doubles", "triples", "quads", "best_clear_streak", "verified": true|false }`
- `graph_records`: array of triple strings prefixed `id.tetromino-well/v1:` (run metadata, attempt outcomes, and top-out coordinates)
- `replay_trace`: `Overlay.encode_json` payload with `"schema": "id.replay-overlay/v1"`, `"maxAttempts": 64`, `"durationTicks"`, and `"attempts"` (each frame records `{ tick, x: col, y: landing_row, state: "<piece>:<rot>:c<cleared>" }`)

### Snapshot / Restore (`TW1:...`)

Canonical format: `TW1:<seed>:<rot@col,...>` (for example, `TW1:0:` or `TW1:77:0@0,1@4,2@6,3@1,0@3`), plus an additive meta segment `TW1:<seed>:<moves>:<stage,hints_used,hint_debt,wins,losses,forfeits,best_score,attempt,checksum>` whenever meta is not at its replay-derived default. The legacy form is byte-identical for default-meta runs, so old snapshots restore unchanged and re-encode identically; the extension carries stage/hint debt/W-L/forfeits/best/attempt across quit/restore.

`restore` strictly enforces a `1536`-byte UTF-8 cap (`List.len(Str.to_utf8(raw)) <= 1536`), validates the `TW1:` prefix, canonical unsigned integers (no leading zeros), rotation indices (`0`–`3`), columns (`0`–`9`), max 256 moves, and meta bounds (stage 1–9, hints within the stage cap, debt ≥ hints used, counts/attempt ≤ 10000, best ≤ 1000000 and ≥ replayed score, W/L ≥ the replayed ending, checksum match, non-default meta). Score/lines/board are always re-derived by replaying moves through `Replay.play`/`drop_at` (at the snapshot's stage, so moves past a win/top-out are rejected), never read from the snapshot, and canonical round-trip equality (`snapshot(candidate) == raw`) is checked. Any malformed, tampered or oversized input safely falls back to `init(0)`. Caveat: stripping the meta segment downgrades to a legacy save and loses meta (inherent to accepting legacy saves); it cannot forge score or grade, which are replay-derived.

## Verified Seed-0 Run

Command:

```sh
printf 'place 0 0\nplace 0 3\nplace 0 6\nplace 0 0\nplace 0 3\nretry\ndrop\naudit\ntrace\nrecords\n' \
  | roc run pkgs/id/apps/tetromino-well/stdio/main.roc
```

Key output excerpts (score/audit figures from the earlier verified run on Roc `nightly-2026-10-04-130536d`; `retry` now archives the abandoned attempt as a forfeit, so its trace sample/marker changed accordingly — re-verify remotely):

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
16|1..X......|
17|..........|
18|1..*..1...|
19|..........|
  +----------+
   0123456789  (1-9 attempt, * overlap, X top-out)
Ghost Samples @ tick 5:
  a1 [failed] tick=5 col=3 row=16 L:0:c0 cause=abandoned
  a2 [cleared] tick=1 col=3 row=18 T:0:c0
Failure Markers:
  a1 abandoned tick=5 col=3 row=16 (abandoned)
```

- `records`: emits valid JSON with `"best_score":172`, `"score":36`, `"result_kind":"score"`, `"score_audit":{"points":36,...,"verified":true}`, `"graph_records":["id.tetromino-well/v1:run:0:a2 has_seed 0",...]`, and `"replay_trace":{"schema":"id.replay-overlay/v1","maxAttempts":64,"durationTicks":5,...}`.

## Verification

`game/Game.roc` defines 50 inline `expect` tests (including win-to-completion via hint/drop/next, loss-to-completion via drop/next with stage easing, hint-cap/debt surviving reset, junk-as-ERROR, and snapshot meta-extension tamper rejection); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh` (`web/build.sh` builds `web/tetromino-well-web.wasm`).

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tetromino-well/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tetromino-well/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tetromino-well/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/tetromino-well/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tetromino-well/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tetromino-well/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tetromino-well/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app tetromino-well
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, `game/Game.roc:65`) targeting the Wasm32 8-callback Plaza ABI v1
  (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/tetromino-well-web.wasm`) targeting the Web Wasm ABI v1
  (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`, `game/Game.roc:72`) targeting the native `x64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity (`app.toml` vs `game/Game.roc`, manifest-vs-code discrepancy noted)**:
  [`game/Game.roc`](game/Game.roc) lines 1064–1065 return `wants = |_m| "{}"` unconditionally
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  whereas [`app.toml`](app.toml) lines 22–23 declare `purity = "pure"` alongside
  non-empty `permissions = ["graph", "graph.read"]` (`graph_records` are emitted inline
  in `records` JSON; 50 inline `expect` checks in `game/Game.roc`).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
