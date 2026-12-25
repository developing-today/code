# Rain Diver

**GOAL:** Dive down three escalating storm-swept clock tower shafts and reach the drain (`=`) before the flood beat seals it, holding at least one gust (`^`) for a soft landing. Clearing Stage 3 does not end the game: **Next Loop** starts a harder storm (flood up to 8 beats sooner, clock faster, landing bonus richer) with your score carried over.

## Stages

| Stage | Name | Depth | Flood beat (loop 1) | Hazards & waves |
| --- | --- | --- | --- | --- |
| 1 | Bell Shaft | 30 | 24 | Updrafts (`^`), grates (`#`), off-center Brass Bells (`B`, `+60`) |
| 2 | Squall Spire | 36 | 28 | Crosswind waves, swinging Pendulum (`P`), homing Rain Wisp AI (`W`) |
| 3 | Maelstrom Core | 42 | 32 | Surge waves, dual Pendulums (`P`), Rain Wisp AI (`W`), telegraphed Lightning (`+`/`!`), Crown Relic (`$`, `+150`) |

Each loop subtracts 2 from every flood beat (capped at −8) and 40 ms from the clock (floor 260 ms). Reaching the drain exactly on the flood beat is a clutch landing, not a flood-out.

## Scoring and grades

Score is `10×depth + 25×gusts held + 10×gusts caught + bells/combo/carry + landing bonus − 25×hints`. The soft-landing bonus pays per flood beat to spare: Easy 3, Normal 5, Hard 8, plus 1 per extra loop. On Stages 2–3, chaining `S`/`X` builds a combo (max ×6) that **banks `15×combo` only when the chain collects a gust** — holding dive forever cannot farm points.

Every finished stage is graded on points earned that stage (score minus carry-in) against 10-per-depth par: **S** ≥130%, **A** ≥110%, **B** ≥90%, **C** ≥70%, else **D**. A rough (gustless) landing caps at B; a crash or flood-out is an **F**. Retry a cleared stage to chase a better grade, or take Next/Next Loop and keep the carry.

## Controls and tactics

The view declares state-aware buttons verbatim, e.g. `Buttons: [A] [D] [W] [S] [X] [Hint] [Pause] [Skill] [Stage 1] [Stage 2] [Stage 3] [Help] [Restart]` on a fresh run, `[Next] [Retry] [Help] [Restart]` after a landing, `[Next Loop] …` after a grand clear, and `[Retry] [Help] [Restart]` after a crash/flood. Every label works typed exactly as shown — case-insensitive, bracketed or bare — in a text box or terminal, alongside arrows/WASD and word aliases (`left`, `dive`, `gust`, `hint`, …).

| Key | Action |
| --- | --- |
| `A` / `D` / Left / Right | Move one lane left or right and drop one row (counters crosswind) |
| `W` / Up / Enter / Space | Drift down one row (also the default on idle beat) |
| `S` / Down | Power dive straight down two rows (builds combo on Stages 2–3) |
| `X` | Gust Blast: spend a gust to smash three rows through `#` grates and hazards (fizzles with a notice if no gust is held) |
| `I` / `Hint` | Simulate every move one beat and name the best survivor: −25 pts, max 3 per stage, free refusal while moves are queued or at cap |
| `P` / `Esc` | Toggle Pause (freezes clock subscription and ticks) |
| `H` / `?` | Toggle boxed Help & Legend overlay (`Close`, `Esc`, `Enter`, or `Space` closes help first) |
| `V` / `Skill` | Cycle skill on a fresh run: Easy (`650` ms), Normal (`510` ms), Hard (`380` ms) |
| `1` / `2` / `3` | Jump directly to a stage on a fresh run |
| `N` / `Next` / Enter / Space | Advance to the next stage after landing; after Stage 3, start the next harder loop |
| `T` / `Retry` | Retry the current stage after a landing, crash, or flood — stage, skill, loop, carry, and hint count preserved |
| `R` / `Restart` / `reset` | Restart the run from Stage 1, preserving seed and skill (works mid-dive, paused, and in help) |

Inputs queue three deep between beats so quick steering plays smoothly instead of dropping; a fourth move is refused with a notice. Holding a gust cushions one grate, pendulum, wisp, or lightning hit instead of ending the dive (only an `X` blast is immune for the whole beat). Nothing is silent: locked skill/stage/next/retry, unknown commands, queue-full, X-with-no-gust, shaft-edge bumps, full-gust updrafts, and out-of-turn pause/resume all explain themselves in a `Notice:` line, and `DANGER:` warnings flag a grate, lightning, wisp, or pendulum in your lane and the flood's final three beats. Stage 1 preserves the classic seed-zero route `s.s.s.x.s.s.s.x.s.s.x.s.s.s.`, collecting four gusts and spending three to land on beat 14 with `415` points (grade S).

## Records, audio, and scenes

`records` is JSON-encoded with `RocJson` and emits:
- `depth`, `gusts`, `ticks`, `score`, `stage`, `wave`, `difficulty`, `combo`, `loop`, `hints`, `grade`, `notice`, `paused`, `app_result`
- `cues` and `audio_cues` event arrays (`start`, `dive`, `gust`, `collect`, `bell`, `combo`, `cushion`, `wave`, `win`, `loss`, `pause`, `resume`, `help`, `hint`)
- `mml` and `music` (`theme: "arcade"`, multi-bar chiptune scaling tempo/intensity across stages and flood urgency, `boss: true` on Stage 3)
- `scene` (declarative `theme: "tide"` 9×9 windowed shaft tilemap, diver entity, updrafts, bells/relics, pendulums, wisp AI, rising floodwater & lightning beams, and burst particles compatible with `scene-canvas.mjs`)

Snapshots preserve legacy `R1` and `R2` replay compatibility for classic Stage 1 dives (emitted only when loop/hints/carry/notice are at their defaults) and emit bounded, overflow-safe `R3` JSON snapshots for multi-stage state (clamping fields, rejecting >18-digit/negative values without trapping, sanitizing `pending`/`tape`/`cues`/`notice`, and enforcing flood completion when `ticks >= flood_limit`). The R3 fields `loop`, `hints`, `carry_pts`, and `notice` are additive: older R3 snapshots restore with loop 1, no hints, carry taken from `bonus_pts`, and no notice.

## Platforms and manifest

Declared in `app.toml` (`id = "rain-diver"`, `name = "Rain Diver"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/rain-diver`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/rain-diver-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** returns `"{}"` when `phase != "in_progress" or paused or show_help or (ticks == 0 and pending == "")`, and `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` while active (`650` / `510` / `380` ms by skill, faster in later loops).

## Build and test

From `pkgs/id/apps/rain-diver`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
