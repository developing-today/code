# Centipede Trail

Shoot a segmented centipede as it winds down a field of mushrooms. You (`@`) move in the bottom four rows and cannot walk through mushrooms. `WASD`/Arrows (or `w`, `a`, `s`, `d`) choose a step and `X`/`Space` chooses a shot for the next beat, and the last key before a beat counts. On each beat you act first, then your shot, then the centipede, then the visitors.

One shot (`|`) can be in the air, climbing three cells a beat. It takes a mushroom down a step (`M`, `m`, then `,`), or kills a segment, which turns into a fresh mushroom; the segment behind it becomes the head (`O`) of a new centipede. Every segment moves along its row, or, when the edge or a mushroom is in the way, drops a row (or climbs back once it reaches the bottom) with its heading reversed. A segment that meets a poisoned mushroom (`P`) dives straight to the bottom row.

## Modes, AI & Waves

- **Classic Mode (default, Wave 1):** Preserves the deterministic 10-segment opening run (`seed % 90`, Normal difficulty, `v` cycles Easy/Normal/Hard before start). Visitors keep fixed clocks (flea `F` every 40 beats, spider `S` every 30 beats, scorpion `Z` every 70 beats).
- **Campaign Mode (`c` / `campaign` / `[Campaign C]`):** Starts a 3-life, 3-wave AI arcade run with combo multiplier (`x1`–`x5`), brief respawn invulnerability, and bonus goals:
  - **AI Spider:** evaluates diagonal moves to dodge active vertical shot lines, chase/weave near the player, and eat mushrooms in your zone.
  - **AI Scorpion:** scans upper rows `1..8` and targets the row with the most unpoisoned mushrooms.
  - **AI Flea:** inspects lower firing lanes (`rows 5..12`) and drops into the sparsest lane near the player.
  - **Pincer Awareness:** split centipede heads flanking the player aggressively dive on Wave 2+.
  - **Wave 1** (10 segs, grove palette) → **Wave 2** (12 segs split in 2 pincer squads, copper palette, faster visitors) → **Wave 3** (14 segs with 3-HP **Armored Queen** `Q` boss, dusk palette).
  - **Risk-Reward Scoring:** poisoned mushroom purge (`+15 × combo`), diving segment intercept (`+150 × combo`), Queen armor hits (`+75`) & kill (`+300 × combo`).
- **4 Bonus Goals:** Split the chain, hunt a visitor, purge a poisoned mushroom, and intercept a diver (or reach Wave 3).

## Controls, Pause & Help

- `w`/`a`/`s`/`d` or Arrows: move; `x`/`Space`: fire.
- `p` / `pause`: toggle Pause (freezes ticks & `wants()`).
- `h` / `help` / `?`: toggle the Help & Legend overlay (freezes ticks & `wants()`).
- `Esc` (`esc`, `escape`): close Help if open, else toggle Pause (never stored in tape or JSON).
- `c` / `campaign`: start 3-life AI Campaign (at start or after win/loss).
- `v`: cycle difficulty (`Normal -> Hard -> Easy -> Normal`) before first input.
- `next`: after win/loss, advance to `seed + 1` (keeping Campaign mode).
- `reset` / `r`: restart on current seed & difficulty.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `CT1<seed+10><difficulty><path>` (up to `max_path = 1200`, `max_beats = 900`). Pause (`p`) and Help (`h`) toggle cleanly inside the tape (without duplicating bytes, so repeated toggles never hit `max_path`). `restore` validates tag, length, seed, difficulty, and exact replay equality, falling back to `init(0)` on any malformed, negative, or oversized input.
- **Records:** `records` emits JSON with `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `kills`, `segments`, `beats`, `wave`, `lives`, `combo`, `campaign`, `paused`, `show_help`, `goals_done`, `goals_total`, `splits`, `pest_kills`, `poison_cleared`, `dive_kills`, JSON-escaped `audio_cues`, adaptive `retro8bit` `mml`/`music`, declarative `15x14` `scene` (`layers`, `beams`, `entities`, `projectiles`, `hud`), and `app_result`.
- **Wants:** `wants` subscribes to `time.tick:250` via `RocCap.beat_subscription` only after gameplay starts (ignoring title-screen Pause/Help toggles), while `phase == "in_progress"`, `!paused`, and `!help_open`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "centipede-trail"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/centipede-trail`, `wasm_bundle = "web/centipede-trail-web.wasm"`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`).

| Platform       | Entrypoint         | Build script            | Output                         |
| -------------- | ------------------ | ----------------------- | ------------------------------ |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/centipede-trail.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/centipede-trail-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/centipede-trail-stdio`  |

Run unit tests with:

```sh
roc test game/main.roc
```
