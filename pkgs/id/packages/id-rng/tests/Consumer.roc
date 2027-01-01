import rng.Rng

Consumer := {}.{}

ResultRow : { state : U64, faces : List(U64) }

replay : U64, U64 -> ResultRow
replay = |state, count| List.fold(List.repeat(0.U8, count), { state, faces: [] }, |acc, _| {
    rolled = Rng.roll_six(acc.state)
    { state: rolled.state, faces: List.append(acc.faces, rolled.face) }
})

expect Rng.initialize(0) == 2685821657736338717.U64
expect Rng.initialize(3) == 3.U64 and Rng.initialize(18446744073709551615.U64) == 18446744073709551615.U64
expect Rng.step(0) == 8748534153485358512.U64
expect Rng.step(1) == 1082269761.U64
expect Rng.step(18446744073709551615.U64) == 1065361344.U64

expect replay(Rng.initialize(0), 12) == {
    state: 3812374786672744057.U64, faces: [4, 1, 6, 3, 1, 6, 3, 2, 4, 2, 5, 2],
}

expect replay(Rng.initialize(3), 12) == {
    state: 2218958084732182517.U64, faces: [4, 1, 4, 2, 6, 3, 3, 4, 4, 2, 2, 6],
}

expect replay(Rng.initialize(18446744073709551615.U64), 12) == {
    state: 8799670602752514400.U64, faces: [1, 6, 1, 2, 3, 5, 4, 3, 5, 3, 4, 5],
}

expect {
    head = replay(Rng.initialize(42), 5)
    tail = replay(head.state, 7)
    { state: tail.state, faces: List.concat(head.faces, tail.faces) } == replay(Rng.initialize(42), 12)
}

expect {
    initial = { state: 1.U64, seen: [1.U64], ok: Bool.True }
    result = List.fold(List.repeat(0.U8, 512), initial, |acc, _| {
        got = Rng.roll_six(acc.state)
        {
            state: got.state,
            seen: List.append(acc.seen, got.state),
            ok: acc.ok and got.state != 0 and got.face >= 1 and got.face <= 6 and
                !List.any(acc.seen, |prior| prior == got.state),
        }
    })
    result.ok and List.len(result.seen) == 513
}

IndexReplay : { state : U64, indices : List(U64), valid : Bool }

deck_indices : U64 -> IndexReplay
deck_indices = |state| List.fold(
    List.map_with_index(List.repeat(0.U8, 52), |_, index| 52 - index),
    { state, indices: [], valid: Bool.True },
    |acc, count| match Rng.draw_index(acc.state, count) {
        Ok(draw) => {
            state: draw.state,
            indices: List.append(acc.indices, draw.index),
            valid: acc.valid and draw.index < count,
        }
        Err(_) => { ..acc, valid: Bool.False }
    },
)

expect Rng.draw_index(0, 0) == Err(EmptyRange)
expect Rng.draw_index(0, 1) == Ok({ state: 8748534153485358512.U64, index: 0 })
expect Rng.draw_index(1, 18446744073709551615.U64) ==
    Ok({ state: 1082269761.U64, index: 1082269761.U64 })

# Raw modulo API at the legacy game seed states; the actual removal deals
# discard ten low bits and are verified separately below.
expect {
    bridge = deck_indices(8182139620977330329.U64)
    bridge.valid and List.len(bridge.indices) == 52 and
        List.sublist(bridge.indices, { start: 0, len: 6 }) == [24, 50, 43, 39, 36, 32] and
        bridge.state == 12939433855368904297.U64
}

expect {
    hearts = deck_indices(8182139616717523861.U64)
    hearts.valid and List.len(hearts.indices) == 52 and
        List.sublist(hearts.indices, { start: 0, len: 6 }) == [38, 14, 27, 44, 28, 22] and
        hearts.state == 9041584717818282418.U64
}

expect Rng.roll_sixes(0, 0) == Ok({ state: 0, faces: [] })

expect Rng.roll_sixes(0, 1) == Ok({ state: 8748534153485358512.U64, faces: [3] })

