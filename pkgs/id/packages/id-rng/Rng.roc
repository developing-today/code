## Preserve the portable xorshift64 stream shared by Craps, Farkle and Yacht.
Rng := {}.{
    ## Normalise only a fresh game seed. Resumed games use their saved state.
    initialize : U64 -> U64
    initialize = |seed| if seed == 0 { 2685821657736338717 } else { seed }

    ## Raw state transition. Zero state has a distinct legacy recovery constant.
    step : U64 -> U64
    step = |state| {
        s = if state == 0 { 88172645463325252 } else { state }
        a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
        b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
        U64.bitwise_xor(b, U64.shl_wrap(b, 17))
    }

    ## The Park–Miller step with multiplier 48271, used by seeded maze
    ## and cave games. Zero stays zero; choose start-state policy in the
    ## app. Reduce before multiplication so the full U64 input is safe.
    ## This deterministic transition is not for security-sensitive use.
    park_miller_step : U64 -> U64
    park_miller_step = |state| {
        modulus = 2147483647.U64
        ((state % modulus) * 48271) % modulus
    }

    ## A balanced index draw on the Park–Miller stream, as the seeded
    ## Midway puzzles deal: step once, take raw = state - 1, and accept it
    ## only below the largest multiple of count under 2147483646, so every
    ## index is equally likely. Return the accepted state for the next draw.
    ## A zero state never moves, so it is refused. Stop after 64 rejected
    ## steps. This is deterministic replay support, not secret randomness.
    park_miller_draw : U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, ZeroState, RejectionLimit])
    park_miller_draw = |state, count| {
        if count == 0 { Err(EmptyRange) }
        else { park_miller_balanced(state, count, 2147483646 - 2147483646 % count, 64) }
    }

    ## `park_miller_draw` for games that keep going on a refused draw: the
    ## next state as `rng` and the index, or the same state and index 0.
    park_miller_sample : U64, U64 -> { rng : U64, index : U64 }
    park_miller_sample = |state, count| {
        drawn = park_miller_draw(state, count) ?? { state, index: 0 }
        { rng: drawn.state, index: drawn.index }
    }

    park_miller_balanced : U64, U64, U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, ZeroState, RejectionLimit])
    park_miller_balanced = |state, count, accept_limit, remaining| {
        next = park_miller_step(state)
        if next == 0 { Err(ZeroState) }
        else if next - 1 < accept_limit { Ok({ state: next, index: (next - 1) % count }) }
        else if remaining <= 1 { Err(RejectionLimit) }
        else { park_miller_balanced(next, count, accept_limit, remaining - 1) }
    }

    ## Skip raw state transitions without building a draw history.
    ## This does not skip balanced draws, which consume a variable
    ## number of transitions. Zero transitions preserve the raw state.
    advance_steps : U64, U64 -> Try(U64, [TooManySteps])
    advance_steps = |state, count| {
        advance_bounded(state, count, step)
    }

    ## Advance a Park–Miller game checkpoint by at most 4,096 raw steps.
    ## Zero steps preserve the exact stored value, not a normalized seed.
    ## This is deterministic replay support, not security-sensitive randomness.
    advance_park_miller_steps : U64, U64 -> Try(U64, [TooManySteps])
    advance_park_miller_steps = |state, count| {
        advance_bounded(state, count, park_miller_step)
    }

    advance_bounded : U64, U64, (U64 -> U64) -> Try(U64, [TooManySteps])
    advance_bounded = |state, count, transition| {
        if count > 4096 { Err(TooManySteps) }
        else { Ok(advance_raw(state, count, transition)) }
    }

    advance_raw : U64, U64, (U64 -> U64) -> U64
    advance_raw = |state, remaining, transition| {
        if remaining == 0 { state }
        else { advance_raw(transition(state), remaining - 1, transition) }
    }

    ## Advance once and project that state to a die face. Retain modulo
    ## projection for replay compatibility rather than resampling.
    roll_six : U64 -> { state : U64, face : U64 }
    roll_six = |state| {
        next = step(state)
        { state: next, face: 1 + next % 6 }
    }

    ## Roll up to 64 dice using the existing replay stream and return
    ## faces in draw order. Zero rolls leave even a raw zero state alone.
    roll_sixes : U64, U64 -> Try({ state : U64, faces : List(U64) }, [TooManyRolls])
    roll_sixes = |state, count| {
        if count > 64 {
            Err(TooManyRolls)
        } else {
            Ok(List.fold(List.repeat(0.U8, count), { state, faces: [] }, |acc, _| {
                rolled = roll_six(acc.state)
                { state: rolled.state, faces: List.append(acc.faces, rolled.face) }
            }))
        }
    }

    ## Advance once and choose a zero-based index below a nonzero count.
    ## This is the legacy modulo stream, not uniform or secret randomness.
    draw_index : U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange])
    draw_index = |state, count| if count == 0 {
        Err(EmptyRange)
    } else {
        next = step(state)
        Ok({ state: next, index: next % count })
    }

    ## Opt-in balanced range projection for new deterministic games. Accept
    ## only an exact multiple of count from the nonzero state space, divided
    ## evenly among indices. Return the last accepted state for replay.
    ## This is not cryptographic or independent randomness. Stop after 64
    ## steps; an exhausted draw returns no partial result.
    draw_balanced_index : U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, RejectionLimit])
    draw_balanced_index = |state, count| {
        if count == 0 { Err(EmptyRange) }
        else {
            maximum = 18446744073709551615.U64
            accept_limit = maximum - maximum % count
            draw_balanced(state, count, accept_limit, 64)
        }
    }

    draw_balanced : U64, U64, U64, U64 -> Try({ state : U64, index : U64 }, [EmptyRange, RejectionLimit])
    draw_balanced = |state, count, accept_limit, remaining| {
        if remaining == 0 { Err(RejectionLimit) }
        else {
            next = step(state)
            if next <= accept_limit {
                Ok({ state: next, index: (next - 1) % count })
            } else {
                draw_balanced(next, count, accept_limit, remaining - 1)
            }
        }
    }

    ## Draw one index for each supplied range, using the same legacy stream
    ## as individual draws. At most 64 draws; a zero bound reports its index
    ## and returns no partial result. An empty list preserves the raw state.
    draw_indices : U64, List(U64) -> Try({ state : U64, indices : List(U64) }, [TooManyDraws, EmptyRangeAt(U64)])
    draw_indices = |state, bounds| {
        count = List.len(bounds)
        if count > 64 {
            Err(TooManyDraws)
        } else {
            List.fold_with_index(bounds, Ok({ state, indices: List.with_capacity(count) }), |acc, bound, index|
                match acc {
                    Err(EmptyRangeAt(at)) => Err(EmptyRangeAt(at))
                    Err(TooManyDraws) => Err(TooManyDraws)
                    Ok(previous) => match draw_index(previous.state, bound) {
                        Err(EmptyRange) => Err(EmptyRangeAt(index))
                        Ok(draw) => Ok({ state: draw.state, indices: List.append(previous.indices, draw.index) })
                    }
                })
        }
    }

    ## At most 64 balanced draws, in caller order. Each draw starts from
    ## the previous accepted state. A failure reports its zero-based index
    ## without yielding partial results; this is not secret randomness.
    draw_balanced_indices : U64, List(U64) -> Try(
        { state : U64, indices : List(U64) }, [TooManyDraws, EmptyRangeAt(U64), RejectionLimitAt(U64)])
    draw_balanced_indices = |state, bounds| {
        count = List.len(bounds)
        if count > 64 {
            Err(TooManyDraws)
        } else {
            List.fold_with_index(bounds, Ok({ state, indices: List.with_capacity(count) }), |acc, bound, index|
                match acc {
                    Err(EmptyRangeAt(at)) => Err(EmptyRangeAt(at))
                    Err(RejectionLimitAt(at)) => Err(RejectionLimitAt(at))
                    Err(TooManyDraws) => Err(TooManyDraws)
                    Ok(previous) => match draw_balanced_index(previous.state, bound) {
                        Err(EmptyRange) => Err(EmptyRangeAt(index))
                        Err(RejectionLimit) => Err(RejectionLimitAt(index))
                        Ok(draw) => Ok({ state: draw.state, indices: List.append(previous.indices, draw.index) })
                    }
                })
        }
    }

    ## Reproduce the source-order removal deal used by legacy Bridge/Hearts.
    ## Supply the caller's existing post-salt RNG state. Step once per card,
    ## discard the low ten bits, pick by modulo and remove the chosen card.
    ## This is replay compatibility, not unbiased or secret randomness.
    legacy_deal_order : U64, List(a) -> Try({ state : U64, cards : List(a) }, [TooManyCards])
    legacy_deal_order = |state, deck| {
        count = List.len(deck)
        if count > 256 {
            Err(TooManyCards)
        } else {
            result = draw_legacy_prefix(state, deck, count)
            Ok({ state: result.state, cards: result.cards })
        }
    }

    ## Draw exactly count cards, preserving source order among the survivors.
    ## Supply the returned state and remaining cards to continue the same deal.
    ## A zero draw preserves even a raw zero state.
    legacy_deal_prefix : U64, List(a), U64 -> Try({ state : U64, cards : List(a), remaining : List(a) }, [TooManyCards, TooManyDraws])
    legacy_deal_prefix = |state, deck, count| {
        size = List.len(deck)
        if size > 256 {
            Err(TooManyCards)
        } else if count > size {
            Err(TooManyDraws)
        } else {
            result = draw_legacy_prefix(state, deck, count)
            Ok({ state: result.state, cards: result.cards, remaining: result.left })
        }
    }

    ## Draw without replacement for new deterministic games. Keep both
    ## the accepted RNG state and ordered survivors to resume. This is
    ## not the old bridge/heart deal or a source of secret randomness.
    balanced_deal_prefix : U64, List(a), U64 -> Try({ state : U64, cards : List(a), remaining : List(a) },
        [TooManyCards, TooManyDraws, RejectionLimitAt(U64)])
    balanced_deal_prefix = |state, deck, count| {
        size = List.len(deck)
        if size > 256 { Err(TooManyCards) }
        else if count > size { Err(TooManyDraws) }
        else {
            List.fold_with_index(List.take_first(deck, count), Ok({ state, cards: [], remaining: deck }), |prior, fallback, index|
                match prior {
                    Err(reason) => Err(reason)
                    Ok(current) => match draw_balanced_index(current.state, List.len(current.remaining)) {
                        Err(_) => Err(RejectionLimitAt(index))
                        Ok(draw) => {
                            card = List.get(current.remaining, draw.index) ?? fallback
                            survivors = List.concat(List.take_first(current.remaining, draw.index),
                                List.drop_first(current.remaining, draw.index + 1))
                            Ok({ state: draw.state, cards: List.append(current.cards, card), remaining: survivors })
                        }
                    }
                })
        }
    }

    ## Deal every card in the deck without replacement using balanced
    ## rejection sampling. Matches `balanced_deal_prefix(state, deck, List.len(deck))`
    ## without returning an always-empty survivor list. An empty deck preserves
    ## even a raw zero state.
    balanced_deal_order : U64, List(a) -> Try({ state : U64, cards : List(a) }, [TooManyCards, RejectionLimitAt(U64)])
    balanced_deal_order = |state, deck| {
        match balanced_deal_prefix(state, deck, List.len(deck)) {
            Ok(result) => Ok({ state: result.state, cards: result.cards })
            Err(TooManyCards) => Err(TooManyCards)
            Err(TooManyDraws) => Err(TooManyCards)
            Err(RejectionLimitAt(index)) => Err(RejectionLimitAt(index))
        }
    }

    ## Advance once and return a deterministic coin flip from the legacy stream.
    flip_coin : U64 -> { state : U64, heads : Bool }
    flip_coin = |state| {
        next = step(state)
        { state: next, heads: next % 2 == 0 }
    }

    ## Draw one value in the inclusive `[low, high]` interval using the legacy
    ## modulo stream. Refuses inverted bounds without mutating state.
    draw_inclusive : U64, U64, U64 -> Try({ state : U64, value : U64 }, [InvalidRange])
    draw_inclusive = |state, low, high| {
        if low > high {
            Err(InvalidRange)
        } else if low == 0 and high == 18446744073709551615 {
            next = step(state)
            Ok({ state: next, value: next })
        } else {
            next = step(state)
            span = high - low + 1
            Ok({ state: next, value: low + next % span })
        }
    }

    ## Draw one value in the inclusive `[low, high]` interval using balanced
    ## rejection sampling. Refuses inverted bounds without mutating state.
    draw_balanced_inclusive : U64, U64, U64 -> Try({ state : U64, value : U64 }, [InvalidRange, RejectionLimit])
    draw_balanced_inclusive = |state, low, high| {
        if low > high {
            Err(InvalidRange)
        } else if low == 0 and high == 18446744073709551615 {
            next = step(state)
            Ok({ state: next, value: next })
        } else {
            match draw_balanced_index(state, high - low + 1) {
                Err(EmptyRange) => Err(InvalidRange)
                Err(RejectionLimit) => Err(RejectionLimit)
                Ok(draw) => Ok({ state: draw.state, value: low + draw.index })
            }
        }
    }

    ## Pick one element from a non-empty list using `draw_index`.
    choose : U64, List(a) -> Try({ state : U64, item : a }, [EmptyList])
    choose = |state, items| match List.get(items, 0) {
        Err(_) => Err(EmptyList)
        Ok(fallback) => match draw_index(state, List.len(items)) {
            Err(EmptyRange) => Err(EmptyList)
            Ok(draw) => Ok({ state: draw.state, item: List.get(items, draw.index) ?? fallback })
        }
    }

    ## Pick one element from a non-empty list using `draw_balanced_index`.
    choose_balanced : U64, List(a) -> Try({ state : U64, item : a }, [EmptyList, RejectionLimit])
    choose_balanced = |state, items| match List.get(items, 0) {
        Err(_) => Err(EmptyList)
        Ok(fallback) => match draw_balanced_index(state, List.len(items)) {
            Err(EmptyRange) => Err(EmptyList)
            Err(RejectionLimit) => Err(RejectionLimit)
            Ok(draw) => Ok({ state: draw.state, item: List.get(items, draw.index) ?? fallback })
        }
    }

    ## Flip up to 64 coins using the existing replay stream and return results in draw order.
    ## Zero flips preserve even a raw zero state.
    flip_coins : U64, U64 -> Try({ state : U64, flips : List(Bool) }, [TooManyFlips])
    flip_coins = |state, count| {
        if count > 64 {
            Err(TooManyFlips)
        } else {
            Ok(List.fold(List.repeat(0.U8, count), { state, flips: [] }, |acc, _| {
                flipped = flip_coin(acc.state)
                { state: flipped.state, flips: List.append(acc.flips, flipped.heads) }
            }))
        }
    }

    ## Roll an N-sided die (`1..=sides`) using the legacy modulo stream.
    roll_die : U64, U64 -> Try({ state : U64, face : U64 }, [InvalidSides])
    roll_die = |state, sides| match draw_index(state, sides) {
        Err(EmptyRange) => Err(InvalidSides)
        Ok(draw) => Ok({ state: draw.state, face: draw.index + 1 })
    }

    ## Roll an N-sided die (`1..=sides`) using balanced rejection sampling.
    roll_balanced_die : U64, U64 -> Try({ state : U64, face : U64 }, [InvalidSides, RejectionLimit])
    roll_balanced_die = |state, sides| match draw_balanced_index(state, sides) {
        Err(EmptyRange) => Err(InvalidSides)
        Err(RejectionLimit) => Err(RejectionLimit)
        Ok(draw) => Ok({ state: draw.state, face: draw.index + 1 })
    }

    draw_legacy_prefix : U64, List(a), U64 -> { state : U64, cards : List(a), left : List(a) }
    draw_legacy_prefix = |state, deck, count| {
        List.fold(List.take_first(deck, count), { state, left: deck, cards: List.with_capacity(count) }, |acc, fallback| {
            next = step(acc.state)
            pick = (next / 1024) % List.len(acc.left)
            card = List.get(acc.left, pick) ?? fallback
            rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
            { state: next, left: rest, cards: List.append(acc.cards, card) }
        })
    }

    ## Advance once and project parity as a deterministic coin flip.
    draw_bool : U64 -> { state : U64, value : Bool }
    draw_bool = |state| {
        next = step(state)
        { state: next, value: next % 2 == 1 }
    }

    ## Advance once and draw an inclusive value in `[min, max]` using modulo projection.
    ## Fails closed with `Err(EmptyRange)` when `min > max`. Safe across the full `U64` span.
    draw_range : U64, U64, U64 -> Try({ state : U64, value : U64 }, [EmptyRange])
    draw_range = |state, min, max| {
        if min > max {
            Err(EmptyRange)
        } else {
            span = max - min
            if span == 18446744073709551615.U64 {
                next = step(state)
                Ok({ state: next, value: next })
            } else {
                match draw_index(state, span + 1) {
                    Ok(draw) => Ok({ state: draw.state, value: min + draw.index })
                    Err(EmptyRange) => Err(EmptyRange)
                }
            }
        }
    }

    ## Draw an unbiased inclusive value in `[min, max]` via rejection sampling.
    ## Fails closed with `Err(EmptyRange)` when `min > max`.
    draw_balanced_range : U64, U64, U64 -> Try({ state : U64, value : U64 }, [EmptyRange, RejectionLimit])
    draw_balanced_range = |state, min, max| {
        if min > max {
            Err(EmptyRange)
        } else {
            span = max - min
            if span == 18446744073709551615.U64 {
                next = step(state)
                Ok({ state: next, value: next })
            } else {
                match draw_balanced_index(state, span + 1) {
                    Ok(draw) => Ok({ state: draw.state, value: min + draw.index })
                    Err(EmptyRange) => Err(EmptyRange)
                    Err(RejectionLimit) => Err(RejectionLimit)
                }
            }
        }
    }

    ## Choose a single element from a non-empty list using `draw_index`.
    choose : U64, List(a) -> Try({ state : U64, item : a }, [EmptyList])
    choose = |state, items| match List.get(items, 0) {
        Err(_) => Err(EmptyList)
        Ok(fallback) => match draw_index(state, List.len(items)) {
            Err(_) => Err(EmptyList)
            Ok(draw) => Ok({ state: draw.state, item: List.get(items, draw.index) ?? fallback })
        }
    }

    ## Deal an entire deck without replacement using unbiased rejection sampling.
    ## Full-deck companion to `balanced_deal_prefix` (matching `legacy_deal_order`).
    balanced_deal_order : U64, List(a) -> Try({ state : U64, cards : List(a) }, [TooManyCards, RejectionLimitAt(U64)])
    balanced_deal_order = |state, items| match balanced_deal_prefix(state, items, List.len(items)) {
        Ok(result) => Ok({ state: result.state, cards: result.cards })
        Err(TooManyCards) => Err(TooManyCards)
        Err(RejectionLimitAt(index)) => Err(RejectionLimitAt(index))
        Err(TooManyDraws) => Err(TooManyCards)
    }
}

