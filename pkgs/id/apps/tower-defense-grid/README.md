# Tower Defense

Hold an 11 by 7 grid against six waves of walkers. Walkers enter at the left gate (`>`) on the middle row and take the shortest open route (`:`) to the right gate. Each one that gets through costs a life. Lose every life and the run is over; hold all six waves to win.

WASD moves the cursor (`+`). X builds a tower for 10 gold on open ground, or raises the tower under the cursor: level 2 costs 10 more and level 3 costs 20 more. F sends the next wave. Rocks (`^`) and towers block squares, so every build recomputes the walkers' route. A build that would wall off the exit or trap a walker is refused.

| Level | Damage | Fires            | Range     |
| ----- | ------ | ---------------- | --------- |
| 1     | 1      | every other beat | 1 square  |
| 2     | 1      | every beat       | 1 square  |
| 3     | 2      | every beat       | 2 squares |

Each tower aims at the walker in reach that is closest to the exit. Wave N has 3 + N walkers, one every two beats, and walkers step every two beats. A kill pays 3 gold and clearing a wave pays 5 + N. You start with 30 gold and 10 lives. V before play picks Easy (walkers have fewer hit points and step every three beats), Normal or Hard (5 lives).

The score is 10 per kill, plus 20 per life left and the gold left over on a win. The rocks come from the seed and every rule is deterministic, so the same inputs always replay the same way. Saves replay at most 900 inputs, beats included. In the terminal, enter `tick` for one beat while a wave is running.

## Manifest, capabilities, and protocol

Declared in `app.toml` (`id = "tower-defense-grid"`, `name = "Tower Defense"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`) and implemented in `game/Game.roc` (`16` inline `expect` tests):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/tower-defense-grid"` (`wasm_bundle = "web/tower-defense-grid-web.wasm"`).
- **Platforms:** `roc-world`, `roc-web-wasm`, and `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity & capabilities:** `purity = "impure"`, `permissions = ["time.tick"]`. `wants` subscribes to `time.tick:500` via `RocCap.beat_subscription` only while a wave is running, `phase == "in_progress"`, and unpaused, clearing when paused, between waves, and once the run ends.
- **Additional commands:** `p`/`pause`/`resume` toggles pause; `help`/`?` toggles controls help; `reset` restarts the current seed on the current difficulty; in `stdio` mode (`stdio/main.roc`), entering `records` switches the view to the JSON records snapshot until the next input.
- **Records & snapshots:** `records` emits `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `wave`, `lives`, `kills`, `gold`, `towers`, `beats`, and `app_result` (`app_id: "tower-defense-grid"`, `result_kind: "completion"`). Snapshots use the `TD1<seed+10><difficulty><path>` replay format (or `TD2` when paused, up to 900 inputs, `.` per beat) and fall back to `init(0)` if tampered.

## Build and test

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
