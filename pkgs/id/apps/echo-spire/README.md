# Echo Spire

A pure Roc precision hazard course and Simultaneous Multi-Replay Overlay showcase
inspired by _Super Meat Boy_, _Celeste_, and _Trackmania_.

Climb **12 handcrafted, deterministic rooms** (`17×9` grid). Every single attempt—deaths,
retries, and clears—is automatically recorded into `id-replay-overlay`'s bounded
`Overlay.Timeline` with exact frame traces and death markers, then replayed concurrently
as synchronized ghosts directly inside the game or exported as ID-graph JSON for
`pkgs/id-explorer/player/replay-overlay.mjs`.

## Controls

### Movement & Actions (1 tick per move)

| Command | Aliases          | Effect                                                        |
| ------- | ---------------- | ------------------------------------------------------------- |
| `left`  | `l`, `a`         | Move left 1 cell                                              |
| `right` | `r`, `d`         | Move right 1 cell                                             |
| `up`    | `u`, `w`, `jump` | Move up 1 cell                                                |
| `down`  | `s`              | Move down 1 cell                                              |
| `dash`  | `space`          | Dash up to 2 cells in facing direction (consumes dash charge) |
| `wait`  | `.`              | Hold position for 1 tick while saws & lasers advance          |

### Course Navigation

| Command       | Effect                                                                       |
| ------------- | ---------------------------------------------------------------------------- |
| `room <1-12>` | Jump directly to room 1–12 (each room keeps its own replay timeline)         |
| `retry`       | Commit active progress (if any) and respawn at `@` with full dash & crystals |
| `next`        | Advance to the next room (capped at 12)                                      |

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

- `app_id`, `room`, `roomName`, `par`, `attempts`, `deaths`, `clearedRooms`, `clearedCount`, `totalRooms`
- Overlay controller state: `overlayFilter`, `overlaySpeedX100`, `overlayTick`, `overlayPlaying`, `overlayLoop`
- `overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`, directly consumable by `pkgs/id-explorer/player/replay-overlay.mjs`
- `app_result`: standard `completion` record with `app_id`, `result_kind`, `players`, `score`, `outcome`, and `summary`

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
- **Capabilities & tests:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and 18 inline `expect` checks in `game/Game.roc`)
- **Build script:** `web/build.sh`

Arrows (`^<v>`) move, `hint` reports exit direction/distance, par, dash state and neighbouring hazards, and the view shows a live grade (S/A/B/C/D by rooms cleared), a next-tick danger line, and a `[dash] [wait] [hint] [retry] [next]` button row.