expect {
    s0 = Rng.initialize(42)
    c1 = Rng.flip_coin(s0)
    c2 = Rng.flip_coin(s0)
    c1.state == c2.state and c1.heads == c2.heads and c1.state != s0
}
expect match Rng.draw_inclusive(Rng.initialize(7), 10, 5) {
    Err(InvalidRange) => Bool.True
    _ => Bool.False
}
expect match Rng.draw_inclusive(Rng.initialize(7), 5, 5) {
    Ok(res) => res.value == 5
    Err(_) => Bool.False
}
expect match Rng.draw_balanced_inclusive(Rng.initialize(9), 10, 20) {
    Ok(res) => res.value >= 10 and res.value <= 20
    Err(_) => Bool.False
}
expect match Rng.choose(Rng.initialize(11), []) {
    Err(EmptyList) => Bool.True
    _ => Bool.False
}
expect match Rng.choose(Rng.initialize(11), ["north", "east", "south", "west"]) {
    Ok(res) => res.item == "north" or res.item == "east" or res.item == "south" or res.item == "west"
    Err(_) => Bool.False
}
expect match Rng.choose_balanced(Rng.initialize(13), []) {
    Err(EmptyList) => Bool.True
    _ => Bool.False
}
expect match Rng.choose_balanced(Rng.initialize(13), ["a", "b", "c"]) {
    Ok(res) => res.item == "a" or res.item == "b" or res.item == "c"
    Err(_) => Bool.False
}
expect match Rng.flip_coins(0, 0) {
    Ok(res) => res.state == 0 and List.is_empty(res.flips)
    Err(_) => Bool.False
}
expect match Rng.flip_coins(Rng.initialize(5), 65) {
    Err(TooManyFlips) => Bool.True
    _ => Bool.False
}
expect match Rng.roll_die(Rng.initialize(17), 0) {
    Err(InvalidSides) => Bool.True
    _ => Bool.False
}
expect match Rng.roll_die(Rng.initialize(17), 20) {
    Ok(res) => res.face >= 1 and res.face <= 20
    Err(_) => Bool.False
}
expect match Rng.roll_balanced_die(Rng.initialize(19), 12) {
    Ok(res) => res.face >= 1 and res.face <= 12
    Err(_) => Bool.False
}
