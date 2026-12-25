# Ribbon Rush

Guide your growing ribbon across three escalating neon stages while dodging your own tail, rock barriers, patrolling hazards, and pursuit AI.

## Stages

| Stage | Name | Fruits | Turns | Hazards |
| --- | --- | --- | --- | --- |
| 1 | Garden Grid | 6 | 60 | 4 rocks, rail beetle (`!`, mirrored on Hard) |
| 2 | Rail Crossing | 6 | 68 | Bunker rocks, rail beetle (`!`), vertical sentinel (`S`) |
| 3 | Neon Gauntlet | 7 | 76 | Fortress pillars, rail beetle (`!`), sentinel (`S`), Stalker pursuit AI (`K`) |

## Controls and tactics

| Key | Action |
| --- | --- |
| `WASD` / Arrow keys | Steer one tile (border bumps cost no time; reversals into tail are ignored unless shed) |
| `X` | One-shot Shed: drops entire tail to allow a 180° reversal (refilled by Golden Bonus Star `$`) |
| `E` | Dash Boost: spends 2 tail segments to surge 2 tiles forward and phase past mid-tile hazards (4-turn cooldown) |
| `P` / `Esc` | Toggle Pause (freezes clock subscription and ticks) |
| `H` / `?` | Toggle boxed Help & Legend overlay (`Esc`, `Enter`, or `Space` closes help first) |
| `V` | Cycle skill before first move: Easy (`600` ms), Normal (`420` ms), Hard (`300` ms) |
| `2` / `3` | Jump directly to Stage 2 or Stage 3 before the first move |
| `N` / `Enter` / `Space` | Advance to the next stage after clearing Stage 1 or 2 |
| `R` / `reset` | Reset back to Stage 1 Normal with the same seed |

Each ordinary move frees the oldest tail tip. Eating a fruit (`*`) grows your tail and builds your combo chain (`Combo xN`). After fruit 3 on each stage, a Golden Bonus Star (`$`) spawns briefly for `+150` points and refills your shed. All hazards telegraph their next cell with `+`. Near-miss grazes reward extra style points on Stages 2–3 or during a dash.

Stage 1 preserves the classic score formula (`100` per fruit, `120` clear bonus plus unused turns and `+30` unused shed; seed-zero route scores `781`). Multi-stage runs award additional combo, dash, graze, and bonus-star points, and add `+1` life when advancing to Stages 2–3.

## Records, audio, and scenes

`records` is JSON-encoded with `RocJson` and emits:
- `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `turns`, `stage`, `lives`, `combo`, `grazes`, `paused`, `app_result`
- `cues` and `audio_cues` event arrays (`start`, `move`, `fruit`, `combo`, `bonus`, `shed`, `dash`, `graze`, `hurt`, `win`, `loss`, `pause`, `resume`, `help`)
- `mml` and `music` (`theme: "synthwave"`, multi-bar chiptune scaling tempo/intensity across stages and urgency, `boss: true` on Stage 3)
- `scene` (declarative `theme: "dusk"` 11×9 tilemap, player, tail segments, fruit/bonus pickups, hazard entities, next-turn telegraph beams, and burst particles compatible with `scene-canvas.mjs`)

Snapshots keep legacy `RR1` replay compatibility for classic Stage 1 saves and emit bounded, overflow-safe `RR2` JSON snapshots for full multi-stage state (clamping out-of-range fields, rejecting >18-digit/negative numbers without trapping, sanitizing paths/cues, and coercing `lives == 0` to `phase = "lost"`).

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
