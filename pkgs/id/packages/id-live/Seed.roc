## Deterministic xorshift64 PRNG state and canonical JSON codec for replayable seeded apps.
Seed := {}.{
    State : { initial : U64, current : U64, draws : U64 }

    recovery_seed : U64
    recovery_seed = 2685821657736338717

    step_fallback : U64
    step_fallback = 88172645463325252

    ## Maximum accepted UTF-8 byte length for decode_json payloads.
    max_json_bytes : U64
    max_json_bytes = 512

    ## Initialize deterministic PRNG state from a caller-provided seed.
    ## Zero normalizes the live state while preserving initial == 0 for run headers.
    from_u64 : U64 -> State
    from_u64 = |initial| {
        initial,
        current: if initial == 0 { recovery_seed } else { initial },
        draws: 0,
    }

    ## Advance the xorshift64 stream once and return the next U64 alongside updated state.
    next_u64 : State -> { seed : State, value : U64 }
    next_u64 = |state| {
        next = step_word(state.current)
        { seed: { initial: state.initial, current: next, draws: state.draws + 1 }, value: next }
    }

    ## Draw a bounded integer in [0, bound) without wrapping bias where rejection succeeds.
    bounded : State, U64 -> Try({ seed : State, value : U64 }, [EmptyRange])
    bounded = |state, bound| {
        if bound == 0 {
            Err(EmptyRange)
        } else {
            maximum = 18446744073709551615.U64
            accept_limit = maximum - (maximum % bound)
            Ok(draw_bounded(state, bound, accept_limit, 64))
        }
    }

    ## Rewind a PRNG stream back to its initial seed and zero draw count.
    reset : State -> State
    reset = |state| from_u64(state.initial)

    ## Advance the stream by `count` draws without allocating intermediate results.
    advance : State, U64 -> State
    advance = |state, count| {
        if count == 0 {
            state
        } else {
            advance(next_u64(state).seed, count - 1)
        }
    }

    ## Draw a deterministic boolean using the highest bit of the next xorshift64 word.
    next_bool : State -> { seed : State, value : Bool }
    next_bool = |state| {
        stepped = next_u64(state)
        { seed: stepped.seed, value: U64.shr_zf_wrap(stepped.value, 63) == 1 }
    }

    ## Draw an inclusive integer in [lo, hi] without wrapping bias where rejection succeeds.
    range_u64 : State, U64, U64 -> Try({ seed : State, value : U64 }, [InvalidRange])
    range_u64 = |state, lo, hi| {
        if lo > hi {
            Err(InvalidRange)
        } else if lo == hi {
            Ok({ seed: state, value: lo })
        } else if lo == 0 and hi == 18446744073709551615 {
            Ok(next_u64(state))
        } else {
            match bounded(state, hi - lo + 1) {
                Ok(res) => Ok({ seed: res.seed, value: lo + res.value })
                Err(_) => Err(InvalidRange)
            }
        }
    }

    ## Uniformly select one item from a non-empty list using the PRNG stream.
    pick : State, List(a) -> Try({ seed : State, value : a }, [EmptyList])
    pick = |state, items| {
        len = List.len(items)
        if len == 0 {
            Err(EmptyList)
        } else {
            match bounded(state, len) {
                Err(_) => Err(EmptyList)
                Ok(res) => match List.get(items, res.value) {
                    Ok(item) => Ok({ seed: res.seed, value: item })
                    Err(_) => Err(EmptyList)
                }
            }
        }
    }

    ## Derive an independent deterministic stream from an existing seed and integer salt.
    split : State, U64 -> State
    split = |state, salt| {
        mixed = step_word(U64.bitwise_xor(state.current, U64.plus_wrap(salt, 11400714819323198485)))
        final_word = step_word(mixed)
        { initial: final_word, current: final_word, draws: 0 }
    }

    ## Encode Seed.State as canonical JSON without external dependencies.
    encode_json : State -> Str
    encode_json = |state|
        "{\"initial\":${U64.to_str(state.initial)},\"current\":${U64.to_str(state.current)},\"draws\":${U64.to_str(state.draws)}}"

    ## Total JSON decoder rejecting missing, duplicate, unknown, or noncanonical fields.
    decode_json : Str -> Try(State, [InvalidSeed])
    decode_json = |raw| {
        if Str.count_utf8_bytes(raw) > max_json_bytes {
            Err(InvalidSeed)
        } else {
            bytes = Str.to_utf8(raw)
            match parse_flat_u64_object(bytes) {
                Err(_) => Err(InvalidSeed)
                Ok(fields) => validate_fields(fields)
            }
        }
    }

    ## Return Bool.True when no draws have been consumed from this seed state.
    is_fresh : State -> Bool
    is_fresh = |state| state.draws == 0

    ## Return Bool.True when two seed states represent the exact same stream position.
    same_stream : State, State -> Bool
    same_stream = |a, b| a.initial == b.initial and a.current == b.current and a.draws == b.draws

    ## Draw `count` sequential U64 values deterministically in order.
    next_n : State, U64 -> { seed : State, values : List(U64) }
    next_n = |state, count| draw_n(state, count, [])

    ## Deterministic basis-points chance roll (0..=10000).
    ## Returns hit = Bool.False for 0 bps and hit = Bool.True for 10000 bps without drawing.
    chance_bps : State, U64 -> Try({ seed : State, hit : Bool }, [InvalidBps])
    chance_bps = |state, bps| {
        if bps > 10000 {
            Err(InvalidBps)
        } else if bps == 0 {
            Ok({ seed: state, hit: Bool.False })
        } else if bps == 10000 {
            Ok({ seed: state, hit: Bool.True })
        } else {
            match bounded(state, 10000.U64) {
                Ok(res) => Ok({ seed: res.seed, hit: res.value < bps })
                Err(EmptyRange) => Err(InvalidBps)
            }
        }
    }
}

