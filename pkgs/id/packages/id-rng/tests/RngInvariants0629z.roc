# Strictly additive id-rng xorshift64 and Park-Miller invariant tests (Refs #5199).
import rng.Rng

RngInvariants0629z := {}.{}

# Seed normalization and legacy zero-state recovery in xorshift64 step.
expect Rng.initialize(0) == 2685821657736338717
    and Rng.initialize(42) == 42
    and Rng.step(0) == Rng.step(88172645463325252)
    and Rng.step(0) != 0

# Zero-step advance preserves raw state; multi-step advance matches iterated step.
expect Rng.advance_steps(0, 0) == Ok(0)
    and Rng.advance_steps(123, 2) == Ok(Rng.step(Rng.step(123)))
    and Rng.advance_park_miller_steps(0, 0) == Ok(0)

# roll_sixes preserves zero-roll state, enforces 64-roll cap, and matches roll_six chaining.
expect Rng.roll_sixes(77, 0) == Ok({ state: 77, faces: [] })
    and Rng.roll_sixes(77, 65) == Err(TooManyRolls)

expect {
    r1 = Rng.roll_six(77)
    r2 = Rng.roll_six(r1.state)
    r3 = Rng.roll_six(r2.state)
    match Rng.roll_sixes(77, 3) {
        Ok(batch) =>
            batch.state == r3.state
                and batch.faces == [r1.face, r2.face, r3.face]
                and List.all(batch.faces, |f| f >= 1 and f <= 6)
        Err(_) => Bool.False
    }
}

# Empty-range guards and unit-bound balanced draw behavior.
expect Rng.draw_index(99, 0) == Err(EmptyRange)
    and Rng.draw_balanced_index(99, 0) == Err(EmptyRange)
    and Rng.draw_balanced_index(99, 1) == Ok({ state: Rng.step(99), index: 0 })

# Park-Miller modulus reduction, zero-state refusal, and deterministic first draw.
expect Rng.park_miller_step(0) == 0
    and Rng.park_miller_step(2147483647) == 0
    and Rng.park_miller_step(1) == 48271
    and Rng.park_miller_draw(0, 6) == Err(ZeroState)
    and Rng.park_miller_draw(1, 0) == Err(EmptyRange)
    and Rng.park_miller_draw(1, 10) == Ok({ state: 48271, index: 0 })
