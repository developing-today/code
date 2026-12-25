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
and clearing level 3 wins. The view shows a `GOAL:` line, a `DANGER:` line
when an uninflated burrower is within two open cells or an apple is wobbling
or falling overhead, and a notice line explaining blocked moves, pump
whiffs, lost lives, cleared levels and rejected commands. A finished run is
graded: a win grades on score plus 250 per life left (S at 3500, A 3000,
B 2500, C 2000), a loss on how deep it got. `next` after the run ends starts
a harder rematch cycle on the next seed — burrowers chase on more ticks
(cycle 2 adds `tick % 4 == 3`, cycle 3 and up chase every tick, capped at
cycle 10) and each pop pays 100 more per cycle — while `reset` replays the
same seed and cycle.

## Commands

The view declares a verbatim button row — `Buttons: [left] [up] [down]
[right] [pump] [wait] [hint] [reset]` while playing, `Buttons: [next]
[reset]` once the run ends — and every label is an exact command. The text
box and the Quake terminal accept the same commands: bracketed, capitalised
and whole-word forms alike (`[Pump]`, `PUMP` and `pump` are one command;
words are never decomposed into letters).

- `w`, `a`, `s`, `d` (or `up`, `left`, `down`, `right`, `north`/`west`/
  `south`/`east`, `^`/`<`/`v`/`>`, arrow keys): move and dig.
- `p`, `pump` or `fire` (or space): pump the way the digger faces.
- `.` or `wait`: let a tick pass. The host clock does this every 400 ms.
- `h` or `hint`: name the next step toward the nearest burrower (or `pump`
  when one is in reach), at the cost of a tick.
- `?` or `help`: list the keys. `restart`/`reset`/`r`: replay this seed and
  cycle. `next`/`n`: after the run ends, the harder rematch cycle.
  `new <seed>`: a fresh cycle-1 game on another seed.

Unknown commands and bad seeds are rejected with an explanatory notice and
consume no tick; so do `next` mid-run and moves after the run has ended.

A click steps toward the clicked cell along the longer way (a tie goes
sideways); a click on the digger, or a secondary click, pumps.

## Records and snapshots

`records` reports the field row by row, the digger, every burrower and apple,
score, lives, level, phase, cycle, notice, grade and danger, with an
`app_result` score. A snapshot holds the seed, cycle, notice and the actions
so far; restoring replays them and checks the tick and score, so an edited
snapshot (including one forged to an easier cycle) restores a fresh game
instead. Legacy version-1 snapshots without the cycle/notice keys still
restore exactly (both default to 0).

## Tests

`roc test game/main.roc` checks the layouts, pumping, deflating, an apple
drop, a death, three full winning runs with grades, a full losing run,
button/word/capital aliases, hint cost, DANGER and notices, rematch-cycle
escalation, legacy and forged snapshots, and input. `test-web.mjs`
runs the web build against an independent model and bot.

## Platforms and build

`app.toml` registers `id = "tunnel-digger"` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/tunnel-digger"`) for `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/tunnel-digger-web.wasm"`.

In `game/Game.roc`, `wants` returns `{"subscribe":["time.tick:400"]}` while `m.phase == "play"` and `{"subscribe":[]}` otherwise (omitting optional `v` and `requests` per `WANTS_PROTOCOL.md`). `game/Game.roc` contains 28 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
