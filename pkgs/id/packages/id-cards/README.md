# id-cards

Pure 52-card deck helpers for Roc card games. It depends only on
[id-rng](../id-rng/README.md) and reads no clock, files or host.

- `Cards.fresh_deck` is the numbers 0–51. `Cards.suit(card)` is
  `card / 13` (spades, hearts, diamonds, clubs), `Cards.rank(card)` is
  `card % 13 + 1` (ace low), `Cards.is_red(card)` returns `Bool.True` for
  hearts (`1`) and diamonds (`2`), and `Cards.text(card)` gives two
  letters (rank `A, 2–9, T, J, Q, K` then suit `S, H, D, C`, such as
  `TC`), returning `"??"` for `card > 51`.
- `Cards.name_in(card, ranks, suits)` formats a card as two letters from
  caller-supplied rank and suit byte alphabets (`card % 13` into `ranks`,
  `card / 13` into `suits`, falling back to `?` when out of range), such
  as `"23456789TJQKA"` and `"CDSH"`. `Cards.parse_in(written, ranks,
suits)` parses a card in those alphabets case-insensitively (accepting
  `10` for `T`), returning `Try(U64, [NotACard])`.
- `Cards.shuffle(state)` is Patience's Fisher–Yates deal: positions 51
  down to 1, one `Rng.step` each, swapping with `next % (i + 1)`. Pass
  `Rng.initialize(seed)` for a fresh game.
- `Cards.draw_order(cards, state)` draws without replacement over any
  caller-supplied `List(U64)` of card numbers (for example, a 32-card
  Skat deck or a doubled Pinochle deck): one `Rng.step` per card, taking
  `(next / 1024) % remaining`.
- `Cards.draw_shuffle(state)` is the Hearts, Spades and Bridge deal: 52
  draws without replacement via `draw_order(count_up(52), state)`. Those
  apps mix their seed and hand number and step once before passing the
  state.
- `Cards.midway_teaching_shuffle(cards, seed)` preserves Orchard Eights and Crest Tricks: seed zero keeps the teaching order, other seeds use the offset RNG and descending swaps over the caller's rank/suit encoding.
- All three shuffles (`shuffle`, `draw_shuffle`, `draw_order`) return
  `Cards.Shuffled` (`{ state : U64, deck : List(U64) }`), so a game can
  keep drawing from the same stream.
- `Cards.deal_round(deck, seats)` gives card `k` to seat `k % seats`
  (returning `[]` when `seats == 0`). `Cards.deal_piles(deck, sizes)`
  cuts consecutive piles and returns the rest as a last pile.
- `Cards.is_standard_deck(deck)` returns `Bool.True` when `deck` contains
  all 52 standard cards (`0`–`51`) exactly once in any order.
  `Cards.cut(deck, at)` rotates the top `at` cards to the bottom in
  order, returning `deck` unchanged when `at >= List.len(deck)` or
  `deck` is empty. `Cards.draw_top(deck, count)` partitions the top
  `count` cards into `{ drawn, rest }`, drawing short rather than
  inventing cards on a short deck.
- `Cards.burn(deck, count)` partitions up to `count` cards off the top
  into `{ burned, rest }` (burning short on a short deck).
  `Cards.sort_hand(hand)` sorts suit-major then rank-ascending by
  numeric card value without dropping cards past `51`.
  `Cards.cards_of_suit(hand, wanted)` filters a hand to cards whose
  `suit(card) == wanted` in original hand order.
- `Cards.project(hands, viewer)` returns
  `List({ seat : U64, count : U64, cards : List(U64) })`, showing one
  viewer their own cards and empty `cards` (with `count`) for every
  other hand; a viewer past the last seat sees no cards at all.

Both shuffles keep the existing apps' streams for replay. Their modulo
picks are slightly biased; they are not a source of secret or fair
randomness.

The [package manifest](package.roc) exports [`Cards`](Cards.roc) and depends only on [`id-rng`](../id-rng/README.md). The [external consumer](tests/Consumer.roc) (32 `expect` assertions in [`tests/package.roc`](tests/package.roc); 0 inline `expect` assertions in [`Cards.roc`](Cards.roc), 32 total) checks that a fresh deck has
52 unique cards, that both shuffles are deterministic permutations
pinned to Patience's and Bridge's existing deals, and that dealing
partitions the deck. Patience, Bridge, and the other migrated card
games deal through this package.

## Testing

Run package and consumer tests from the repository root:

```sh
roc test pkgs/id/packages/id-cards/package.roc
roc test pkgs/id/packages/id-cards/tests/package.roc
```

## Scheduled CI coverage

Nightly CI checks [`Cards.roc`](Cards.roc) (`sort_hand :` witness, #26157) in
[`scripts-test.yml`](../../../../.github/workflows/scripts-test.yml) (scheduled
daily at `17 7 * * *` UTC plus `workflow_dispatch`, tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).
External consumer checks live in [`tests/Consumer.roc`](tests/Consumer.roc).
