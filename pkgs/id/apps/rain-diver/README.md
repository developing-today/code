# Rain Diver

**GOAL:** Dive down three escalating storm-swept clock tower shafts and reach the drain (`=`) before the flood beat seals it, holding at least one gust (`^`) for a soft landing. Clearing Stage 3 does not end the game: **Next Loop** starts a harder storm (flood up to 8 beats sooner, clock faster, landing bonus richer) with your score carried over.

## Stages

| Stage | Name           | Depth | Flood beat (loop 1) | Hazards & waves                                                                                                   |
| ----- | -------------- | ----- | ------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 1     | Bell Shaft     | 30    | 24                  | Updrafts (`^`), grates (`#`), off-center Brass Bells (`B`, `+60`)                                                 |
| 2     | Squall Spire   | 36    | 28                  | Crosswind waves, swinging Pendulum (`P`), homing Rain Wisp AI (`W`)                                               |
| 3     | Maelstrom Core | 42    | 32                  | Surge waves, dual Pendulums (`P`), Rain Wisp AI (`W`), telegraphed Lightning (`+`/`!`), Crown Relic (`$`, `+150`) |

Each loop subtracts 2 from every flood beat (capped at −8) and 40 ms from the clock (floor 260 ms); the per-beat landing-bonus loop increment caps at +4 so endless loops cannot inflate score. Reaching the drain exactly on the flood beat is a clutch landing, not a flood-out.

## Scoring and grades

Score is `10×depth + 25×gusts held + 10×gusts caught + bells/combo/carry + landing bonus − 25×hints − hint debt`. The view always shows labelled `GOAL:`, `SCORE:`, `GRADE:` (`-` mid-dive, S–D on a landing, F on a crash/flood), and `DANGER:` lines. The soft-landing bonus pays per flood beat to spare: Easy 3, Normal 5, Hard 8, plus 1 per extra loop. On Stages 2–3, chaining `S`/`X` builds a combo (max ×6) that **banks `15×combo` only when the chain collects a gust** — holding dive forever cannot farm points.

Every finished stage is graded on points earned that stage (score minus carry-in) against 10-per-depth par: **S** ≥130%, **A** ≥110%, **B** ≥90%, **C** ≥70%, else **D**. A rough (gustless) landing caps at B; a crash or flood-out is an **F**. Retry a cleared stage to chase a better grade, or take Next/Next Loop and keep the carry.

## Controls and tactics

The view declares state-aware buttons verbatim, e.g. `Buttons: [A] [D] [W] [S] [Hint] [Pause] [Skill] [Stage 1] [Stage 2] [Stage 3] [Help] [Restart]` on a fresh run (`[X]` appears only while a gust is held to spend; `[Hint]` disappears while moves are queued, at the hint cap, or while a hint is already shown — no dead buttons), `[Next] [Retry] [Help] [Restart]` after a landing, `[Next Loop] …` after a grand clear, and `[Retry] [Help] [Restart]` after a crash/flood. Every label works typed exactly as shown — case-insensitive, bracketed or bare — in a text box or terminal, alongside arrows/WASD and word aliases (`left`, `dive`, `gust`, `hint`, …).

| Key                          | Action                                                                                                                                                                                                                                                                                                                       |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `A` / `D` / Left / Right     | Move one lane left or right and drop one row (counters crosswind)                                                                                                                                                                                                                                                            |
| `W` / Up / Enter / Space     | Drift down one row (also the default on idle beat)                                                                                                                                                                                                                                                                           |
| `S` / Down                   | Power dive straight down two rows (builds combo on Stages 2–3)                                                                                                                                                                                                                                                               |
| `X`                          | Gust Blast: spend a gust to smash three rows through `#` grates and hazards (fizzles with a notice if no gust is held)                                                                                                                                                                                                       |
| `I` / `Hint`                 | Simulate every move one beat and name the best survivor: −25 pts, max 3 per stage, free refusal while moves are queued, at cap, or when the same hint is already shown. Unpaid hint charges become **hint debt** (capped 300) that survives Restart and stage jumps and is charged in score, so hint knowledge is never free |
| `P` / `Esc`                  | Toggle Pause (freezes clock subscription and ticks)                                                                                                                                                                                                                                                                          |
| `H` / `?`                    | Toggle boxed Help & Legend overlay (`Close`, `Esc`, `Enter`, or `Space` closes help first)                                                                                                                                                                                                                                   |
| `V` / `Skill`                | Cycle skill on a fresh run: Easy (`650` ms), Normal (`510` ms), Hard (`380` ms)                                                                                                                                                                                                                                              |
| `1` / `2` / `3`              | Jump directly to a stage on a fresh run                                                                                                                                                                                                                                                                                      |
| `N` / `Next` / Enter / Space | Advance to the next stage after landing; after Stage 3, start the next harder loop                                                                                                                                                                                                                                           |
| `T` / `Retry`                | Retry the current stage after a landing, crash, or flood — stage, skill, loop, carry, hints, and hint debt preserved. After a crash/flood, Retry also grants **mercy**: flood +2 beats (does not stack, pays no landing bonus for the mercy beats)                                                                           |
| `R` / `Restart` / `reset`    | Restart the run from Stage 1, preserving seed and skill (works mid-dive, paused, and in help); score and mercy reset so Restart cannot farm, but hint debt survives                                                                                                                                                          |

