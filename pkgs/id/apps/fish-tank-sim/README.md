# Fish Tank

Keep a small aquarium healthy for eight days of 30 beats each. The tank is 20 columns of water seven rows deep over a sandy floor.

Fish swim back and forth (`>` or `<`) and drift toward the middle of the school. Every beat they get a little hungrier; a hungry fish (`}`, hunger 40 or more) swims straight to the nearest food pellet (`*`), and eating one eases its hunger by 40. A fish that reaches hunger 100 starves.

Fish dirty the water on a fixed schedule, uneaten pellets rot after 20 beats on the sand, and a starved fish fouls the water more. Plants (their height shows in the sand) grow every 15 beats while the water has some nutrients, up to height 5, and every 10 beats they clean the water by a third of their total height. Water at 80% dirt or more stresses the fish so they get hungry three times as fast. Every 40 beats, if the water is under 40% dirt and at least two fish are well fed, a fry is born next to one of them.

Lowercase `a` and `d` move the feeder (`v`). Lowercase `f` drops a pellet (at most 6 in the water) from a finite feed tin — 6 pellets on Easy, 8 on Normal, 10 on Hard, refilling one every 10 beats up to 10 — so feeding is a budget to spend where and when it counts, not a button to spam while paused, `g` plants a weed on the sand below the feeder (at most 8 plants), and `c` changes some water, taking 30 off the dirt, three times a game. Lowercase `p` starts or pauses the clock, one beat every 250 ms, and `n` steps a beat while paused; in the terminal, enter `tick` for one beat while running (beats while paused are ignored). Send `reset` at any time to restart on the same seed (at Normal difficulty).

A new game starts paused on **Normal** (`difficulty = 2`, starting `dirt = 10`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) starts with 4 fish that dirty the water every 12 beats, Normal (`2`) with 6 fish every 10 beats, and Hard (`3`) with 8 fish every 8 beats. The tank ends (`phase = "ended"`) after 240 beats, or sooner if every fish is gone; once ended or once 900 accepted inputs (`max_path = 900`) have been recorded, only `reset` is accepted. It scores 100 for each fish, 50 for each fry born, 10 for each plant level and a point for each percent of clean water (`100 - dirt`).

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `FT1<seed+10><difficulty><path>` (3-byte prefix `FT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted input/beat bytes where `.` encodes a running beat; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `fish`, `born`, `lost`, `dirt`, `ticks`, and `app_result` (`app_id: "fish-tank-sim"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "ended"`, `summary`).
- **Wants:** `wants` subscribes to `time.tick:250` via `RocCap.beat_subscription` only while `running` is true and `phase == "in_progress"`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "fish-tank-sim"`, `name = "Fish Tank"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/fish-tank-sim`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/fish-tank-sim-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`; 18 inline `expect` tests in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                       |
| -------------- | ------------------ | ----------------------- | ---------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/fish-tank-sim.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/fish-tank-sim-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/fish-tank-sim-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text tank view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
