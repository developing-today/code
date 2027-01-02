# Echo Spire

A pure Roc precision hazard course and Simultaneous Multi-Replay Overlay showcase
inspired by _Super Meat Boy_, _Celeste_, and _Trackmania_.

Climb **12 handcrafted, deterministic rooms** (`17×9` grid). Reach the exit `E` in every
room to win; you have **30 lives** for the run, and the 30th death is game over. Every
single attempt—deaths, retries, and clears—is automatically recorded into
`id-replay-overlay`'s bounded `Overlay.Timeline` with exact frame traces and death
markers, then replayed concurrently as synchronized ghosts directly inside the game or
exported as ID-graph JSON for `pkgs/id-explorer/player/replay-overlay.mjs`.

The play view always shows a `GOAL:` line (what to do next, including after a win or
game over), a `DANGER:` line (what kills and what it costs), a next-tick danger warning
when a neighbouring cell turns lethal, and a verbatim buttons row:

`Buttons: [up] [left] [down] [right] [dash] [wait] [hint] [retry] [next] [overlay] [help]`

After a win or game over the row becomes
`Buttons: [rematch] [next] [retry] [overlay] [help] [wipe]`, and the overlay view shows
`Buttons: [play] [pause] [step -1] [step 1] [overlay] [help]`. Button labels work exactly
as typed, brackets included (`[dash]`, `[step 1]`), commands are case-insensitive, and
the text box and the `~` (Quake) terminal drive exactly the same commands. Empty,
unknown, malformed, or over-long input changes nothing and explains itself; `help`
lists every command in-game.

## Controls

### Movement & Actions (1 tick per move)

| Command | Aliases                        | Effect                                                        |
| ------- | ------------------------------ | ------------------------------------------------------------- |
| `left`  | `l`, `a`, `<`, `west`          | Move left 1 cell                                              |
| `right` | `r`, `d`, `>`, `east`          | Move right 1 cell                                             |
| `up`    | `u`, `w`, `jump`, `^`, `north` | Move up 1 cell                                                |
| `down`  | `s`, `v`, `south`              | Move down 1 cell                                              |
| `dash`  | `space`                        | Dash up to 2 cells in facing direction (consumes dash charge) |
| `wait`  | `.`                            | Hold position for 1 tick while saws & lasers advance          |

Bumping a wall still spends the tick (hazards move), and one attempt lasts at most
**99 ticks**—still being alive at the cap times the attempt out as a death. Moving
after clearing a room starts a replay attempt in that room (progress kept) and says so.

### Course Navigation

| Command                       | Effect                                                                                                                                                                                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `room <1-12>`                 | Jump to an **unlocked** room (rooms unlock in order; locked rooms explain what to clear first; each room keeps its own replay timeline)                                                                                                                       |
| `retry` / `reset` / `restart` | Restart the current room at `@` with full dash & crystals. Cleared rooms, bests, ghosts and the seed are preserved. Abandoning a live attempt records it as a failed ghost and costs 5 score, so retrying a tick before a hazard cannot farm a flawless grade |
| `next`                        | Advance to the next room if unlocked; after a win or game over, start the next (harder) run                                                                                                                                                                   |
| `rematch` / `again`           | After a win or game over only: start the next run (seed advances, death penalty escalates—Run 2 deaths cost 20, Run 3 cost 30, …). Mid-run it explains itself and changes nothing                                                                             |
| `hint` (`?`)                  | Exit direction/distance, par and tick, dash state, neighbouring hazards, and the safest next step. Costs 5 score, capped at 24 per run, and is recorded so restoring a save cannot refund it                                                                  |
| `score` / `status`            | Run, score, grade, lives, deaths/aborts/hints and their costs                                                                                                                                                                                                 |
| `help` / `commands`           | Every command and its exact form                                                                                                                                                                                                                              |
| `wipe confirm`                | The only full erase: fresh Run 1, seed preserved. Bare `wipe` only warns and erases nothing. After game over, `retry`/`reset` instead starts a fresh same-seed run at the same run number                                                                     |

## Goal, Scoring & Grades

- **Win:** clear all 12 rooms. **Lose:** 30 deaths in one run (the view counts lives
  down; movement and `room` are then refused with an explanation until you rematch,
  retry/reset, study the overlay, or wipe).
