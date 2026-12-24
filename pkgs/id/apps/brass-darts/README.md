# Brass Darts

Play 101 double-out. Throw three darts per visit and get from 101 to
exactly zero on a double or the center bull. The scoreboard counts
points earned, while Left shows how many points the active player needs.
Overshoot, leave one, or reach zero on the wrong ring and the whole
visit is void. After eight rounds the closest score wins. Joint leaders
draw.

Use lowercase `a`/`d` around the standard clockwise board and `w`/`s` to switch
rings. Lowercase `x` throws. Singles, doubles and triples score one, two and three
times the sector value. Outer bull scores 25 and center bull 50.
Throws can drift into adjacent sectors or slide to singles.

A new game starts with 1 human player (`humans = 1`, seats 2–4 CPU) at **Normal**
difficulty (`difficulty = 2`), with `seed % 2147483646`. Before the first throw
(`path == ""`), lowercase `u` cycles 1–4 local players (`1 -> 2 -> 3 -> 4 -> 1`)
and lowercase `v` cycles CPU difficulty (`Normal -> Hard -> Easy -> Normal`). Easy
CPU throws with 47% accuracy favoring singles, Normal with 68% preferring big
triples, and Hard (and human throws) with 82% setting up finishes. Lowercase `b`
auto-aims and throws once for a human seat, `c` advances a CPU seat (human inputs
are ignored on CPU turns, and `c` is ignored on human turns), and `reset` restarts
the same seed (at 1 human, Normal difficulty).

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `B4<seed+10000000000><humans><difficulty><10+cursor><path>` (odd length `17..=209` bytes: 2-byte `B4` prefix, 11-digit offset seed, 1-digit `humans` `1..4`, 1-digit `difficulty` `1..3`, 2-digit offset cursor, and 2-digit codes per committed throw). `restore` replays committed throws and falls back to `init(0)` unless `snapshot(candidate) == text`.
- **Records & Wants:** `records` emits JSON with `p1`, `p2`, `p3`, `p4`, `humans`, `difficulty`, `seat`, `cpu`, `score`, and `app_result` (`app_id: "brass-darts"`, `result_kind: "match"`, `players: ["p1","p2","p3","p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`). `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "brass-darts"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/brass-darts`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`). `platforms.supported` declares all 8 targets: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (the five line-mode gateway targets share the `roc-world` program via `line_mode = true`):

| Platform       | Entrypoint         | Build script            | Output                     |
| -------------- | ------------------ | ----------------------- | -------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/brass-darts.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/brass-darts-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/brass-darts-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text view. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
