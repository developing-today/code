# Fish Tank

Keep a small aquarium healthy for eight days of 30 beats each. The tank is 20 columns of water seven rows deep over a sandy floor.

**Goal:** keep at least one fish alive through day 8 (beat 240) to win; losing every fish ends the tank early in a loss. The view always shows the goal and beats left while playing, and a `YOU WIN` / `YOU LOSE` verdict with the final score and grade once the tank ends. It scores 100 for each fish, 50 for each fry born, 10 for each plant level and a point for each percent of clean water (`100 - dirt`). The grade is points per starting fish — S at 180+, A at 150+, B at 120+, C at 90+, otherwise D — so Easy and Hard grade alike; losing every fish is an F. While playing the header shows the grade so far.

Fish swim back and forth (`>` or `<`) and drift toward the middle of the school. Every beat they get a little hungrier; a hungry fish (`}`, hunger 40 or more) swims straight to the nearest food pellet (`*`), and eating one eases its hunger by 40. A fish that reaches hunger 100 starves.

Fish dirty the water on a fixed schedule, uneaten pellets rot after 20 beats on the sand, and a starved fish fouls the water more. Plants (their height shows in the sand) grow every 15 beats while the water has some nutrients, up to height 5, and every 10 beats they clean the water by a third of their total height. Water at 80% dirt or more stresses the fish so they get hungry three times as fast. Every 40 beats, if the water is under 40% dirt and at least two fish are well fed, a fry is born next to one of them.

## Commands and buttons

The view declares a button row; each label lowercased is a command the text box and terminal accept too:

- While playing: `[Left] [Right] [Feed] [Plant] [Clean] [Run]/[Pause] [Step] [Hint] [Reset]`, plus `[Level]` before the first move.
- Once the tank ends: `[Next] [Reset] [Hint]`.

Word commands: `left`/`right` move the feeder (`v`), `feed` drops a pellet (at most 6 in the water) from a finite feed tin — 6 pellets on Easy, 8 on Normal, 10 on Hard, refilling one every 10 beats up to 10 — so feeding is a budget to spend where and when it counts, not a button to spam while paused, `plant` plants a weed on the sand below the feeder (at most 8 plants), and `clean` changes some water, taking 30 off the dirt, three times a game. `run` starts the clock (one beat every 250 ms), `pause` stops it, and `step` steps one beat while paused; in the terminal, enter `tick` for one beat while running (beats while paused are ignored). `hint` gives contextual advice for the current tank (most urgent problem first). `level` cycles difficulty before the first move. `next` after the tank ends starts a fresh tank on the next seed — one level harder after a win (Hard stays Hard), the same level after a loss. Send `reset` at any time to restart on the same seed (at Normal difficulty).

The original single keys still work and mean the same thing: `a`/`d` move, `f` feed, `g` plant, `c` clean, `p` run/pause toggle, `n` step, `v` level, `h` hint, `x` next (either case).

A refused action — empty feed tin, 6 pellets already in the water, no water changes left, planting where a weed already grows, feeder at the edge, stepping while running, `next` before the tank ends, an unknown word — changes nothing and explains itself in a note line under the tank, including how many beats until the tin refills. The view also carries live `DANGER`/`Warning` lines before failure arrives: filthy water at 80% dirt (and rising dirt from 60%), a fish starving from hunger 70 (about to starve from 85), an empty tin while fish are hungry, hungry fish with no pellets in the water, no water changes left in dirty water, a lone last fish, and pellets rotting on the sand.

A new game starts paused on **Normal** (`difficulty = 2`, starting `dirt = 10`) using `seed % 90` (`seed_count = 90`). `level`/`v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) starts with 4 fish that dirty the water every 12 beats, Normal (`2`) with 6 fish every 10 beats, and Hard (`3`) with 8 fish every 8 beats. The tank ends (`phase = "ended"`) after 240 beats, or sooner if every fish is gone; once ended or once 900 accepted inputs (`max_path = 900`) have been recorded, only `next`, `hint` and `reset` are accepted.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `FT1<seed+10><difficulty><path>` (3-byte prefix `FT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted input/beat bytes where `.` encodes a running beat; length `6..=906`). Word commands record the same single tape letter as their key (`feed` records `f`, `run`/`pause` record `p`, and so on), `hint` and refused actions record nothing, and `next` starts a fresh header and tape for the new tank, so the format and tape alphabet are unchanged and legacy tapes restore exactly as before. The feedback note (hint text or a refusal explanation) is transient and not stored: restoring a snapshot rebuilds the tank exactly and leaves the note blank. `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `fish`, `born`, `lost`, `dirt`, `ticks`, and `app_result` (`app_id: "fish-tank-sim"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "ended"`, `summary`).
- **Wants:** `wants` subscribes to `time.tick:250` via `RocCap.beat_subscription` only while `running` is true and `phase == "in_progress"`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "fish-tank-sim"`, `name = "Fish Tank"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/fish-tank-sim`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/fish-tank-sim-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`; 24 inline `expect` tests in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                       |
| -------------- | ------------------ | ----------------------- | ---------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/fish-tank-sim.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/fish-tank-sim-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/fish-tank-sim-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text tank view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) (native `roc-world` host ABI), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (`wants` capability protocol).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` — binds `Game.program` to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/fish-tank-sim-web.wasm"`).
  - `stdio/main.roc` — binds `Inspect.stdio(Game.program)` (via `id-midway-kit`) to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `purity = "impure"`, `permissions = ["time.tick"]`.
  - `wants` (`game/Game.roc:339-340`) calls `RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)`, subscribing to `time.tick:250` while active and emitting `"{}"` otherwise — matching `app.toml` with zero runtime ABI drift.
