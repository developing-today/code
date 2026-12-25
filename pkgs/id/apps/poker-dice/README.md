# Poker Dice

Up to four seats each play eight hands. A hand starts with a roll of five
dice. Hold any dice and re-roll the rest, at most twice, then stand. The
dice are scored as a poker hand, and the highest total after eight rounds
wins. Tied leaders draw.

| Hand            | Points | Example   |
| --------------- | ------ | --------- |
| Five of a Kind  | 20     | 4 4 4 4 4 |
| Four of a Kind  | 14     | 2 2 2 2 6 |
| Full House      | 10     | 3 3 3 5 5 |
| Straight        | 8      | 1 2 3 4 5 |
| Three of a Kind | 6      | 6 6 6 1 3 |
| Two Pair        | 4      | 5 5 2 2 1 |
| One Pair        | 2      | 6 6 1 2 3 |
| Bust            | 0      | 1 2 3 4 6 |

A straight is 1 to 5 or 2 to 6. The hand is dice pips, not cards, so
there are no suits and no tiebreaks within a hand.

## Controls

The same lowercase keys work across all 8 platforms declared in `app.toml`
(`id = "poker-dice"`, `version = "0.1.0"`, `primary_genre = "dice"`,
`genres = ["dice", "push-your-luck"]`, `[program]` `kind = "roc-world"`,
`source = "program/"`, `[interfaces.web]` `mode = "adapter"`,
`route = "/poker-dice"`; `roc-world`, `roc-web-wasm`, `roc-stdio`,
`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`;
`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/poker-dice-web.wasm"`). In `game/Game.roc`, `wants`
returns `{"v":1,"subscribe":[],"requests":[]}` and 29 inline `expect`
checks verify the rules and snapshot replay. Stdio takes
one command per line and also accepts `records` to print the JSON records
projection.

| Key     | Action                                                                         |
| ------- | ------------------------------------------------------------------------------ |
| `x`     | Roll all five dice, then re-roll unheld dice (disabled if all 5 held)          |
| `a`     | Move to the previous die                                                       |
| `d`     | Move to the next die                                                           |
| `z`     | Hold or release the selected die (before the third roll)                       |
| `f`     | Stand and score the hand                                                       |
| `b`     | Play one decision for the current human                                        |
| `c`     | Advance a computer seat                                                        |
| `u`     | Before the first roll, cycle 1 -> 2 -> 3 -> 4 -> 1 human seats (default 1)     |
| `v`     | Before the first roll, cycle Normal -> Hard -> Easy -> Normal (default Normal) |
| `reset` | Restart with the same seed (1 human, Normal)                                   |
| words   | `roll`, `stand`, `hold`, `left`, `right`, `auto`, `humans`, `level` and `difficulty` are word forms of `x`, `f`, `z`, `a`, `d`, `b`, `u`, `v` and `v` |
| `hint`  | Hold the dice the computer plan would hold; the notice names them by position (human seats, before the third roll) |
| `advance` / `cpu` | Play a whole computer turn at once, until the seat changes or the match ends (`c` still steps one decision) |
| `next`  | After the match ends, start the next match at seed + 1, keeping the human seats and difficulty |

The view also shows a leader line (the leading seat or seats, and how
far behind the current seat is) and a button row — `[Roll] [Hold]
[Stand] [Hint] [Auto] [Advance CPU]`, plus `[Next match]` once the
match is done — for hosts that render declared actions as buttons.

Seats after the humans are the computer table. Easy computers stand on
their first roll. Normal computers keep every repeated face, or the
highest die when nothing repeats, and stand on a straight or better.
Hard computers also chase a straight when they hold four of its faces.

## Seeds and snapshots

The game is pure (`purity = "pure"`, `permissions = []`). Seeds wrap
modulo `2147483646`; dice come from a Park-Miller stream seeded by
`seed % 2147483646 + 1`, and held dice never draw from it, so the same
seed and keys give the same game everywhere.

A snapshot is `P1`, the seed plus `10000000000` in eleven digits, the
number of humans, the difficulty, two digits for the hold mask plus 10,
the selected die, and then the tape (18 to 274 bytes, even length). The
tape keeps two digits per decision: `10` to `40` for a roll with that
hold mask plus 10, and `42` to stand. `restore` replays the tape from the
seed, recomputing every die and score, and falls back to `init(0)` if
the snapshot is malformed or does not round-trip exactly.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/poker-dice/game/main.roc
bash apps/poker-dice/program/build.sh
bash apps/poker-dice/stdio/build.sh
bash apps/poker-dice/web/build.sh
```
