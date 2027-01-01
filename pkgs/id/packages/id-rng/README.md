# id-rng

Pure deterministic game replay. This package has no dependencies. It
does not provide secret randomness or read clocks, files, or the host.

- `Rng.initialize(seed)` maps a fresh zero seed to the legacy dice-game
  seed; all nonzero seeds remain unchanged.
- `Rng.step(state)` performs the existing unsigned 64-bit xorshift
  transition (left 13, right 7, left 17). The zero-state recovery rule
  differs from initialisation by design. When resuming, pass a saved
  state to the next transition rather than treating it as a new seed.
- `Rng.park_miller_step(state)` provides the existing 48271 transition for
  seeded maze and cave games. It preserves raw zero and does not replace
  the xorshift stream or choose an app's fresh seed.
- `Rng.midway_card_step(state)` preserves the legacy offset (+31) transition used by Midway card deals. It is distinct from ordinary Park–Miller and is not secret randomness.
- `Rng.park_miller_draw(state, count)` steps the 48271 stream and returns a
  zero-based index below a positive count, rejecting the top sliver of the
  31-bit range so every index is equally likely. It is the sampler the seeded
  Midway puzzles deal with, so moving a game onto it keeps its streams. A zero
  count returns `Err(EmptyRange)`, a state that steps to zero returns
  `Err(ZeroState)`, and 64 rejections in a row return `Err(RejectionLimit)`.
- `Rng.park_miller_sample(state, count)` is the same draw as a plain record,
  `{ rng, index }`, for games that keep only the next state and the index. It
  returns index 0 with the state unchanged where `park_miller_draw` would
  return an error.
- `Rng.advance_steps(state, count)` and `Rng.advance_park_miller_steps(state, count)`
  advance their respective streams by up to 4096 steps (`Err(TooManySteps)` above
  4096); zero steps leaves the state unchanged.
- `Rng.roll_six(state)` advances once and returns both the new state
  and a face in 1–6. The modulo projection preserves existing games'
  streams; it is not an unbiased sampler.
- `Rng.roll_sixes(state, count)` returns up to 64 six-sided rolls in
  replay order and the final state. A zero count leaves the state intact;
  larger requests return `Err(TooManyRolls)`.
- `Rng.draw_index(state, count)` advances once and returns a zero-based
  index below a positive count. A zero count returns `Err(EmptyRange)`
  instead of advancing or taking a remainder. Use the returned state before
  the next draw. Shrinking counts can reproduce existing card-game index
  streams without changing seed derivation or dealing order.
- `Rng.draw_indices(state, bounds)` runs up to 64 legacy draws in caller
  order, returning `Err(TooManyDraws)` above 64 or `Err(EmptyRangeAt(index))`
  on the first zero bound without producing a partial result.

- `Rng.draw_balanced_index(state, count)` uses bounded rejection sampling
  (at most 64 attempts) for new game rules, returning `Err(EmptyRange)` on
  zero or `Err(RejectionLimit)` if the attempt budget expires. Save the
  returned state; do not assume one transition per accepted draw or switch
  an existing replay to this API.
- `Rng.draw_balanced_indices(state, bounds)` accepts up to 64 bounds and
  returns `Err(TooManyDraws)`, `Err(EmptyRangeAt(index))`, or
  `Err(RejectionLimitAt(index))` at the first invalid or unfulfilled bound.
  An empty batch leaves the state untouched, and a refused batch returns no
  result.
- `Rng.legacy_deal_order(state, deck)` and `Rng.legacy_deal_prefix(state, deck, count)`
  retain the Bridge/Hearts source-order removal sequence, capping decks at
  256 cards (`Err(TooManyCards)`) and refusing `count > List.len(deck)` with
  `Err(TooManyDraws)`. To resume a `legacy_deal_prefix`, keep both the
  returned RNG state and the undealt cards in their existing order.
- `Rng.balanced_deal_prefix(state, deck, count)` and `Rng.balanced_deal_order(state, deck)`
  provide the opt-in balanced rejection-sampling deal equivalents for new
  deterministic games, capping decks at 256 cards (`Err(TooManyCards)`),
  refusing `count > List.len(deck)` on prefix deals (`Err(TooManyDraws)`),
  reporting `Err(RejectionLimitAt(index))` on rejection exhaustion, and
  preserving zero state on empty draws.
