# Cave Copter

**GOAL:** fly the copter (`H`) 240 columns out of a cave that narrows the further you go, then take **Next cave** to bank the win. **DANGER:** touching the ceiling or floor (`#`) ends the flight (`*`), as does spending all 600 inputs. Hold the Thrust button in the browser to climb and release it to fall; for keyboard or terminal play, Thrust (X/W/Up/Space) toggles the engine. While the engine runs the copter climbs a little faster every beat; while it is off it falls a little faster, up to three quarter rows a beat either way. The view always shows `GOAL:`, a live `DANGER:` line (rows to rock above/below, when the gap next closes, beat speed), your grade, and a `NOTICE:` line.

The gap between ceiling and floor starts at 8 rows and closes by one every 40 columns, down to 5 rows on Easy (column 120), 4 on Normal (column 160) and 3 on Hard (column 200), all before the 240-column finish; each banked cave also shifts that schedule 25 columns earlier. Level (V) before launch picks Easy/Normal/Hard. The ceiling drifts up or down by at most one row every second column, from a stream seeded by the run, so the cave is a pure function of the seed, the level, the streak and the distance, and the same inputs always replay the same flight. The first Thrust starts the beat, one column every 250 ms on cave 1; in the terminal, `Tick` (or `tick`/`.`) steps one beat.

## Buttons, refusals, hint

Every state declares a state-aware `Buttons:` row, and every label works typed verbatim — any case — in text and terminal alike, e.g. `Buttons: Thrust | Hint | Tick | Pause | Help | Trace | Graph | Retry | Reset` while flying, `Buttons: Next cave | Retry | Reset | Help | Trace | Graph` after a win. Aliases: X/W/Up/Space thrust, V level, H hint, P pause, `?` help. A refused command (Next cave before winning, Level after launch, Thrust/Tick while paused or after the flight, Resume when not paused, unknown words, …) changes nothing, costs nothing, and answers with a `NOTICE:` saying why.

**Hint** is capped at 3 per flight and costs 75 points each (no charge when refused: before launch, paused, after the flight, or past the cap). It only summarises columns already on screen — the safe row band over the next 6 columns and whether to cut, start, or hold the engine — so it is not a route oracle.

## Scoring, grade, escalation

Score is 10 points per column plus 500 for getting out, scaled by level (Easy 3/4, Normal 1, Hard 5/4 — a clean Normal win is still 2900), plus 300 per banked cave, minus 75 per hint, floored at zero. Grade: S for a hint-free win on Hard or at streak 2+, A hint-free, B with one hint, C with more; otherwise C/D/E/F by distance (180/120/60 columns), shown as “so far” in flight and “final” at the end.

**Retry** archives the flight into the replay trace ghost and restarts the same cave, level and streak. **Reset** restarts the same cave, level and streak without archiving, forfeiting an unbanked win. **Next cave** is locked until you win; it banks +300 streak bonus and escalates: seed + 1 at the same chosen level, the gap-narrowing schedule shifts 25 columns earlier per banked cave (up to 100), and the beat quickens by 25 ms per cave (250 ms down to 150 ms). Saves replay at most 600 inputs, beats included.

## Replay overlay and ID-graph export

`app.toml` declares `["time.tick", "graph", "graph.read"]`.

| Command | Action                                                                                                 |
| ------- | ------------------------------------------------------------------------------------------------------ |
| `retry` | Archive the current flight into the overlay timeline and restart the same seed, difficulty and streak  |
| `trace` | Toggle `id.replay-overlay/v1` JSON export compatible with `pkgs/id-explorer/player/replay-overlay.mjs` |
| `graph` | Toggle ID-graph `{"operations":[...]}` export produced by `Graph.plan`                                 |

`records` preserves all existing fields (including `app_result`) and adds `streak`, `cave`, `hints_used`, `grade` and `beat_ms`, plus:

- `replay_trace`: `id.replay-overlay/v1` timeline with `(tick, x=dist, y=quarter_row, state)` frames and crash markers (`cause: "rock_collision" | "move_cap" | "in_progress"`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan` (now also carrying `streak` and `hints_used` properties).

Snapshots are additive: legacy snapshots restore exactly as before (streak/hints/notice default to 0, and a default-state snapshot is byte-identical to the old format, trailing `P` for paused included). Non-default state appends a `;SSHMMc` suffix (streak, hints, notice code, check digit binding them to seed/level/tape) before any `P`; restore validates ranges, the check digit, and canonical re-encoding, so edited suffixes and tampered tapes reset safely to seed 0.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/cave-copter/app.toml` (`id = "cave-copter"`, `name = "Cave Copter"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cave-copter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cave-copter-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick", "graph", "graph.read"]` (`game/Game.roc:396-397` `wants` calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, beat_ms(m))` for a 250–150 ms beat while active and unpaused, and `records` emits `graph_records` produced by `Graph.plan`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (31 `expect` checks via `roc test pkgs/id/apps/cave-copter/game/main.roc`)

## Host ABI & Platform Contracts

- **Host ABI specifications:** `program/main.roc` (`line 10`: `program = Game.program`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md)); `web/main.roc` (`line 10`: `program = Game.program`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` (`line 12`: `program = Inspect.stdio(Game.program)`) wraps `Game.program` for `roc-stdio` driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) ([`README.md`](../../examples/roc-stdio/README.md)).
- **Capability wants & callbacks (`game/Game.roc`):** governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol) — `wants` (`L396-397`) subscribes to `time.tick` via `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, beat_ms(m))` while active and unpaused (and `records` at `L559` emits `graph_records` via `Graph.plan`), matching `purity = "impure"` and `permissions = ["time.tick", "graph", "graph.read"]` in `app.toml`; exports `program` (`L57`), `layout` (`L556`), `records` (`L559`), `snapshot` (`L589`), and `restore` (`L607`).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are zero-argument wrappers (exiting with status `2` on unexpected arguments) that delegate to `pkgs/id/scripts/build-midway.sh`.

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (885 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `f7eee7505c93` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "cave-copter"`, `name = "Cave Copter"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/cave-copter"`.
- **Platforms & bundle:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/cave-copter-web.wasm"`.
- **Purity, capabilities & source anchors:** `purity = "impure"` and `permissions = ["time.tick", "graph", "graph.read"]` match `wants` (`game/Game.roc:396-397`, subscribing to `time.tick` via `RocCap.beat_subscription` at `beat_ms(m)`) and `records` (`558-563`, emitting `"app_id":"cave-copter"` plus `graph_records` via `Graph.plan`), with `Game.program` (`57`), `layout` (`555-556`), `snapshot` (`589`), `restore` (`607`), and `31` inline `expect` checks (`658-876`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app cave-copter` alongside `roc test pkgs/id/apps/cave-copter/game/main.roc` and `node pkgs/id/apps/cave-copter/test-web.mjs`.
