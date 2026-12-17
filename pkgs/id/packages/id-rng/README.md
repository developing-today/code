# id-rng

Pure deterministic game replay. This package has no dependencies. It
does not provide secret randomness or read clocks, files, or the host.

- `Rng.initialize(seed)` maps a fresh zero seed to the legacy dice-game
  seed; all nonzero seeds remain unchanged.
- `Rng.step(state)` performs the existing unsigned 64-bit xorshift
  transition (left 13, right 7, left 17). The zero-state recovery rule
  differs from initialisation by design. When resuming, pass a saved
  state to the next transition rather than treating it as a new seed.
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

The [external consumer](tests/Consumer.roc) pins fixed seed and step
vectors, split replay from a saved state, and a bounded non-repetition
check. The latter is a sanity check, not a proof of the full period.
This package does not migrate app adapters or change saved formats.
