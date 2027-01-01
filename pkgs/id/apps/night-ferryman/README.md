# Night Ferryman

Carry five people from the pickup pontoon `P` to high ground `H` before the river floods. The ferry `@` starts tied up above `P`. Press **X twice on separate beats** to board two people. Choose a route around either end of the island `#`, line up directly below `H`, then press **X** to land everyone aboard.

| Input           | Effect on the next beat                                               |
| --------------- | --------------------------------------------------------------------- |
| `w` `a` `s` `d` | Row one cell north, west, south or east                               |
| `x`             | Board one at pickup or land everyone at high ground                   |
| `z`             | Drop anchor to stay in place for one beat                             |
| `.` / `wait`    | Clear any queued order and drift for one beat (also starts the clock) |
| `tick`          | Advance one beat on a host without a clock                            |
| `reset`         | Start over with the same seed and level                               |
| `next`          | Start seed+1 at the next, harder level (see below)                    |

Word, arrow, symbol and capital spellings (`Up`, `ArrowLeft`, `DOWN`, `>`, `Dock`, `Anchor`, `Restart`, `Next`, …) are accepted and canonicalised to the tape tokens above, so saves and replay are identical however an order was entered. The view declares its controls verbatim — `Buttons: [Left] [Up] [Down] [Right] [Dock] [Anchor] [Wait] [Reset] [Next]` while playing, shrinking to `Buttons: [Reset] [Next]` once the run ends — and every label works typed exactly in the text box / terminal as well as tapped. Unknown orders, orders after the run ends, taps off the Buttons row, blocked strokes, failed docks and dockings with nobody to serve all explain themselves on the `NOTICE:` line (free; a spent beat is still spent where noted). The view also carries `GOAL:` and `DANGER:` lines and a live grade (pending, then S/A/B/C for saving all five by score, D for 3–4 safe, F otherwise). After a win or loss, `next` sails the following seed (wrapping after seed 15) at the next level and `reset` replays the current seed at the current level.

The clock waits for your first order (a queued `Wait` counts and starts it). After that, each beat takes half a second. Only the last order before the beat counts. Each pontoon moves every second beat. When aligned, waiting or serving passengers keeps the ferry tied to it. Anchoring lets the pontoon move away.

The arrows push the ferry one extra cell after rowing, even when drifting without an order. Moving with a current doubles your speed. A stroke against it holds position. The island and banks block both rowing and drift. Watch the third water lane gain an eastward current at beat 32. The fifth lane flows west at 64, then the middle lane flows east at 96. Reach safety by beat 120.

Level 1 gives you four trips and until beat 120. Each `next` raises the level (capped at 9): from level 2 there are only three trips — no spare — the flood arrives at beat 110 (100 at level 3, 90 from level 4), and each new current arrives 8 beats earlier per level (24 earlier from level 4, where the difficulty plateaus). Each landing spends one. Trying to board a third passenger sends everyone aboard back to the queue and costs one trip. If the remaining seats across all trips cannot carry everyone still waiting or aboard, the run ends. Each rescue earns 100 points, and each passenger aboard adds a live 10 (lost on overload, banked into the 100 on landing). Clean consecutive landings build a streak bonus (25 for the second in a row, 50 more for the third, capped at 75 total so splitting people into single-passenger trips cannot farm it; an overload resets it). Save all five to earn one point per beat left and 25 per unused trip. The score and streak are shown live, and the hint line warns before each new current arrives, when no spare seats remain, when you are alongside a shore but not tied to its pontoon, and through the last 20 beats before the flood.

On-screen buttons under the river — `Buttons: [Left] [Up] [Down] [Right] [Dock] [Anchor] [Wait] [Reset] [Next]` — row, dock, anchor, wait, reset and advance to the next level by tap/click, no keyboard needed.

## Seed zero route

Send each letter followed by a tick. A dot is a tick alone. These sections form one continuous run.

| Leg                             | Orders           | Beat at end |
| ------------------------------- | ---------------- | ----------- |
| Two aboard, west passage        | `xxwwwwwwdddddx` | 14          |
| Return east and wait for pickup | `ssssssaaa.`     | 24          |
| Edge around the west rocks      | `xxwwawwwwddddx` | 38          |
| Drift east, return for one      | `ss.ssssaaaaaa`  | 51          |
| Last crossing                   | `xwwwwwwdddx`    | 62          |

This route earns 658 points (500 rescues + 75 streak bonus + 58 beats left + 25 for the unused trip). Version N1 saves contain the pontoon offset, one queued order and up to 120 beats of replay, and level-1 saves are still written byte-identically in that format. States N1 cannot express (level above 1, or a queued opening Wait) use N2, which adds the level and a started flag. Restore replays the tape and accepts only a canonical replay of a legal run — re-snapshotting must reproduce the input exactly, so forged scores, positions, levels or extra beats are rejected to a fresh seed 0. The transient `NOTICE:` is not saved; tick notices regenerate from the replay.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `night-ferryman` (`id = "night-ferryman"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "puzzle"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/night-ferryman"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `wasm_bundle = "web/night-ferryman-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:500"],"requests":[]}` while `m.phase == "in_progress"`, and `"{}"` otherwise (45 inline `expect` checks in `game/Game.roc`).

Build each target from `pkgs/id` using `bash apps/night-ferryman/program/build.sh`, `bash apps/night-ferryman/web/build.sh`, and `bash apps/night-ferryman/stdio/build.sh`.

## Host ABI & Platform Contracts

`night-ferryman` targets the host ABIs defined in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) across three thin Roc entrypoints backed by `game/Game.roc`:

| Target                                            | Entrypoint         | Platform                                      | Program Export                                  |
| ------------------------------------------------- | ------------------ | --------------------------------------------- | ----------------------------------------------- |
| `roc-world`                                       | `program/main.roc` | `../../../examples/roc-world/platform.roc`    | `Game.program`                                  |
| `roc-web-wasm`                                    | `web/main.roc`     | `../../../examples/roc-web-wasm/platform.roc` | `Game.program`                                  |
| [`roc-stdio`](../../examples/roc-stdio/README.md) | `stdio/main.roc`   | `../../../examples/roc-stdio/platform.roc`    | `Inspect.stdio(Game.program)` (`id-midway-kit`) |

- **Manifest & runtime parity:** `app.toml` (`purity = "impure"`, `permissions = ["time.tick"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/night-ferryman-web.wasm"`) matches [`game/Game.roc`](game/Game.roc) (lines 374–380: `wants` emits `{"v":1,"subscribe":["time.tick:500"],"requests":[]}` while `m.phase == "in_progress"` and `"{}"` otherwise per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), with zero runtime ABI drift.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "night-ferryman"`, `name = "Night Ferryman"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "puzzle"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/night-ferryman"`.
- **Platforms & purity:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/night-ferryman-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source anchors:** `Game.program` (`game/Game.roc:29-39`), `layout` (`371-372`), `wants` emitting `time.tick:500` (`374-380`), `records` (`382-383`), `snapshot` (`397-398`), `restore` (`411-412`), and `45` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app night-ferryman` alongside `roc check` and `roc test pkgs/id/apps/night-ferryman/game/main.roc`.
