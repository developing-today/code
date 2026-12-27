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

The same keys work on the web, program and stdio surfaces. Stdio takes
one key per line.

| Key   | Action                                             |
| ----- | -------------------------------------------------- |
| **X** | Roll all five dice, then re-roll the dice not held |
| **A** | Move to the previous die                           |
| **D** | Move to the next die                               |
| **Z** | Hold or release the selected die                   |
| **F** | Stand and score the hand                           |
| **B** | Play one decision for the current human            |
| **C** | Advance a computer seat                            |
| **U** | Before the first roll, cycle 1 to 4 human seats    |
| **V** | Before the first roll, cycle Easy, Normal and Hard |
| reset | Restart with the same seed                         |

Seats after the humans are the computer table. Easy computers stand on
their first roll. Normal computers keep every repeated face, or the
highest die when nothing repeats, and stand on a straight or better.
Hard computers also chase a straight when they hold four of its faces.

## Seeds and snapshots

The game is pure. Dice come from a Park-Miller stream seeded by the host
seed, and held dice never draw from it, so the same seed and keys give
the same game everywhere.

A snapshot is `P1`, the seed plus 10000000000 in eleven digits, the
number of humans, the difficulty, two digits for the hold mask plus 10,
the selected die, and then the tape. The tape keeps two digits per
decision: 10 to 40 for a roll with that hold mask plus 10, and 42 to
stand. Restore replays the tape from the seed, recomputing every die and
score, and refuses anything that does not round-trip exactly.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/poker-dice/program/main.roc
bash apps/poker-dice/program/build.sh
bash apps/poker-dice/stdio/build.sh
bash apps/poker-dice/web/build.sh
```
