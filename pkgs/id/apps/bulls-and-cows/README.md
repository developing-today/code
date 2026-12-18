# Bulls and Cows

Guess the secret four-digit code — all four digits distinct — in at most twelve guesses. Each guess is scored with bulls (a digit in the right place) and cows (a digit that is in the code but in the wrong place).

## Play

- Send a guess as four distinct digits, for example `1234`. Guesses that are not four distinct digits are rejected without using a turn.
- The history shows every guess with its bulls and cows. Four bulls wins; after twelve guesses the code is revealed and the game is lost.
- Hotseat mode: `set 9876` lets a second player choose the code, then play passes to the guesser. `reset` starts over — with the same seeded code, or the same hotseat code after a `set`.
- The code is never shown in the board or the records while a game is in progress; it is revealed only when the game ends.

## Seeds

The code is dealt deterministically from the seed: a simple stream (61·rng + 1723 mod 10000) picks digits from the shrinking pool 0–9. Seed 0 deals 3572 (hand-checked: the stream 1723, 6826, 8109, 6372 picks the 4th, 5th, 6th, and 3rd remaining digits). The save stores the seed (or the hotseat code) plus the guesses; loading replays them and checks the exact encoding, and bad data restarts at seed zero.
