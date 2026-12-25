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

`Buttons: [up] [left] [down] [right] [dash] [wait] [hint] [overlay] [help]` at spawn. The row is state-aware: `[retry]` appears once an attempt is live (or a room is cleared), `[next]` only when the next room is unlocked, `[dash]` hides when the charge is spent, and `[hint]` hides at the lifetime cap

After a win or game over the row becomes
`Buttons: [rematch] [retry] [overlay] [help] [wipe confirm]`, and the overlay view shows only the applicable transport buttons (e.g. `Buttons: [play] [step 1] [overlay] [help]` at tick 0, `[pause]` while playing, no step past either end). Button labels work exactly
as typed, brackets included (`[dash]`, `[step 1]`), commands are case-insensitive, and
the text box and the `~` (Quake) terminal drive exactly the same commands. Empty,
unknown, malformed, wrong-state, or over-long input changes nothing (beyond the notice) and answers with a loud `ERROR:` explanation; `help`
lists every command in-game.

## Controls

### Movement & Actions (1 tick per move)

| Command | Aliases                    | Effect                                                        |
| ------- | -------------------------- | ------------------------------------------------------------- |
| `left`  | `l`, `a`, `<`, `west`      | Move left 1 cell                                              |
| `right` | `r`, `d`, `>`, `east`      | Move right 1 cell                                             |
| `up`    | `u`, `w`, `jump`, `^`, `north` | Move up 1 cell                                            |
| `down`  | `s`, `v`, `south`          | Move down 1 cell                                              |
| `dash`  | `space`                    | Dash up to 2 cells in facing direction (consumes dash charge) |
| `wait`  | `.`                        | Hold position for 1 tick while saws & lasers advance          |

Bumping a wall still spends the tick (hazards move), and one attempt lasts at most
**99 ticks**—still being alive at the cap times the attempt out as a death. Moving
after clearing a room starts a replay attempt in that room (progress kept) and says so.

### Course Navigation

| Command          | Effect                                                                                    |
| ---------------- | ----------------------------------------------------------------------------------------- |
| `room <1-12>`    | Jump to an **unlocked** room (rooms unlock in order; locked rooms explain what to clear first; each room keeps its own replay timeline) |
| `retry` / `reset` / `restart` | Restart the current room at `@` with full dash & crystals. Cleared rooms, bests, ghosts and the seed are preserved. Every restart is counted and charged escalating lifetime debt (5, 6, 7, …); abandoning a live attempt also records it as a failed ghost and adds 5 debt, so retrying a tick before a hazard cannot farm a flawless grade. After game over it starts a fresh same-seed run, still charged, with debt carried |
| `next`           | Advance to the next room if unlocked; after a win, start the next (harder) run; after game over, retry the same run at the same death cost (charged) |
| `rematch` / `again` | After a win only: start the next run (seed advances, death penalty escalates—Run 2 deaths cost 20, Run 3 cost 30, …). After game over: retry the same run at the same death cost, counted/charged as a restart. Lifetime debt/hints/aborts carry either way. Mid-run it is an `ERROR:` and changes nothing |
| `hint` (`?`)     | Exit direction/distance, par and tick, dash state, and neighbouring hazards — never a route or safest step. Debt escalates 5, 6, 7, … by lifetime use, capped at 24 hints for the save's lifetime, survives wipe/rematch, and is recorded so restoring a save cannot refund it |
| `score` / `status` | Run, score, grade, lives, deaths/aborts/hints and their costs                              |
| `help` / `commands` | Every command and its exact form                                                        |
| `wipe confirm`   | The only progress erase: fresh Run 1, seed preserved, but lifetime debt/hints/aborts/restarts survive and the wipe itself is charged (restart charge + 20). Bare `wipe` is an `ERROR:` and erases nothing |

## Goal, Scoring & Grades

- **Win:** clear all 12 rooms. **Lose:** 30 deaths in one run (the view counts lives
  down; movement and `room` are then refused with an explanation until you rematch,
  retry/reset, study the overlay, or wipe).