Inputs queue three deep between beats so quick steering plays smoothly instead of dropping; a fourth move is refused with a notice. Holding a gust cushions one grate, pendulum, wisp, or lightning hit instead of ending the dive (only an `X` blast is immune for the whole beat). Junk or wrong-arity input (e.g. `a d`, `next please`, empty, over-long) is a loud `ERROR:` with zero game-state change — queued steering is preserved. Nothing else is silent either: locked skill/stage/next/retry, queue-full, X-with-no-gust, shaft-edge bumps, full-gust updrafts, and out-of-turn pause/resume all explain themselves in a `Notice:` line, and `DANGER:` warnings flag a grate, lightning, wisp, or pendulum in your lane and the flood's final three beats.

## Records, audio, and scenes

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L905-955`) is JSON-encoded with `RocJson` and emits 21 top-level keys:

| Group                    | Exact JSON Keys & Types (`game/Game.roc:905-955`)                                                                                                                                                                                                                                      |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dive & progression state | `depth` (number), `gusts` (number), `ticks` (number), `score` (number), `stage` (number), `wave` (number), `difficulty` (number), `combo` (number), `loop` (number), `hints` (number), `hint_debt` (number), `mercy` (number), `grade` (string), `notice` (string), `paused` (boolean) |
| Audio & cues             | `cues` (string[]), `audio_cues` (string[]), `mml` (string), `music` object (`theme: "arcade"`, `boss`: boolean `stage >= 3`, `intensity`: number, `mml`: string)                                                                                                                       |
| Declarative scene        | `scene` (`theme: "tide"` 9×9 windowed shaft tilemap, diver entity, updrafts, bells/relics, pendulums, wisp AI, rising floodwater & lightning beams, and burst particles compatible with `scene-canvas.mjs`)                                                                            |
| `app_result` object      | `app_id` (`"rain-diver"`), `result_kind` (`"completion"`), `players` (`["diver"]`), `outcome` (string `m.phase`), `score` (number), `summary` (`"Depth <d> S<stage>, <phase>"`)                                                                                                        |

Cue arrays emit event tags from `start`, `dive`, `gust`, `collect`, `bell`, `combo`, `cushion`, `wave`, `win`, `loss`, `pause`, `resume`, `help`, `hint`.

Snapshots (`snapshot` at `game/Game.roc:1125-1165`, `restore` at `game/Game.roc:1171-1213`) preserve legacy `R1` and `R2` replay compatibility (4–31 bytes) for classic Stage 1 dives (emitted only when loop/hints/hint-debt/mercy/carry/notice are at their defaults) and emit bounded, overflow-safe `R3` JSON snapshots (`<= 4096` bytes, 28 JSON keys with `v = 3`) for multi-stage state (clamping fields, rejecting >18-digit/negative values without trapping, sanitizing `pending`/`tape`/`cues`/`notice`, and enforcing flood completion when `ticks >= flood_limit`). Forged bounds are tightened: depth cannot outrun 3 rows/beat, held gusts cannot exceed gusts caught, a landing phase is honoured only at the drain with the required gust count, `bonus_pts` stays within carry + bounded stage earnings, bells must be real unique pickups, and the wisp cannot be parked off-shaft on Stages 2–3. The R3 fields `loop`, `hints`, `hint_debt`, `mercy`, `carry_pts`, and `notice` are additive: older R3 snapshots restore with loop 1, no hints or debt, no mercy, carry taken from `bonus_pts`, and no notice.

## Platforms and manifest

Declared in `app.toml` (`id = "rain-diver"`, `name = "Rain Diver"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/rain-diver`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/rain-diver-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc:707-713` returns `"{}"` when `phase != "in_progress" or paused or show_help or (ticks == 0 and pending == "")`, and `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` while active (`650` / `510` / `380` ms by skill, faster in later loops); `game/Game.roc` defines 44 inline `expect` checks.

## Build and test

From `pkgs/id/apps/rain-diver`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and `build-midway.sh` wrappers:

| Manifest Field                              | Declared Value                               | Source / Build Verification                                                                                                                    | Status  |
| :------------------------------------------ | :------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"rain-diver"` / `"Rain Diver"` / `"0.1.0"`  | Matches `app_id` `"rain-diver"` in `records` (`game/Game.roc:945`) and README title                                                            | Aligned |
| `[app].primary_genre` / `genres`            | `"arcade"` / `["arcade", "action"]`          | Matches arcade/action dive loop in `game/Game.roc`                                                                                             | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                 | `program/main.roc:2,10` binds `roc-world` platform to `Game.program` (`game/Game.roc:66`)                                                      | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/rain-diver"`  | Matches web adapter mount and `web/main.roc:2,10` (`Game.program`)                                                                             | Aligned |
| `[platforms].supported`                     | `["roc-world", "roc-web-wasm", "roc-stdio"]` | `program/`, `web/`, and `stdio/` (`stdio/main.roc:19` wraps `Inspect.stdio(Game.program)`) all present via `build-midway.sh`                   | Aligned |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                            | Text view with verbatim `Buttons:` row and line/key command input                                                                              | Aligned |
| `[platforms].wasm_bundle`                   | `"web/rain-diver-web.wasm"`                  | Built by `web/build.sh` delegating to `pkgs/id/scripts/build-midway.sh`                                                                        | Aligned |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.tick"]`                 | Matches `wants` (`game/Game.roc:707-713`) subscribing to `time.tick:<ms>` while active (`WANTS_PROTOCOL.md:46,267`); 44 inline `expect` checks | Aligned |