draw_n : Seed.State, U64, List(U64) -> { seed : Seed.State, values : List(U64) }
draw_n = |state, remaining, acc| {
    if remaining == 0 {
        { seed: state, values: acc }
    } else {
        stepped = Seed.next_u64(state)
        draw_n(stepped.seed, remaining - 1, List.append(acc, stepped.value))
    }
}

step_word : U64 -> U64
step_word = |state| {
    s = if state == 0 { Seed.step_fallback } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

draw_bounded : Seed.State, U64, U64, U64 -> { seed : Seed.State, value : U64 }
draw_bounded = |state, bound, accept_limit, remaining| {
    stepped = Seed.next_u64(state)
    if stepped.value <= accept_limit or remaining <= 1 {
        { seed: stepped.seed, value: (stepped.value - 1) % bound }
    } else {
        draw_bounded(stepped.seed, bound, accept_limit, remaining - 1)
    }
}

validate_fields : List({ key : Str, val : U64 }) -> Try(Seed.State, [InvalidSeed])
validate_fields = |fields| {
    acc0 = {
        seen_init: Bool.False,
        seen_cur: Bool.False,
        seen_draws: Bool.False,
        initial: 0.U64,
        current: 0.U64,
        draws: 0.U64,
        ok: Bool.True,
    }
    res = List.fold(fields, acc0, |acc, item| {
        if !acc.ok {
            acc
        } else if item.key == "initial" and !acc.seen_init {
            { ..acc, seen_init: Bool.True, initial: item.val }
        } else if item.key == "current" and !acc.seen_cur {
            { ..acc, seen_cur: Bool.True, current: item.val }
        } else if item.key == "draws" and !acc.seen_draws {
            { ..acc, seen_draws: Bool.True, draws: item.val }
        } else {
            { ..acc, ok: Bool.False }
        }
    })
    if res.ok and res.seen_init and res.seen_cur and res.seen_draws and res.current != 0 {
        Ok({ initial: res.initial, current: res.current, draws: res.draws })
    } else {
        Err(InvalidSeed)
    }
}

parse_flat_u64_object : List(U8) -> Try(List({ key : Str, val : U64 }), [InvalidJson])
parse_flat_u64_object = |bytes| {
    n = List.len(bytes)
    p0 = skip_ws(bytes, 0, n)
    if byte_at(bytes, p0) != 123 {
        Err(InvalidJson)
    } else {
        p1 = skip_ws(bytes, p0 + 1, n)
        if byte_at(bytes, p1) == 125 {
            if skip_ws(bytes, p1 + 1, n) == n { Ok([]) } else { Err(InvalidJson) }
        } else {
            parse_members(bytes, p1, n, [])
        }
    }
}

parse_members : List(U8), U64, U64, List({ key : Str, val : U64 }) -> Try(List({ key : Str, val : U64 }), [InvalidJson])
parse_members = |bytes, pos, n, acc| {
    if List.len(acc) >= 16 {
        Err(InvalidJson)
    } else {
        match parse_key_str(bytes, pos, n) {
            Err(_) => Err(InvalidJson)
            Ok(key_res) => {
                colon = skip_ws(bytes, key_res.next, n)
                if byte_at(bytes, colon) != 58 {
                    Err(InvalidJson)
                } else {
                    val_at = skip_ws(bytes, colon + 1, n)
                    match parse_uint_token(bytes, val_at, n) {
                        Err(_) => Err(InvalidJson)
                        Ok(val_res) => {
                            next_acc = List.append(acc, { key: key_res.text, val: val_res.val })
                            after = skip_ws(bytes, val_res.next, n)
                            c = byte_at(bytes, after)
                            if c == 44 {
                                parse_members(bytes, skip_ws(bytes, after + 1, n), n, next_acc)
                            } else if c == 125 and skip_ws(bytes, after + 1, n) == n {
                                Ok(next_acc)
                            } else {
                                Err(InvalidJson)
                            }
                        }
                    }
                }
            }
        }
    }
}

parse_key_str : List(U8), U64, U64 -> Try({ text : Str, next : U64 }, [InvalidKey])
parse_key_str = |bytes, pos, n| {
    if byte_at(bytes, pos) != 34 {
        Err(InvalidKey)
    } else {
        scan_ascii_key(bytes, pos + 1, n, [])
    }
}

scan_ascii_key : List(U8), U64, U64, List(U8) -> Try({ text : Str, next : U64 }, [InvalidKey])
scan_ascii_key = |bytes, pos, n, out| {
    if pos >= n or List.len(out) > 32 {
        Err(InvalidKey)
    } else {
        b = byte_at(bytes, pos)
        if b == 34 {
            match Str.from_utf8(out) {
                Ok(text) => Ok({ text, next: pos + 1 })
                Err(_) => Err(InvalidKey)
            }
        } else if (b >= 97 and b <= 122) or b == 95 {
            scan_ascii_key(bytes, pos + 1, n, List.append(out, b))
        } else {
            Err(InvalidKey)
        }
    }
}

parse_uint_token : List(U8), U64, U64 -> Try({ val : U64, next : U64 }, [InvalidUint])
parse_uint_token = |bytes, pos, n| {
    end = scan_digits(bytes, pos, n)
    count = end - pos
    if count == 0 or count > 20 {
        Err(InvalidUint)
    } else if count > 1 and byte_at(bytes, pos) == 48 {
        Err(InvalidUint)
    } else {
        slice = List.sublist(bytes, { start: pos, len: count })
        parsed = List.fold_until(slice, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) => {
                digit = U8.to_u64(b - 48)
                if v > (18446744073709551615 - digit) / 10 {
                    Break(Err(InvalidUint))
                } else {
                    Continue(Ok(v * 10 + digit))
                }
            }
        })
        match parsed {
            Ok(val) => Ok({ val, next: end })
            Err(_) => Err(InvalidUint)
        }
    }
}

