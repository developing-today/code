# Canasta

Four-player partnership Canasta for Plaza on `roc-world`, `roc-web-wasm`, and
line-oriented `roc-stdio`. Team A is p1 and p3, team B is p2 and p4. The game is
dealt from a seeded double deck with four jokers and plays to 5000 points.

## Controls

Commands are for the seat whose turn it is.

- `draw` takes the top card of the stock.
- `pickup 7H 7S` takes the whole discard pile, melding its top card with the
  named cards from the hand. `pickup` alone adds the top card to the team's
  meld of that rank when the pile is not frozen.
- `meld 7H 7S 7C / 2C KH KD` lays down groups separated by slashes. A rank on
  its own, as in `meld 7 2C`, adds the cards to the team's meld of that rank.
- `discard 9C` ends the turn. Discarding or melding the last card goes out.
- `next` deals the next hand once a hand is over.
- `as p1` to `as p4` shows that seat's hand and lets only that seat act;
  `as turn` follows the seat to move, and `as spectator` hides every hand.
- `new` starts the next game; `reset` returns to the seed's first game.

Cards are a rank then a suit: `AC`, `7D`, `10H` or `TH`, `KS`, and `JK` for a
joker. Commands are not case sensitive.

## Rules

- Eleven cards each, dealt from the dealer's left. Red threes are laid down by
  themselves and replaced, from the deal and from the stock, and score 100
  each, 800 for all four, or count against a team with no melds.
- A meld is three or more cards of one rank with at least two natural cards
  and at most three deuces or jokers. Black threes meld only when going out.
- A team's first meld must be worth 15, 50, 90 or 120 points, depending on its
  score (below 0, below 1500, below 3000, or more).
- The pile can be taken only when its top card is natural. A pile holding a
  wild card, or any pile for a team with no melds yet, is frozen and needs two
  natural matching cards from the hand.
- Seven or more cards make a canasta: 500 when natural, 300 when mixed. A
  player may go out only when the team has a canasta, and must keep at least
  two cards after melding otherwise. Going out scores 100.
- At the end of a hand, cards left in both partners' hands count against the
  team. The hand also ends when the stock runs out.

## State and records

`records()` reports the hand, dealer, seat to move, phase, scores, red threes,
each team's melds, hand sizes, stock, pile size and top card, whether the pile
is frozen, the last hand's result, the winner and a hash. No card held in a
hand appears in the records; the view shows one seat's hand at a time.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/canasta/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/program/build.sh
node pkgs/id/apps/canasta/test-web.mjs
```

`test-web.mjs` plays whole games to 5000 on five seeds with a simple test-only
player, mixing in viewer switches and illegal input, and compares the browser
build with an independent JavaScript port after every command, including a
check that no hand leaks into the records.