expect Rng.roll_sixes(Rng.initialize(0), 12) == Ok({
    state: 3812374786672744057.U64, faces: [4, 1, 6, 3, 1, 6, 3, 2, 4, 2, 5, 2],
})

expect Rng.roll_sixes(42, 64) == Ok(replay(42, 64))

expect Rng.roll_sixes(42, 65) == Err(TooManyRolls) and
    Rng.roll_sixes(42, 18446744073709551615.U64) == Err(TooManyRolls)

deck : List(U64)
deck = List.map_with_index(List.repeat(0.U8, 52), |_, i| i)

expect Rng.legacy_deal_order(8182139620977330329.U64, deck) == Ok({
    state: 12939433855368904297.U64,
    cards: [51,35,25,34,43,15,40,36,5,33,16,49,42,37,50,14,10,26,9,44,30,1,27,11,12,21,17,6,19,8,3,31,22,32,38,41,48,0,46,20,39,23,28,45,29,4,24,47,2,13,18,7],
})

expect Rng.legacy_deal_order(8182139616717523861.U64, deck) == Ok({
    state: 9041584717818282418.U64,
    cards: [31,34,32,50,43,3,4,42,20,37,17,9,19,23,27,35,6,13,41,49,36,45,25,28,0,5,24,11,14,7,8,21,39,2,44,10,47,15,12,18,30,40,48,29,16,51,22,46,33,38,26,1],
})

expect Rng.legacy_deal_order(0, []) == Ok({ state: 0, cards: [] }) and
    Rng.legacy_deal_order(0, ["only"]) == Ok({ state: 8748534153485358512.U64, cards: ["only"] })

expect Rng.legacy_deal_order(1, List.repeat(0.U8, 257)) == Err(TooManyCards)

expect match Rng.legacy_deal_prefix(8182139620977330329.U64, deck, 5) {
    Ok(prefix) => prefix.state == 3149335156464984228.U64 and prefix.cards == [51, 35, 25, 34, 43] and
        prefix.remaining == List.keep_if(deck, |card| !List.any([51, 35, 25, 34, 43], |picked| picked == card))
    _ => Bool.False
}

