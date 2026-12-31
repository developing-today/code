# Beat Cascade

Four-lane falling-note rhythm arcade game written in pure Roc across all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Gameplay

Notes cascade down four lanes (`D`, `F`, `J`, `K`) across an 8-row highway toward the judgment bar (`===`). Strike single notes or two-note chords right on the line to build combo multipliers (`1x`..`4x`), keep your Groove Meter above 0, and earn an `S`/`A`/`B`/`C`/`D`/`F` grade.

- **Judgment Windows**: Row 7 = `PERFECT` (+300x, 100%), Row 6 = `GREAT` (+200x, 75%), Row 5 = `GOOD` (+100x, 40%), empty or missed past Row 7 = `MISS`.
- **Difficulty Modes**: `mode easy`, `mode normal`, `mode hard` (controls note density and chord frequency).

## Controls

| Command | Effect |
| --- | --- |
| `d`/`1`, `f`/`2`, `j`/`3`, `k`/`4` | Strike single lane and advance 1 beat |
| `df`, `fj`, `jk`, `dk`, `dj`, `fk` | Strike a two-lane chord and advance 1 beat |
| `step` / `wait` / `.` | Advance 1 beat without striking (use on empty beats) |
| `mode <easy|normal|hard>` | Switch difficulty chart and restart |
| `reset` / `seed <n>` | Restart current chart or pick new seed |
| `records` / `help` / `back` | Toggle JSON telemetry, help overlay, or highway view |

## `app_result` Schema

`records(model)` emits canonical `app_result` with `app_id: "beat-cascade"`, `result_kind: "score"`, `outcome` (`"cleared"`/`"failed"`/`"in_progress"`), `score`, `leaderboard_eligible`, `perfects`, `greats`, `goods`, `misses`, `max_combo`, `accuracy_bps`, and `grade`.