- **Score:** 100 per cleared room, +50 if your best clear of that room is at or under
  par; minus the death penalty per death (10 on Run 1, +10 per rematch run), 5 per
  aborted attempt, and 5 per hint. The score floors at 0. Re-clearing a room can only
  improve its best time—it cannot farm points.
- **Grade:** S = all 12 cleared flawlessly (no deaths, aborts, or hints), A = all 12
  cleared, then B/C/D by rooms cleared (8+/4+/1+).

### Simultaneous Multi-Replay Overlay Playback

| Command                                    | Effect                                                                  |
| ------------------------------------------ | ----------------------------------------------------------------------- |
| `overlay`                                  | Toggle simultaneous multi-ghost overlay view on/off                     |
| `play`                                     | Start/resume overlay playback and show overlay view                     |
| `pause`                                    | Pause overlay playback at the current playhead tick                     |
| `speed <25\|50\|100\|200\|400\|800\|1600>` | Set playback speed in hundredths (`25` = `0.25x` .. `1600` = `16.00x`)  |
| `step <n>`                                 | Step playhead by signed integer ticks (e.g. `step 1`, `step -2`)        |
| `scrub <tick>`                             | Jump playhead directly to `<tick>` clamped to `[0, duration]`           |
| `filter <all\|last25\|winners\|failures>`  | Filter displayed ghosts and failure markers                             |
| `loop <on\|off>`                           | Toggle looping playback when reaching timeline duration                 |
| `tick`                                     | Advance a playing overlay by one step (explains itself when off/paused) |

Overlay commands report empty timelines, already-playing/paused state, and any
clamping of `step`/`scrub` to the timeline range; invalid speeds, filters, and loop
modes echo the bad value and leave the setting unchanged.

In `roc-stdio`, enter `records` to print the current JSON export payload.

## Tiles & Hazards

| Symbol     | Meaning                                                                   |
| ---------- | ------------------------------------------------------------------------- |
| `@`        | Player / room start                                                       |
| `E`        | Exit gate (clears the room)                                               |
| `#`        | Solid wall                                                                |
| `^`        | Spikes (instant death, cause: `"spike"`)                                  |
| `S`        | Moving saw (deterministic oscillation, cause: `"saw"`)                    |
| `\|` / `:` | Timed laser beam (active `\|` kills with `"laser"`, inactive `:` is safe) |
| `B`        | Bounce pad (launches 2 cells upward and refreshes dash)                   |
| `*`        | Dash crystal (refreshes dash charge; respawns on retry/death)             |

Overlay glyphs: `G` active ghost, `W` waiting ghost, `C` cleared ghost, `X` failed ghost
(or death marker `x` for earlier deaths), `2`–`9` / `+` when multiple ghosts share a cell.

## Rooms

1. **First Spark** (par 20) — Spikes & dash crystal introduction
2. **Twin Spikes** (par 22) — Staggered spike teeth & tight corridors
3. **Saw Mill** (par 20) — Opposing vertical patrolling saws
4. **Spring Vault** (par 17) — Bounce pads vaulting spike pits
5. **Pulse Gates** (par 18) — Rhythmic timed laser barriers
6. **Crystal Dash** (par 16) — Chained dash crystals past saws & laser
7. **Pendulum Hall** (par 22) — Crossing horizontal and vertical saws
8. **Ricochet Shaft** (par 22) — Bounce shaft through twin pulse lasers
9. **Laser Lattice** (par 20) — Syncopated 4-laser corridor with safe pockets
10. **Saw Canyon** (par 22) — Paired canyon saws & bounce escapes
11. **Spire Ascent** (par 26) — Multi-hazard vertical climb
12. **Apex Echo** (par 14) — Full gauntlet combining every hazard

## ID-Graph Export (`records`)

`Game.program.records` emits compact JSON containing:

- `app_id`, `room`, `roomName`, `par`, `attempts`, `deaths`, `run`, `livesLeft`, `maxDeaths`, `aborts`, `hintsUsed`, `clearedRooms`, `clearedCount`, `totalRooms`, `score`
- Overlay controller state: `overlayFilter`, `overlaySpeedX100`, `overlayTick`, `overlayPlaying`, `overlayLoop`
- `overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`, directly consumable by `pkgs/id-explorer/player/replay-overlay.mjs`
- `app_result`: standard `completion` record with `app_id`, `result_kind`, `players`, `score`, `outcome`, and `summary`

## Snapshot / Restore

