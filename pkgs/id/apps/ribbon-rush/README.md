# Ribbon Rush

Guide your growing ribbon across three escalating neon stages while dodging your own tail, rock barriers, patrolling hazards, and pursuit AI. Stages unlock in order — there is no stage-skip — and clearing all three wins the run.

Every view shows a `GOAL:` line (fruit target, stage, grade on completion), a `DANGER:` line (wall/rock/hazard/ribbon ahead, adjacent hazard, low time, last life, shield), and a state-aware `Buttons: [...]` row. Every bracketed button label works exactly as typed — case-insensitive, with or without the brackets (e.g. `[Hint]`, `hint`, and `T` all work) — in the text box and the Quake terminal alike. Rejected inputs never fail silently: they set a visible `Notice:` explaining why, without consuming a turn.

## Stages

| Stage | Name | Fruits | Turns | Hazards |
| --- | --- | --- | --- | --- |
| 1 | Garden Grid | 6 | 60 | 4 rocks, rail beetle (`!`, mirrored on Hard) |
| 2 | Rail Crossing | 6 | 68 | Bunker rocks, rail beetle (`!`), vertical sentinel (`S`) |
| 3 | Neon Gauntlet | 7 | 76 | Fortress pillars, rail beetle (`!`), sentinel (`S`), Stalker pursuit AI (`K`) |

## Controls and tactics

| Key | Action |
| --- | --- |
| `WASD` / Arrow keys / `Up` `Down` `Left` `Right` | Steer one tile (border bumps and reversals into your tail are refused with a notice and cost no time; coasting into a wall on the clock costs a life) |
| `X` / `Shed` | One-shot Shed: drops entire tail to allow a 180° reversal (refilled by Golden Bonus Star `$`; refused with a notice when spent or when the tail is already empty) |
| `E` / `Dash` | Dash Boost: spends 2 tail segments to surge 2 tiles forward and phase past mid-tile hazards (4-turn cooldown; cooldown/short-tail/blocked dashes are refused with a notice) |
| `T` / `Hint` | Hint: suggests a safe step toward the fruit. Costs 25 points, max 3 per stage, never advances the clock |
| `P` / `Esc` / `Pause` / `Resume` | Toggle Pause (freezes clock subscription and ticks) |
| `H` / `?` / `Help` | Toggle boxed Help & Legend overlay (`Esc`, `Enter`, or `Space` closes help first) |
| `V` / `Skill` | Cycle skill before first move: Easy (`600` ms), Normal (`420` ms), Hard (`300` ms); locked once the run starts |
| `N` / `Next` / `Enter` / `Space` | Advance to the next stage after clearing Stage 1 or 2; on the final clear, `Enter`/`Space` starts a new run |
| `Enter` / `Space` (after a loss) | Retry the current stage, keeping seed and skill |
| `R` / `Reset` / `Restart` | Restart the current stage at any time, keeping seed and skill; score resets so retrying cannot farm carried points |

Each ordinary move frees the oldest tail tip. Eating a fruit (`*`) grows your tail and builds your combo chain (`Combo xN`). After fruit 3 on each stage, a Golden Bonus Star (`$`) spawns briefly for `+150` points and refills your shed. All hazards telegraph their next cell with `+`. Near-miss grazes reward `+10` style points on Stages 2–3 or during a dash, capped at 10 scoring grazes per stage and never paid while invulnerable, so oscillating next to a hazard cannot farm score.

Scoring: `100` per fruit, combo/dash/graze/bonus-star points, and a clear bonus of `120` (Normal) plus unused turns and `+30` for an unused shed; Hard pays `+100` more clear bonus and Easy `100` less, and each hint deducts `25`. Stage 1 preserves the classic Normal formula (seed-zero route scores `781`). Clearing a stage carries the score forward and adds `+1` life. Letter grades: clear grades scale with stage (`S`/`A`/`B`/`C` at `850`/`750`/`650` × stage points; the classic `781` clear is an `A`), a loss one fruit short grades `D`, otherwise `F`.

## Records, audio, and scenes

`records` is JSON-encoded with `RocJson` and emits:
- `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `turns`, `stage`, `lives`, `combo`, `grazes`, `hints`, `grade`, `paused`, `app_result`
- `cues` and `audio_cues` event arrays (`start`, `move`, `fruit`, `combo`, `bonus`, `shed`, `dash`, `graze`, `hurt`, `win`, `loss`, `pause`, `resume`, `help`, `hint`, `reject`)
- `mml` and `music` (`theme: "synthwave"`, multi-bar chiptune scaling tempo/intensity across stages and urgency, `boss: true` on Stage 3)
- `scene` (declarative `theme: "dusk"` 11×9 tilemap, player, tail segments, fruit/bonus pickups, hazard entities, next-turn telegraph beams, and burst particles compatible with `scene-canvas.mjs`)

Snapshots keep legacy `RR1` replay compatibility for classic Stage 1 saves (successful moves clear any notice, so recorded paths replay exactly) and emit bounded, overflow-safe `RR2` JSON snapshots for full multi-stage state. `RR2` gained additive `hints`/`notice` fields; older `RR2` saves without them restore with defaults. Restore clamps out-of-range fields, rejects >18-digit/negative numbers without trapping, sanitizes paths/cues/notices, caps `bonus_pts` at `5000`, sanitizes live heads/tails/bonus/stalker out of rocks, and coerces inconsistent phases to live play — a claimed `won` without the fruit or `lost` with lives and time left is downgraded, and `lives == 0` coerces to `phase = "lost"`. (`RR2` is unsigned, so restore bounds forgery to consistent states rather than eliminating it.)

## Hosts and checks

`app.toml` registers `id = "ribbon-rush"` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/ribbon-rush"`) for `roc-world`, `roc-web-wasm`, and `roc-stdio`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/ribbon-rush-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]`.

`wants` subscribes to `time.tick` (`600` / `420` / `300` ms) only when `turns > 0 and phase == "in_progress" and !paused and !show_help`.

From `pkgs/id/apps/ribbon-rush`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
