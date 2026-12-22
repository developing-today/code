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
- `Rng.advance_steps(state, count)` skips up to 4,096 raw xorshift64 `step`
  transitions without building a draw history (`count > 4096` returns
  `Err(TooManySteps)`). Zero steps preserve the raw state; this does not
  skip balanced draws, which consume a variable number of transitions.
- `Rng.advance_park_miller_steps(state, count)` advances a Park–Miller
  checkpoint by up to 4,096 raw steps (`count > 4096` returns
  `Err(TooManySteps)`), preserving the exact stored value on zero steps.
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
- `Rng.draw_indices(state, bounds)` draws one index per supplied bound
  using the legacy modulo stream (up to 64 draws; larger batches return
  `Err(TooManyDraws)`). A zero bound returns `Err(EmptyRangeAt(index))`
  with no partial result, and an empty list preserves the raw state.

- `Rng.draw_balanced_index` uses bounded rejection sampling for new game
  rules. It can advance more than once before accepting an index and can
  report `RejectionLimit`. Save the returned state; do not assume one
  transition per accepted draw or switch an existing replay to this API.
- `Rng.draw_balanced_indices` accepts up to 64 bounds and stops at the first
  invalid or unfulfilled bound, reporting its zero-based index. An empty
  batch leaves the state untouched, and a refused batch returns no result.
- `Rng.legacy_deal_order` retains the Bridge/Hearts source-order removal
  sequence. To resume a `legacy_deal_prefix`, keep both the returned RNG
  state and the undealt cards in their existing order.
- `Rng.balanced_deal_prefix` and `Rng.balanced_deal_order` provide the
  opt-in balanced rejection-sampling deal equivalents for new deterministic
  games, capping decks at 256 cards and preserving zero state on empty draws.

The [external consumer](tests/Consumer.roc) pins fixed seed and step
vectors, split replay from a saved state, and a bounded non-repetition
check. The latter is a sanity check, not a proof of the full period.
This package does not migrate app adapters or change saved formats.