- **Score:** 100 per cleared room, +50 if your best clear of that room is at or under
  par; minus the death penalty per death this run (10 on Run 1, +10 per won rematch
  run) and minus lifetime **debt** (escalating hint/restart charges, 5 per aborted
  attempt, wipe charge). Debt survives wipe, rematch, retry-after-loss, and
  save/restore, so penalties cannot be shed. The score floors at 0. Re-clearing a
  room can only improve its best time—it cannot farm points.
- **Grade:** S = all 12 cleared with no deaths this run and zero lifetime debt,
  A = all 12 cleared, then B/C/D by rooms cleared (8+/4+/1+); a loss is always **F**,
  however many rooms were cleared before the 30th death.

### Simultaneous Multi-Replay Overlay Playback

| Command                                    | Effect                                                                 |
| ------------------------------------------ | ---------------------------------------------------------------------- |
| `overlay`                                  | Toggle simultaneous multi-ghost overlay view on/off                    |
| `play`                                     | Start/resume overlay playback and show overlay view                    |
| `pause`                                    | Pause overlay playback at the current playhead tick                    |
| `speed <25\|50\|100\|200\|400\|800\|1600>` | Set playback speed in hundredths (`25` = `0.25x` .. `1600` = `16.00x`) |
| `step <n>`                                 | Step playhead by signed integer ticks (e.g. `step 1`, `step -2`)       |
| `scrub <tick>`                             | Jump playhead directly to `<tick>` clamped to `[0, duration]`          |
| `filter <all\|last25\|winners\|failures>`  | Filter displayed ghosts and failure markers                            |
| `loop <on\|off>`                           | Toggle looping playback when reaching timeline duration                |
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

- `app_id`, `room`, `roomName`, `par`, `attempts`, `deaths`, `run`, `livesLeft`, `maxDeaths`, `aborts`, `hintsUsed`, `debt`, `restarts`, `clearedRooms`, `clearedCount`, `totalRooms`, `score`
- Overlay controller state: `overlayFilter`, `overlaySpeedX100`, `overlayTick`, `overlayPlaying`, `overlayLoop`
- `overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`, directly consumable by `pkgs/id-explorer/player/replay-overlay.mjs`
- `app_result`: standard `completion` record with `app_id`, `result_kind`, `players`, `score`, `outcome`, and `summary`

## Snapshot / Restore

Snapshots are a deterministic replay tape:
`ES3|<seed>|<run>|<debt>|<hints>|<aborts>|<restarts>|<canonical commands>`, carrying
lifetime debt totals so save/restore cannot shed penalties. Legacy
`ES2|<seed>|<run>|<commands>` and `ES1|<seed>|<commands>` saves still restore (ES1 run
defaults to 1; debt is whatever the tape accrues on replay), including a legacy tape
with more than 30 deaths, which now ends at game over mid-tape instead of being
rejected. Forged ES3 totals are bounded to reachable ranges (run 1–99, hints ≤ 24,
debt at least the minimum the counts imply) or rejected. Every previously recorded
command still records the same canonical token, so old tapes replay to the same
history; tampered tapes are rejected.

## Verification

```bash
roc check program/main.roc
roc check web/main.roc
roc check stdio/main.roc
roc test game/main.roc
```

## Platforms & Capabilities

Declared in `app.toml` (`id = "echo-spire"`, `version = "0.1.0"`, `primary_genre = "precision-platformer"`, `genres = ["precision-platformer", "arcade", "replay-overlay"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `game/Game.roc`:

- **Web interface:** `mode = "adapter"`, `route = "/echo-spire"`, `wasm_bundle = "web/echo-spire-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`
- **Capabilities & tests:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`wants = |_m| "{}"` and 35 inline `expect` checks in `game/Game.roc`)
- **Build script:** `web/build.sh`

Arrows (`^<v>`) move, `hint` (escalating lifetime debt, cap 24) reports exit direction/distance, par, dash state and neighbouring hazards but never a route, and the view shows run/score/grade/lives/debt/restarts, `GOAL:` and `DANGER:` lines, a next-tick danger warning, and a state-aware verbatim `Buttons:` row (labels work exactly as typed, case-insensitively, in the text box and `~` terminal alike; spent/invalid labels hide). The inline `expect` checks play a full 12-room win and a 30-death loss (grade F) to completion, plus state-aware buttons, junk-input zero-change, lifetime-debt survival across wipe/rematch/restore, forged-save bounds, and legacy-save behaviours above.
