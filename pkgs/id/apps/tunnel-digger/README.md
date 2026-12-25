# Tunnel Digger

A dig-and-drop arcade game on a 16 by 12 field (#26054). Tunnel through the
soil, pump up the burrowers that chase you, and drop apples on them.

## The field

| Glyph   | Meaning                                       |
| ------- | --------------------------------------------- |
| `@`     | the digger                                    |
| `#`     | soil                                          |
| (space) | an open cell                                  |
| `a`     | an apple at rest                              |
| `A`     | an apple wobbling or falling                  |
| `e`     | a burrower                                    |
| `1`-`3` | a burrower inflated that many times by a pump |

Row 0 is open ground and the digger starts at its middle. Level 1 has two
burrowers, level 2 three and level 3 four, each starting in a short tunnel of
its own, and every level hides four apples in the soil. The seed lays out all
three levels.

## A tick

Every action is one tick: a move, a pump or a wait. Within the tick:

1. The digger acts. A move turns it that way and steps, digging the cell,
   unless an apple or an inflated burrower is in the way. A pump reaches up to
   three open cells ahead and inflates the first burrower there; the fourth
   pump pops it for 200 points plus 50 for every three rows of depth.
2. Walking into a burrower that is not inflated loses a life.
3. Apples move, bottom row first and left to right. An apple with an open cell
   below it (and the digger not standing there) wobbles for two ticks, then
   falls a cell a tick. It crushes burrowers, and the digger, in its way. When
   it lands it breaks; one apple crushing one to five burrowers scores 500,
   1000, 2000, 4000 or 8000.
4. On even ticks each burrower that is not inflated steps one cell closer to
   the digger through open cells, if it can (up, left, down, right break
   ties). Being caught loses a life.
5. Every third tick, burrowers not pumped this tick deflate by one.

Losing a life puts the digger and the burrowers back where they started; the
third loss ends the game. Clearing every burrower moves on to the next level,
and clearing level 3 wins.

## Commands

- `w`, `a`, `s`, `d` (or `up`, `left`, `down`, `right`): move and dig.
- `p` or `pump`: pump the way the digger faces.
- `.` or `wait`: let a tick pass. The host clock does this every 400 ms.
- `restart`, `new <seed>`: start again, on this seed or another.

A click steps toward the clicked cell along the longer way (a tie goes
sideways); a click on the digger, or a secondary click, pumps.

## Records and snapshots

`records` reports the field row by row, the digger, every burrower and apple,
score, lives, level and phase, with an `app_result` score. A snapshot holds the
seed and the actions so far; restoring replays them and checks the tick and
score, so an edited snapshot restores a fresh game instead.

## Tests

`roc test game/main.roc` checks the layouts, pumping, deflating, an apple
drop, a death, three full winning runs, snapshots and input. `test-web.mjs`
runs the web build against an independent model and bot.

## Platforms and build

`app.toml` registers `id = "tunnel-digger"` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/tunnel-digger"`) for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/tunnel-digger-web.wasm"`.

In `game/Game.roc`, `wants` returns `{"subscribe":["time.tick:400"]}` while `m.phase == "play"` and `{"subscribe":[]}` otherwise (omitting optional `v` and `requests` per `WANTS_PROTOCOL.md`). `game/Game.roc` contains 18 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