- `Rng.flip_coin(state)` advances the legacy xorshift stream once and returns
  `{ state, heads }` with `heads` true when the new state is even.
- `Rng.draw_inclusive(state, low, high)` draws one value in the inclusive
  `[low, high]` interval from the legacy modulo stream (handling the full
  `[0, U64.max]` span directly), refusing inverted bounds (`low > high`) with
  `Err(InvalidRange)` without mutating state.
- `Rng.draw_balanced_inclusive(state, low, high)` draws one value in the
  inclusive `[low, high]` interval using bounded rejection sampling via
  `draw_balanced_index`, returning `Err(InvalidRange)` on inverted bounds or
  `Err(RejectionLimit)` if the attempt budget expires.
- `Rng.choose(state, items)` picks one element from a non-empty list using
  `draw_index`, returning `Err(EmptyList)` on an empty list.
- `Rng.choose_balanced(state, items)` picks one element from a non-empty list
  using `draw_balanced_index`, returning `Err(EmptyList)` on an empty list or
  `Err(RejectionLimit)` if the attempt budget expires.
- `Rng.flip_coins(state, count)` flips up to 64 coins using the legacy
  xorshift replay stream in draw order (`Err(TooManyFlips)` above 64); zero
  flips preserve even a raw zero state.
- `Rng.roll_die(state, sides)` rolls an N-sided die (`1..=sides`) via
  `draw_index` (legacy modulo stream), returning `Err(InvalidSides)` when
  `sides` is zero.
- `Rng.roll_balanced_die(state, sides)` rolls an N-sided die (`1..=sides`)
  via `draw_balanced_index`, returning `Err(InvalidSides)` when `sides` is
  zero or `Err(RejectionLimit)` if the attempt budget expires.
- `Rng.draw_bool(state)` advances the legacy xorshift stream once and
  returns `{ state, value }` with `value` true when `next % 2 == 1`.
- `Rng.draw_range(state, min, max)` advances once and draws an inclusive
  value in `[min, max]` using modulo projection (safe across the full `U64`
  span), returning `Err(EmptyRange)` when `min > max`.
- `Rng.draw_balanced_range(state, min, max)` draws an unbiased inclusive
  value in `[min, max]` via bounded rejection sampling (safe across the
  full `U64` span), returning `Err(EmptyRange)` when `min > max` or
  `Err(RejectionLimit)` if the attempt budget expires.

## Low-level exported helpers

In addition to the high-level replay and deal APIs above, [`Rng.roc`](Rng.roc) exports five low-level helper functions:

- `Rng.park_miller_balanced : U64, U64, U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, ZeroState, RejectionLimit])` — bounded Park–Miller rejection-sampling loop `(state, count, accept_limit, remaining)` backing `park_miller_draw`.
- `Rng.advance_bounded : U64, U64, (U64 -> U64) -> Try(U64, [TooManySteps])` — generic bounded step advancer capped at `4096` transitions, used by `advance_steps` and `advance_park_miller_steps`.
- `Rng.advance_raw : U64, U64, (U64 -> U64) -> U64` — unbounded recursive transition helper `(state, remaining, transition)` invoked by `advance_bounded`.
- `Rng.draw_balanced : U64, U64, U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, RejectionLimit])` — bounded xorshift rejection-sampling loop `(state, count, accept_limit, remaining)` backing `draw_balanced_index`.
- `Rng.draw_legacy_prefix : U64, List(a), U64 -> { state : U64, cards : List(a), left : List(a) }` — unchecked legacy prefix-deal loop backing `legacy_deal_prefix` after deck-size and count validation.

Run with the repository-pinned Roc compiler on Fleet:

    roc test pkgs/id/packages/id-rng/tests/package.roc

The [package manifest](package.roc) exposes `Rng` with no dependencies ([`Rng.roc`](Rng.roc) carries 13 inline `expect` assertions). The [external consumer](tests/Consumer.roc) (78 `expect` assertions) pins
fixed seed and step vectors, split replay from a saved state, and a bounded
non-repetition check. The latter is a sanity check, not a proof of the full
period. The [test manifest](tests/package.roc) also runs [`RngInvariants0629z`](tests/RngInvariants0629z.roc) (6 `expect` assertions) and [`RngScale1533z`](tests/RngScale1533z.roc) (5 `expect` assertions).
This package does not migrate app adapters or change saved formats.
