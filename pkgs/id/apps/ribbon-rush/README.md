# Ribbon Rush

Guide your growing ribbon to six fruits (*) in 60 moves. The current target is shown as column and row, counted from one. Odd and even seeds change the order. WASD advances one tile. Bumps at the outside border cost no time. Entering rock (#) or an occupied piece of tail (o) ends the run. A direct reversal into your own ribbon is ignored as a mis-press; shed with X first if you mean to turn back.

Each ordinary move frees the oldest tip. Eating a fruit grows your tail instead. Press X once to spend a turn shedding the entire tail, making a reversal possible. Avoid the patrolling beetle (!) and its next cell (+). It can cross the tail safely but never the head. V before play selects Easy with half-speed patrol, Normal with one step per turn, or Hard with a second mirrored beetle.

Each fruit earns 100 points. Finish for 120 plus one point per unused turn and 30 if you kept the shed. Saves replay at most 60 accepted inputs. Reset returns to Normal with the same seed.

Your first move starts the clock. The ribbon keeps moving in the last direction. Turn before you hit a wall. Shedding does not change direction. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

## Hosts and checks

`app.toml` registers `id = "ribbon-rush"` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/ribbon-rush"`) for `roc-world`, `roc-web-wasm`, and `roc-stdio`, using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/ribbon-rush-web.wasm"`, `purity = "impure"`, and `permissions = ["time.tick"]`.

In `game/Game.roc`, `wants` calls `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` with `600` ms on Easy, `420` ms on Normal, and `300` ms on Hard. `game/Game.roc` contains 28 inline `expect` tests.

From `pkgs/id/apps/ribbon-rush` inside the pinned ID build environment on a Fleet runner:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
