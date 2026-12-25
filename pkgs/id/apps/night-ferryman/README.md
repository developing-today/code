# Night Ferryman

Carry five people from the pickup pontoon `P` to high ground `H` before the river floods. The ferry `@` starts tied up above `P`. Press **X twice on separate beats** to board two people. Choose a route around either end of the island `#`, line up directly below `H`, then press **X** to land everyone aboard.

| Input           | Effect on the next beat                             |
| --------------- | --------------------------------------------------- |
| `w` `a` `s` `d` | Row one cell north, west, south or east             |
| `x`             | Board one at pickup or land everyone at high ground |
| `z`             | Drop anchor to stay in place for one beat           |
| `.` / `wait`    | Clear any queued order and drift for one beat       |
| `tick`          | Advance one beat on a host without a clock          |
| `reset`         | Start over with the same pontoon timing             |
| `next`          | Start seed+1: same setup, pontoon timing advances   |

Word, arrow, symbol and capital spellings (`Up`, `ArrowLeft`, `DOWN`, `>`, `Dock`, `Anchor`, `Restart`, `Next`, …) are accepted and canonicalised to the tape tokens above, so saves and replay are identical however an order was entered. After a win or loss, `next` sails the following seed (wrapping after seed 15) and `reset` replays the current one.

The clock waits for your first order. After that, each beat takes half a second. Only the last order before the beat counts. Each pontoon moves every second beat. When aligned, waiting or serving passengers keeps the ferry tied to it. Anchoring lets the pontoon move away.

The arrows push the ferry one extra cell after rowing, even when drifting without an order. Moving with a current doubles your speed. A stroke against it holds position. The island and banks block both rowing and drift. Watch the third water lane gain an eastward current at beat 32. The fifth lane flows west at 64, then the middle lane flows east at 96. Reach safety by beat 120.

You have four trips. Each landing spends one. Trying to board a third passenger sends everyone aboard back to the queue and costs one trip. If the remaining seats across all trips cannot carry everyone still waiting or aboard, the run ends. Each rescue earns 100 points, and each passenger aboard adds a live 10 (lost on overload, banked into the 100 on landing). Clean consecutive landings build a streak bonus (25 for the second in a row, 50 for the third; an overload resets it). Save all five to earn one point per beat left and 25 per unused trip. The score and streak are shown live, and the hint line warns before each new current arrives, when no spare seats remain, when you are alongside a shore but not tied to its pontoon, and through the last 20 beats before the flood.

On-screen buttons under the river — `[Left] [Up] [Down] [Right] [Dock] [Anchor] [Reset] [Next]` — row, dock, anchor, reset and advance to the next seed by tap/click, no keyboard needed.

## Seed zero route

Send each letter followed by a tick. A dot is a tick alone. These sections form one continuous run.

| Leg                             | Orders           | Beat at end |
| ------------------------------- | ---------------- | ----------- |
| Two aboard, west passage        | `xxwwwwwwdddddx` | 14          |
| Return east and wait for pickup | `ssssssaaa.`     | 24          |
| Edge around the west rocks      | `xxwwawwwwddddx` | 38          |
| Drift east, return for one      | `ss.ssssaaaaaa`  | 51          |
| Last crossing                   | `xwwwwwwdddx`    | 62          |

This route earns 658 points (500 rescues + 75 streak bonus + 58 beats left + 25 for the unused trip). Version N1 saves contain the pontoon offset, one queued order and up to 120 beats of replay. Restore accepts only a canonical replay of a legal run.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `night-ferryman` (`id = "night-ferryman"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/night-ferryman"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `wasm_bundle = "web/night-ferryman-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:500"],"requests":[]}` while `m.phase == "in_progress"`, and `{"v":1,"subscribe":[],"requests":[]}` otherwise (19 inline `expect` checks in `game/Game.roc`).

Build each target from `pkgs/id` using `bash apps/night-ferryman/program/build.sh`, `bash apps/night-ferryman/web/build.sh`, and `bash apps/night-ferryman/stdio/build.sh`.
