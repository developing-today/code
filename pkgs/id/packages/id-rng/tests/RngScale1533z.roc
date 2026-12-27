# Strictly additive Rng multi-step, deal-bijection, and Park-Miller boundary tests (Refs #5199).
import rng.Rng

RngScale1533z := {}.{}

expect {
    # advance_steps composes additively and enforces the exact 4096-step cap.
    seed = Rng.initialize(1337)
    match (
        Rng.advance_steps(seed, 1000),
        Rng.advance_steps(seed, 4096),
        Rng.advance_steps(seed, 4097),
    ) {
        (Ok(mid), Ok(full), Err(TooManySteps)) => match Rng.advance_steps(mid, 3096) {
            Ok(resumed) => resumed == full and full != seed
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    # draw_balanced_indices splits cleanly into prefix + suffix and enforces 64-draw cap.
    seed = Rng.initialize(99)
    first_bounds = [6.U64, 12, 20, 100]
    second_bounds = [2.U64, 52, 7, 1]
    all_bounds = List.concat(first_bounds, second_bounds)
    match (
        Rng.draw_balanced_indices(seed, first_bounds),
        Rng.draw_balanced_indices(seed, all_bounds),
        Rng.draw_balanced_indices(seed, List.repeat(6.U64, 65)),
    ) {
        (Ok(p), Ok(whole), Err(TooManyDraws)) => match Rng.draw_balanced_indices(p.state, second_bounds) {
            Ok(s) => List.concat(p.indices, s.indices) == whole.indices and s.state == whole.state
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    # balanced_deal_order is a bijection over 16 items and matches balanced_deal_prefix(16).
    items = List.map_with_index(List.repeat(0.U8, 16), |_, i| i)
    seed = Rng.initialize(2026)
    match (Rng.balanced_deal_order(seed, items), Rng.balanced_deal_prefix(seed, items, 16)) {
        (Ok(order), Ok(pref)) =>
            order.state == pref.state
                and order.cards == pref.cards
                and List.is_empty(pref.remaining)
                and List.len(order.cards) == 16
                and List.all(items, |item| List.len(List.keep_if(order.cards, |c| c == item)) == 1)
        _ => Bool.False
    }
}

expect {
    # Park-Miller advance_park_miller_steps composes additively and matches park_miller_step.
    s0 = 777.U64
    s1 = Rng.park_miller_step(s0)
    s2 = Rng.park_miller_step(s1)
    s3 = Rng.park_miller_step(s2)
    match (
        Rng.advance_park_miller_steps(s0, 3),
        Rng.advance_park_miller_steps(s1, 2),
        Rng.advance_park_miller_steps(s0, 4097),
    ) {
        (Ok(a), Ok(b), Err(TooManySteps)) => a == s3 and b == s3
        _ => Bool.False
    }
}

expect {
    # park_miller_sample falls back safely on zero state or zero bound without crashing.
    Rng.park_miller_sample(0, 10) == { rng: 0, index: 0 }
        and Rng.park_miller_sample(2147483647, 10) == { rng: 2147483647, index: 0 }
        and Rng.park_miller_sample(42, 0) == { rng: 42, index: 0 }
}