expect {
    seed = 8182139616717523861.U64
    match (Rng.legacy_deal_prefix(seed, deck, 7), Rng.legacy_deal_order(seed, deck)) {
        (Ok(prefix), Ok(entire)) => match Rng.legacy_deal_order(prefix.state, prefix.remaining) {
            Ok(suffix) => List.concat(prefix.cards, suffix.cards) == entire.cards and suffix.state == entire.state
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect Rng.legacy_deal_prefix(0, ["still here"], 0) == Ok({ state: 0, cards: [], remaining: ["still here"] })

expect Rng.legacy_deal_prefix(0, [1.U8], 2) == Err(TooManyDraws) and
    Rng.legacy_deal_prefix(0, List.repeat(0.U8, 257), 0) == Err(TooManyCards)

expect {
    first = Rng.draw_index(0, 3) ?? crash "valid first bound"
    second = Rng.draw_index(first.state, 17) ?? crash "valid second bound"
    third = Rng.draw_index(second.state, 1) ?? crash "valid last bound"
    Rng.draw_indices(0, [3, 17, 1]) == Ok({
        state: third.state, indices: [first.index, second.index, third.index],
    })
}

expect Rng.draw_indices(0, []) == Ok({ state: 0, indices: [] })

expect Rng.draw_indices(0, List.repeat(1, 64)) == Ok({
    state: replay(0, 64).state, indices: List.repeat(0, 64),
})

expect Rng.draw_indices(7, [4, 19, 0, 21]) == Err(EmptyRangeAt(2))

expect Rng.draw_indices(7, List.repeat(0, 65)) == Err(TooManyDraws)

expect Rng.draw_balanced_index(1, 0) == Err(EmptyRange)
expect Rng.draw_balanced_index(1, 1) == Ok({ state: 1082269761, index: 0 })
expect Rng.draw_balanced_index(1, 18446744073709551615) == Ok({ state: 1082269761, index: 1082269760 })
expect Rng.draw_balanced_index(0, 6) == Ok({ state: 8748534153485358512, index: 1 })

# The first eleven states are above the admissible bound; the twelfth is
# returned, so a resumed caller continues from the accepted state.
expect Rng.draw_balanced_index(9223372036854775808, 9223372036854775809) ==
    Ok({ state: 4475972310441394344, index: 4475972310441394343 })

expect Rng.draw_balanced_index(14627148655744258612, 9223372036854775809) ==
    Ok({ state: 5319744963004221134, index: 5319744963004221133 })

expect {
    start = 9223372036854775808.U64
    wide = 9223372036854775809.U64
    match Rng.draw_balanced_index(4475972310441394344, 6) {
        Err(_) => Bool.False
        Ok(second) => match Rng.draw_balanced_indices(start, [wide, 6, 1]) {
            Err(_) => Bool.False
            Ok(batch) => batch.indices == [4475972310441394343, second.index, 0] and
                batch.state == Rng.step(second.state)
        }
    }
}

expect Rng.draw_balanced_indices(0, []) == Ok({ state: 0, indices: [] })
expect Rng.draw_balanced_indices(1, [7, 0, 6]) == Err(EmptyRangeAt(1))
expect Rng.draw_balanced_indices(1, List.repeat(0, 65)) == Err(TooManyDraws)

expect {
    initial = 9223372036854775808.U64
    wide_bound = 9223372036854775809.U64
    first_part = [wide_bound]
    rest = List.repeat(3.U64, 63)
    match (Rng.draw_balanced_indices(initial, first_part), Rng.draw_balanced_indices(initial, List.concat(first_part, rest))) {
        (Ok(prefix), Ok(whole)) => match Rng.draw_balanced_indices(prefix.state, rest) {
            Ok(suffix) => prefix.state == 4475972310441394344 and
                whole.state == suffix.state and whole.indices == List.concat(prefix.indices, suffix.indices) and
                List.len(whole.indices) == 64
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect Rng.draw_balanced_indices(1, List.append(List.repeat(1.U64, 63), 0)) == Err(EmptyRangeAt(63))

expect Rng.balanced_deal_prefix(1, ["a", "b", "c"], 1) ==
    Ok({ state: 1082269761, cards: ["c"], remaining: ["a", "b"] })

expect {
    symbols = ["a", "b", "c", "d", "e"]
    match (Rng.balanced_deal_prefix(42, symbols, 2), Rng.balanced_deal_prefix(42, symbols, 5)) {
        (Ok(prefix), Ok(whole)) => match Rng.balanced_deal_prefix(prefix.state, prefix.remaining, 3) {
            Ok(suffix) => whole.cards == List.concat(prefix.cards, suffix.cards) and
                suffix.state == whole.state and List.is_empty(suffix.remaining) and
                List.all(symbols, |letter| List.len(List.keep_if(whole.cards, |x| x == letter)) == 1)
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect Rng.balanced_deal_prefix(0, ["kept"], 0) == Ok({ state: 0, cards: [], remaining: ["kept"] })
expect Rng.balanced_deal_prefix(0, ["a"], 2) == Err(TooManyDraws)
expect Rng.balanced_deal_prefix(1, List.repeat(0.U8, 257), 0) == Err(TooManyCards)

expect Rng.advance_steps(0, 0) == Ok(0.U64)
expect Rng.advance_steps(0, 1) == Ok(8748534153485358512.U64)
expect Rng.advance_steps(42, 4096) == Ok(3256314879451204307.U64)
expect Rng.advance_steps(42, 4097) == Err(TooManySteps)
expect {
    start = Rng.initialize(3)
    after = Rng.advance_steps(start, 5) ?? crash "five transitions"
    tail = Rng.advance_steps(after, 7) ?? crash "seven transitions"
    tail == replay(start, 12).state and tail == 2218958084732182517.U64
}

# Independent integer golden vectors for the existing 48271 stream.
park_miller_replay : U64, U64 -> List(U64)
park_miller_replay = |seed, count| {
    out = List.fold(List.repeat(0.U8, count), { state: seed, states: [] }, |acc, _| {
        next = Rng.park_miller_step(acc.state)
        { state: next, states: List.append(acc.states, next) }
    })
    out.states
}

expect park_miller_replay(1, 6) == [48271, 182605794, 1291394886, 1914720637, 2078669041, 407355683]
expect park_miller_replay(42, 6) == [2027382, 1226992407, 551494037, 961371815, 1404753842, 2076553157]
expect park_miller_replay(2147483646, 3) == [2147435376, 1964877853, 856088761]
expect park_miller_replay(18446744073709551615.U64, 3) == [144813, 547817382, 1726701011]
expect Rng.park_miller_step(0) == 0 and Rng.park_miller_step(2147483647) == 0
expect {
    first = park_miller_replay(42, 3)
    resumed = park_miller_replay(551494037, 3)
    List.concat(first, resumed) == park_miller_replay(42, 6)
}

expect Rng.advance_park_miller_steps(42, 6) == Ok(2076553157.U64)
expect Rng.advance_park_miller_steps(551494037, 3) == Ok(2076553157.U64)
expect Rng.advance_park_miller_steps(18446744073709551615.U64, 0) == Ok(18446744073709551615.U64)
expect Rng.advance_park_miller_steps(0, 4096) == Ok(0.U64)
expect Rng.advance_park_miller_steps(42, 4097) == Err(TooManySteps)

park_miller_draws : U64, List(U64) -> { state : U64, indices : List(U64) }
park_miller_draws = |seed, counts| List.fold(counts, { state: seed, indices: [] }, |acc, count| {
    drawn = Rng.park_miller_draw(acc.state, count) ?? { state: 0, index: 999 }
    { state: drawn.state, indices: List.append(acc.indices, drawn.index) }
})

expect Rng.park_miller_draw(1, 6) == Ok({ state: 48271, index: 0 })
# 2078669041 - 1 is past the last whole block of 10^9, so it is rejected.
expect Rng.park_miller_draw(1914720637, 1000000000) == Ok({ state: 407355683, index: 407355682 })
expect park_miller_draws(42, [6, 10, 3, 52]) == { state: 961371815, indices: [5, 6, 1, 26] }
expect Rng.park_miller_draw(42, 0) == Err(EmptyRange)
expect Rng.park_miller_draw(0, 6) == Err(ZeroState) and Rng.park_miller_draw(2147483647, 6) == Err(ZeroState)
expect Rng.park_miller_draw(42, 2147483647) == Err(RejectionLimit)
expect Rng.park_miller_draw(42, 2147483646) == Ok({ state: 2027382, index: 2027381 })

expect Rng.balanced_deal_order(0, []) == Ok({ state: 0, cards: [] })
expect Rng.balanced_deal_order(1, ["solo"]) == Ok({ state: 1082269761, cards: ["solo"] })
expect Rng.balanced_deal_order(1, List.repeat(0.U8, 257)) == Err(TooManyCards)

expect {
    symbols = ["a", "b", "c", "d", "e"]
    match (Rng.balanced_deal_order(42, symbols), Rng.balanced_deal_prefix(42, symbols, 5)) {
        (Ok(full), Ok(pref)) =>
            full.state == pref.state and
            full.cards == pref.cards and
            List.is_empty(pref.remaining)
        _ => Bool.False
    }
}

## park_miller_sample matches park_miller_draw and keeps going on a refusal.
expect {
    drawn = Rng.park_miller_draw(7, 6) ?? { state: 0, index: 99 }
    one = Rng.park_miller_sample(7, 6)
    one.rng == drawn.state and one.index == drawn.index
        and Rng.park_miller_sample(7, 0) == { rng: 7, index: 0 }
        and Rng.park_miller_sample(0, 6) == { rng: 0, index: 0 }
}

# The legacy offset stream is not the ordinary Park–Miller stream.
expect Rng.midway_card_step(0.U64) == 31.U64
expect Rng.midway_card_step(1.U64) == 48302.U64
expect Rng.midway_card_step(63.U64) == 3041104.U64
expect Rng.midway_card_step(18446744073709551615.U64) == 144844.U64
