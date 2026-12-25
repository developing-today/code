# Tower Defense

Hold an 11 by 7 grid against six waves of walkers. Walkers enter at the left gate (`>`) on the middle row and take the shortest open route (`:`) to the right gate. Each one that gets through costs a life. Lose every life and the run is over; hold all six waves to win.

WASD (or `up`/`left`/`down`/`right`) moves the cursor (`+`). X (`build`) builds a tower for 10 gold on open ground, or raises the tower under the cursor: level 2 costs 10 more and level 3 costs 20 more. Z (`sell`) sells the tower under the cursor for half its invested gold. F (`wave`) sends the next wave. H (`hint`) costs 5 gold and moves the cursor to the best build square (or a worthwhile upgrade); re-asking about the square already shown, or asking with nothing affordable to point at, is free. The view declares a state-aware `Buttons: [Up] [Left] [Down] [Right] [Build] [Sell] [Wave] [Level] [Hint] [Pause] [Help] [Reset]` row (with `[Tick]` while a wave runs, `[Resume]` while paused, and `[Next] [Reset] [Help]` once the run ends); every label is an exact command, commands are case-insensitive, and bracketed labels such as `[Build]` are accepted in the text box and terminal. Invalid input explains itself in the notice and consumes no beat, gold, or save slot. Rocks (`^`) and towers block squares, so every build recomputes the walkers' route. A build that would wall off the exit or trap a walker is refused.

| Level | Damage | Fires            | Range     |
| ----- | ------ | ---------------- | --------- |
| 1     | 1      | every other beat | 1 square  |
| 2     | 1      | every beat       | 1 square  |
| 3     | 2      | every beat       | 2 squares |

Each tower aims at the walker in reach that is closest to the exit. Wave N has 3 + N walkers, one every two beats, and walkers step every two beats. A kill pays 3 gold and clearing a wave pays 5 + N. You start with 30 gold and 10 lives. V before play picks Easy (walkers have fewer hit points and step every three beats), Normal or Hard (5 lives).

The score is 10 per kill, plus 20 per life left and the gold left over on a win; a win grades S/A/B/C/D at 650/550/450/350 points and a loss grades F. The view shows a `GOAL:` line and a `DANGER:` warning at two lives or fewer or when a walker is about to break through. `reset` restarts the same seed, difficulty, and rematch campaign; `next` after a finished run deals a new field at the same difficulty one rematch campaign harder (one extra walker per wave with +1 hit point each, up to campaign 2, after which the difficulty rises). The rocks come from the seed and every rule is deterministic, so the same inputs always replay the same way. Saves replay at most 900 inputs, beats included. In the terminal, enter `tick` for one beat while a wave is running.

## Manifest, capabilities, and protocol

Declared in `app.toml` (`id = "tower-defense-grid"`, `name = "Tower Defense"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`) and implemented in `game/Game.roc` (`27` inline `expect` tests):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/tower-defense-grid"` (`wasm_bundle = "web/tower-defense-grid-web.wasm"`).
- **Platforms:** `roc-world`, `roc-web-wasm`, and `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity & capabilities:** `purity = "impure"`, `permissions = ["time.tick"]`. `wants` subscribes to `time.tick:500` via `RocCap.beat_subscription` only while a wave is running, `phase == "in_progress"`, and unpaused, clearing when paused, between waves, and once the run ends.
- **Additional commands:** `p` toggles pause, `pause`/`resume` set it; `help`/`?` toggles controls help; `reset`/`restart`/`retry` restarts the current seed, difficulty, and campaign; `next`/`rematch` after the run ends deals a harder rematch field; `level`/`v` cycles difficulty before play; in `stdio` mode (`stdio/main.roc`), entering `records` switches the view to the JSON records snapshot until the next input.
- **Records & snapshots:** `records` emits `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `wave`, `lives`, `kills`, `gold`, `towers`, `beats`, `campaign`, `hints`, and `app_result` (`app_id: "tower-defense-grid"`, `result_kind: "completion"`). Snapshots use the `TD1<seed+10><code><path>` replay format (or `TD2` when paused, up to 900 inputs, `.` per beat, `h` per paid hint) and fall back to `init(0)` if tampered. The code digit is `difficulty + 3 * campaign`: legacy saves carry codes 1-3 (campaign 0) and restore byte-identically, while codes 4-9 are the additive rematch campaigns.

## Build and test

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
