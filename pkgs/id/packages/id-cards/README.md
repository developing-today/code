# id-cards

Pure 52-card deck helpers for Roc card games. It depends only on
[id-rng](../id-rng/README.md) and reads no clock, files or host.

- `Cards.fresh_deck` is the numbers 0–51. `Cards.suit(card)` is
  `card / 13` (spades, hearts, diamonds, clubs), `Cards.rank(card)` is
  `card % 13 + 1`, and `Cards.text(card)` gives two letters such as `TC`.
- `Cards.shuffle(state)` is Patience's Fisher–Yates deal: positions 51
  down to 1, one `Rng.step` each, swapping with `next % (i + 1)`. Pass
  `Rng.initialize(seed)` for a fresh game.
- `Cards.draw_shuffle(state)` is the Hearts, Spades and Bridge deal: 52
  draws without replacement, one `Rng.step` each, taking
  `(next / 1024) % remaining`. Those apps mix their seed and hand number
  and step once before passing the state.
- Both return `{ state, deck }`, so a game can keep drawing from the same
  stream.
- `Cards.deal_round(deck, seats)` gives card `k` to seat `k % seats`.
  `Cards.deal_piles(deck, sizes)` cuts consecutive piles and returns the
  rest as a last pile.
- `Cards.project(hands, viewer)` shows one viewer their own cards and
  only a count for every other hand.

Both shuffles keep the existing apps' streams for replay. Their modulo
picks are slightly biased; they are not a source of secret or fair
randomness.

The [external consumer](tests/Consumer.roc) checks that a fresh deck has
52 unique cards, that both shuffles are deterministic permutations
pinned to Patience's and Bridge's existing deals, and that dealing
partitions the deck. Patience and Bridge deal through this package.
