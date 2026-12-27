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
returns `{"v":1,"subscribe":[],"requests":[]}` and 35 inline `expect`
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
| `c` / `step` | Play one decision for a computer seat                                     |
| `u`     | Before the first roll, cycle 1 -> 2 -> 3 -> 4 -> 1 human seats (default 1)     |
| `v`     | Before the first roll, cycle Normal -> Hard -> Easy -> Normal (default Normal) |
| `reset` / `restart` / `again` | Restart with the same seed (1 human, Normal)             |
| words   | `roll`/`throw`/`reroll`/`re-roll`, `stand`/`pass`/`bank`, `hold`/`keep`/`release`/`toggle`, `left`/`prev`/`previous`, `right`, `auto`, `humans`, `level`/`difficulty` are word forms of `x`, `f`, `z`, `a`, `d`, `b`, `u`, `v` and `v`; the capitalised button labels (`Roll`, `Hold`, `Stand`, `Hint`, `Auto`, `Left`, `Right`, `Humans`, `Level`, `Advance`, `Step`, `Next`, `Rematch`, `Reset`) work too |
| `hint` / `tip` / `suggest` | Hold the dice the computer plan would hold; the notice names them by position (human seats, before the third roll). A made straight, full house or five of a kind is told to stand instead |
| `advance` / `cpu` / `cpus` / `computer` | Play every computer seat in a row at once, until a human is to play or the match ends (`c`/`step` still steps one decision) |
| `next`  | After the match ends, start the next match at seed + 1, keeping the human seats and difficulty |
| `rematch` | After the match ends, start again at seed + 1 with the CPU difficulty raised one level (Easy -> Normal -> Hard, capped at Hard), keeping the human seats |

A known key pressed in the wrong phase — standing before rolling,
re-rolling with all five dice held or none left, changing the table
mid-match, playing a human key on a CPU turn, asking for `next` early —
warns in the notice line and changes nothing else. Unknown keys (host
ticks) stay silent no-ops. Every roll and stand reports the hand, its
points and the running total or re-rolls left in the notice.

The view shows the standings, a leader line (the leading seat or seats,
CPU seats named `C2` and so on, and how far behind the current seat
is), and a goal line: the score to catch, the points needed to tie it,
and the best total the current seat can still reach. The finished
match banners `WINNER C2 at 30` (or `DRAW at 30`), with a you-win /
CPU-takes-it suffix in a one-human game. The button row is contextual,
for hosts that render declared actions as buttons: `[Roll] [Auto]
[Humans] [Level] [Reset]` before the first roll, `[Left] [Right]
[Hold] [Roll] [Stand] [Hint] [Auto] [Reset]` while holding dice,
`[Advance CPU] [Step] [Reset]` on a CPU turn, and `[Next match]
[Rematch] [Reset]` once the match is done.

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
the snapshot is malformed or does not round-trip exactly. The notice
line is not stored: a hint or warning notice resets to the last roll or
stand report on restore, while every die, hold, score and turn is
preserved exactly. The final stand keeps its dice and its notice ends
with the match-over line, so a key pressed after the match re-derives
that same notice and the finished state round-trips exactly.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/poker-dice/game/main.roc
bash apps/poker-dice/program/build.sh
bash apps/poker-dice/stdio/build.sh
bash apps/poker-dice/web/build.sh
```
