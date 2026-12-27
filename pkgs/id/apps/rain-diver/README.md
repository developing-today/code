# Rain Diver

Dive down three escalating storm-swept clock tower shafts before rising floodwater seals the drain. Bring at least one gust (`^`) to cushion the landing.

## Stages

| Stage | Name | Depth | Flood beat | Hazards & waves |
| --- | --- | --- | --- | --- |
| 1 | Bell Shaft | 30 | 24 | Updrafts (`^`), grates (`#`), off-center Brass Bells (`B`, `+60`) |
| 2 | Squall Spire | 36 | 28 | Crosswind waves, swinging Pendulum (`P`), homing Rain Wisp AI (`W`) |
| 3 | Maelstrom Core | 42 | 32 | Surge waves, dual Pendulums (`P`), Rain Wisp AI (`W`), telegraphed Lightning (`+`/`!`), Crown Relic (`$`, `+150`) |

## Controls and tactics

| Key | Action |
| --- | --- |
| `A` / `D` / Left / Right | Move one lane left or right and drop one row (counters crosswind) |
| `W` / Up | Drift down one row (also the default on idle beat) |
| `S` / Down | Power dive straight down two rows (builds combo on Stages 2–3) |
| `X` | Gust Blast: spend a gust to smash three rows through `#` grates and hazards |
| `P` / `Esc` | Toggle Pause (freezes clock subscription and ticks) |
| `H` / `?` | Toggle boxed Help & Legend overlay (`Esc`, `Enter`, or `Space` closes help first) |
| `V` | Cycle skill before first dive: Easy (`650` ms), Normal (`510` ms), Hard (`380` ms) |
| `2` / `3` | Jump directly to Stage 2 or Stage 3 before the first dive |
| `N` / `Enter` / `Space` | Advance to the next stage after landing |
| `R` / `reset` | Restart Stage 1 with the same seed |

Inputs queue three deep between beats so quick steering plays smoothly instead of dropping. Holding a gust cushions a grate, pendulum, wisp, or lightning hit instead of ending the dive. Stage 1 preserves the classic seed-zero route `s.s.s.x.s.s.s.x.s.s.x.s.s.s.`, collecting four gusts and spending three to land on beat 14 with `415` points.

## Records, audio, and scenes

`records` is JSON-encoded with `RocJson` and emits:
- `depth`, `gusts`, `ticks`, `score`, `stage`, `wave`, `difficulty`, `combo`, `paused`, `app_result`
- `cues` and `audio_cues` event arrays (`start`, `dive`, `gust`, `collect`, `bell`, `combo`, `cushion`, `wave`, `win`, `loss`, `pause`, `resume`, `help`)
- `mml` and `music` (`theme: "arcade"`, multi-bar chiptune scaling tempo/intensity across stages and flood urgency, `boss: true` on Stage 3)
- `scene` (declarative `theme: "tide"` 9×9 windowed shaft tilemap, diver entity, updrafts, bells/relics, pendulums, wisp AI, rising floodwater & lightning beams, and burst particles compatible with `scene-canvas.mjs`)

Snapshots preserve legacy `R1` and `R2` replay compatibility for classic Stage 1 dives and emit bounded, overflow-safe `R3` JSON snapshots for multi-stage state (clamping fields, rejecting >18-digit/negative values without trapping, sanitizing `pending`/`tape`/`cues`, and enforcing flood completion when `ticks >= flood_limit`).

## Platforms and manifest

Declared in `app.toml` (`id = "rain-diver"`, `name = "Rain Diver"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/rain-diver`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/rain-diver-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** returns `"{}"` when `phase != "in_progress" or paused or show_help or (ticks == 0 and pending == "")`, and `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` while active (`650` / `510` / `380` ms).

## Build and test

From `pkgs/id/apps/rain-diver`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
