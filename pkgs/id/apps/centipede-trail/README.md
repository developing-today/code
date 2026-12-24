# Centipede Trail

Shoot a ten-segment centipede as it winds down a field of mushrooms. You (`@`) move in the bottom four rows and cannot walk through mushrooms. Lowercase `w`, `a`, `s`, and `d` choose a step and `x` chooses a shot for the next beat, and the last key before a beat counts. On each beat you act first, then your shot, then the centipede, then the visitors. Send `reset` at any time to restart on the same seed (at Normal difficulty).

One shot (`|`) can be in the air, and it climbs three cells a beat. It takes a mushroom down a step (`M`, `m`, then `,`), or kills a segment, which turns into a fresh mushroom; the segment behind it becomes the head (`O`) of a new centipede. Every segment moves on its own: along its row, or, when the edge or a mushroom is in the way, down a row (or back up once it has reached the bottom) with its heading reversed. A segment that meets a poisoned mushroom (`P`) dives straight to the bottom row.

Visitors keep their own clocks. A flea (`F`) drops down a seeded column every 40 beats and may leave mushrooms behind. A spider (`S`) zigzags across your rows every 30 beats, eating mushrooms. A scorpion (`Z`) crosses a seeded upper row every 70 beats and poisons the mushrooms it passes. Touching a segment, the flea or the spider ends the run, as does reaching beat 600 (`max_beats = 600`) or 1000 accepted inputs (`max_path = 1000`, `phase = "lost"`); clearing every segment wins.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): the centipede moves every second beat on Easy (`1`), two beats in three on Normal (`2`), and every beat on Hard (`3`). The field and every visitor's path come from a stream seeded by the run, so the same inputs always replay the same game. Heads are worth 100, body segments 10, a cleared mushroom 1, the flea 200, the spider 300 and the scorpion 1000, and clearing the centipede adds 500. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat (beats before the first key are ignored).

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `CT1<seed+10><difficulty><path>` (3-byte prefix `CT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 1000 accepted input/beat bytes where `.` encodes a beat; length `6..=1006`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `kills`, `segments`, `beats`, and `app_result` (`app_id: "centipede-trail"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`).
- **Wants:** `wants` subscribes to `time.tick:250` via `RocCap.beat_subscription` only while `path != ""` and `phase == "in_progress"`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "centipede-trail"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/centipede-trail`, `wasm_bundle = "web/centipede-trail-web.wasm"`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` defines 20 inline `expect` checks):

| Platform       | Entrypoint         | Build script            | Output                         |
| -------------- | ------------------ | ----------------------- | ------------------------------ |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/centipede-trail.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/centipede-trail-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/centipede-trail-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text grid. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