scan_digits : List(U8), U64, U64 -> U64
scan_digits = |bytes, pos, n| {
    if pos >= n {
        pos
    } else {
        b = byte_at(bytes, pos)
        if b >= 48 and b <= 57 { scan_digits(bytes, pos + 1, n) } else { pos }
    }
}

skip_ws : List(U8), U64, U64 -> U64
skip_ws = |bytes, pos, n| {
    if pos >= n {
        pos
    } else {
        b = byte_at(bytes, pos)
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_ws(bytes, pos + 1, n) } else { pos }
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

expect {
    s0 = Seed.from_u64(0)
    s0.initial == 0 and s0.current == Seed.recovery_seed and s0.draws == 0
}
expect {
    s1 = Seed.advance(Seed.from_u64(42), 3)
    s2 = Seed.next_u64(Seed.next_u64(Seed.next_u64(Seed.from_u64(42)).seed).seed).seed
    s1.current == s2.current and s1.draws == 3 and Seed.reset(s1).draws == 0 and Seed.reset(s1).current == 42
}
expect {
    res = Seed.next_bool(Seed.from_u64(99))
    res.seed.draws == 1
}
expect match Seed.range_u64(Seed.from_u64(7), 10, 5) {
    Err(InvalidRange) => Bool.True
    _ => Bool.False
}
expect match Seed.range_u64(Seed.from_u64(7), 5, 5) {
    Ok(res) => res.value == 5 and res.seed.draws == 0
    _ => Bool.False
}
expect match Seed.range_u64(Seed.from_u64(7), 10, 20) {
    Ok(res) => res.value >= 10 and res.value <= 20 and res.seed.draws >= 1
    _ => Bool.False
}
expect match Seed.pick(Seed.from_u64(7), []) {
    Err(EmptyList) => Bool.True
    _ => Bool.False
}
expect match Seed.pick(Seed.from_u64(7), ["a", "b", "c"]) {
    Ok(res) => (res.value == "a" or res.value == "b" or res.value == "c") and res.seed.draws >= 1
    _ => Bool.False
}
expect match Seed.decode_json(Seed.encode_json(Seed.advance(Seed.from_u64(12345), 2))) {
    Ok(decoded) => decoded.initial == 12345 and decoded.draws == 2
    Err(_) => Bool.False
}
expect match Seed.decode_json("{\"initial\":1,\"current\":0,\"draws\":0}") {
    Err(InvalidSeed) => Bool.True
    _ => Bool.False
}
expect {
    s0 = Seed.from_u64(77)
    s1 = Seed.next_u64(s0).seed
    Seed.is_fresh(s0) and !Seed.is_fresh(s1) and Seed.same_stream(s0, Seed.reset(s1))
}
expect {
    res = Seed.next_n(Seed.from_u64(13), 4)
    List.len(res.values) == 4 and res.seed.draws == 4 and Seed.same_stream(res.seed, Seed.advance(Seed.from_u64(13), 4))
}
expect match Seed.chance_bps(Seed.from_u64(5), 0) {
    Ok(res) => !res.hit and res.seed.draws == 0
    Err(_) => Bool.False
}
expect match Seed.chance_bps(Seed.from_u64(5), 10000) {
    Ok(res) => res.hit and res.seed.draws == 0
    Err(_) => Bool.False
}
expect match Seed.chance_bps(Seed.from_u64(5), 10001) {
    Err(InvalidBps) => Bool.True
    _ => Bool.False
}
expect match Seed.chance_bps(Seed.from_u64(5), 5000) {
    Ok(res) => res.seed.draws >= 1
    Err(_) => Bool.False
}
