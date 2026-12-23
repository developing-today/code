# Liar's Dice (liars-dice)

Liar's Dice for 2 to 6 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source, so the same commands give the same game on every platform.

## How a game goes

1. Every seat starts with five dice. `seats <n>` picks 2 to 6 seats before the first roll.
2. Each round, every seat still in the game runs `roll <salt>`. Its dice come from the SHA-256 of `seed|round|seat|salt`, so nobody picks their own dice, and the seat commits to them as the SHA-256 of `salt|round|dice`. Bidding opens once every seat has committed.
3. On your turn, `bid <quantity> <face>` claims that at least that many dice on the table show that face. A bid must raise the last one: more dice, or the same number of a higher face.
4. Instead of bidding, `liar` (or `call`) challenges the last bid. Every seat's dice and salt are revealed and checked against its commitment. If the bid holds, the caller loses a die; if not, the bidder does.
5. The seat that lost a die opens the next round. A seat with no dice is out, and the last seat with dice wins.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p6` or `as spectator`.

- A seat sees its own dice, and only the dice count and commitment of every other seat.
- A spectator sees counts and commitments only.
- The journal records each commitment, bid and reveal. Dice reach it only when a call reveals them, each with `ok` or `mismatch`.
- Records carry the counts, commitments and journal, never unrevealed dice or salts.

The commitment is a plain SHA-256 in Roc, checked against the FIPS 180-2 test vectors. Dice use only hash bytes below 252, so every face is equally likely.

## Commands

| Command                    | Effect                                                    |
| -------------------------- | --------------------------------------------------------- |
| `as p1..p6\|spectator`     | Choose the viewer                                         |
| `seats <2-6>`              | Set the number of seats before the first roll             |
| `roll <salt>`              | Roll and commit; the salt is 8 to 64 of `a-z 0-9 - _`     |
| `bid <quantity> <face>`    | Raise the bid, on your turn                               |
| `liar`, `call`             | Challenge the last bid, on your turn                      |
| `reset`                    | Start a new game with the same seats                      |
| `help`, `quit`             | Show the commands, or end the session                     |

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/liars-dice/core/main.roc
bash apps/liars-dice/program/build.sh
bash apps/liars-dice/web/build.sh
bash apps/liars-dice/stdio/build.sh
```