Snapshots are a deterministic replay tape: `ES2|<seed>|<run>|<canonical commands>`.
Legacy `ES1|<seed>|<commands>` saves still restore (run defaults to 1), including a
legacy tape with more than 30 deaths, which now ends at game over mid-tape instead of
being rejected. Every previously recorded command still records the same canonical
token, so old tapes replay to the same history; tampered tapes are rejected.

## Verification

```bash
roc check program/main.roc
roc check web/main.roc
roc check stdio/main.roc
roc test game/main.roc
# From the repository root:
python3 -I pkgs/id/scripts/roc_app_census.py --check --app echo-spire
```

## Platforms & Capabilities

Declared in [`app.toml`](app.toml) (`id = "echo-spire"`, `name = "Echo Spire"`, `version = "0.1.0"`, `primary_genre = "precision-platformer"`, `genres = ["precision-platformer", "arcade", "replay-overlay"]`, `topics = ["arcade"]`, `tags = ["speedrun", "ghost-race", "precision"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and [`game/Game.roc`](game/Game.roc):

- **Web interface:** `mode = "adapter"`, `route = "/echo-spire"`, `wasm_bundle = "web/echo-spire-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Capabilities & tests:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`app.toml:23-24`, reflecting the pure ID-graph `id.replay-overlay/v1` projection in `records`; `wants = |_m| "{}"` at `game/Game.roc:1724-1725` and 35 inline `expect` checks in `game/Game.roc`)
- **Build scripts:** `program/build.sh`, `web/build.sh`, `stdio/build.sh`

Arrows (`^<v>`) move, `hint` (5 score, cap 24/run) reports exit direction/distance, par, dash state, neighbouring hazards and the safest next step, and the view shows run/score/grade/lives, `GOAL:` and `DANGER:` lines, a next-tick danger warning, and the verbatim `Buttons: [up] [left] [down] [right] [dash] [wait] [hint] [retry] [next] [overlay] [help]` row (labels work exactly as typed, case-insensitively, in the text box and `~` terminal alike). The inline `expect` checks play a full 12-room win and a 30-death loss to completion, plus the button, rejection-feedback, hint/abort-stakes, reset-vs-wipe, and legacy-save behaviours above.

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc)):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program` at `game/Game.roc:80`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc)):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program` at `game/Game.roc:80`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc)):** wraps `Game.stdio_program` (`game/Game.roc:87-91`) with `records` inspection (`stdio/main.roc:10-29`) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) for the native `x64musl`/`arm64musl` 3-callback host [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability contract ([`game/Game.roc`](game/Game.roc), lines `1724-1725`):** returns `wants = |_m| "{}"` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = ["graph", "graph.read"]`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` apps are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/echo-spire/app.toml`, `game/Game.roc` (2,379 lines, 35 inline `expect` checks at `L1928-2370`), and platform build scripts (`base_sha` `38c583add2be8e7aa3b288a56cf6fa34f157e4fe`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                                   |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `[app] id`                                  | `"echo-spire"`                                                                                            | `game/Game.roc:1778,1786` (`"app_id":"echo-spire"` in `records`)                                             |
| `[app] name` / `version`                    | `"Echo Spire"` / `"0.1.0"`                                                                                | `README.md` title & manifest metadata                                                                        |
| `[app] primary_genre` / `genres`            | `"precision-platformer"` / `["precision-platformer", "arcade", "replay-overlay"]`                         | `topics = ["arcade"]`, `tags = ["speedrun", "ghost-race", "precision"]`                                      |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc:10` (`Game.program`, `game/Game.roc:80`) & `program/build.sh` (`scripts/build-midway.sh`)  |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/echo-spire"`                                                                             | `web/main.roc:10` (`Game.program`) & `web/build.sh`                                                          |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:10-29` (`Game.stdio_program` + `records`)                |
| `[platforms] default_surface` / `line_mode` | `"text"` / `true`                                                                                         | `game/Game.roc:1721-1722` (`layout`) & `stdio/build.sh`                                                      |
| `[platforms] wasm_bundle`                   | `"web/echo-spire-web.wasm"`                                                                               | `web/build.sh` (`scripts/build-midway.sh`)                                                                   |
| `[platforms] purity` / `permissions`        | `"pure"` / `["graph", "graph.read"]`                                                                      | `game/Game.roc:1724-1725` (`wants = \|_m\| "{}"`; pure `id.replay-overlay/v1` graph projection in `records`) |
