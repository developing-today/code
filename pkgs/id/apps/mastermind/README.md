# Mastermind (mastermind)

Mastermind on `roc-world`, `roc-web-wasm` and `roc-stdio`: break a secret code of four pegs over six colours in ten guesses, with the code kept out of the breaker's view until the game ends. Part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each code is drawn from the match seed and the game number, so the same commands give the same game on every platform. The seed is the world seed, or the number given to `new <seed>`.

## How a game goes

1. Colours are red, green, blue, yellow, orange and purple, written `R G B Y O P`. A code may repeat a colour.
2. `guess RGBY` (or `guess r g b y`) scores a guess with black pegs for the right colour in the right place and white pegs for a right colour in the wrong place. A colour is never counted more often than the code holds it: against `RGBY`, the guess `RRRR` scores one black and no white.
3. Four black pegs win. A tenth guess that misses loses, and the code is shown.
4. `next` deals the next code once a game is over. The tally counts games won and lost and the guesses spent on the wins.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as maker` or `as spectator`.

- The breaker `p1` and a spectator see every guess and its pegs, but the code only once the game is over.
- The `maker` sees the code all along. Only `p1` can guess.
- Records carry the guesses, their pegs, the tally and the journal, and name the code only once the game is over.
- A snapshot is the seed and the accepted moves. Restore replays them, so every code is the one the seed drew, and a move list that does not replay is refused.

## Commands

| Command | Effect |
| --- | --- |
| `as p1\|maker\|spectator` | Choose the viewer |
| `guess <code>` | Score four of `R G B Y O P` |
| `next` | Deal the next code after a game ends |
| `new <seed>` | Start a new match |
| `help` / `quit` | Show the commands / leave |

## Surfaces

- `program/` runs on `roc-world`.
- `web/` builds `web/mastermind-web.wasm` for `roc-web-wasm`; the page buttons send `next`, `new 1` and `help`.
- `stdio/` reads one command per line and prints the viewer's board after each.
