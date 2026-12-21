## Deterministic xorshift64 PRNG state and canonical JSON codec for replayable seeded apps.
Seed := {}.{
    State : { initial : U64, current : U64, draws : U64 }

    recovery_seed : U64
    recovery_seed = 2685821657736338717

    step_fallback : U64
    step_fallback = 88172645463325252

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
        if Str.count_utf8_bytes(raw) > 512 {
            Err(InvalidSeed)
        } else {
            bytes = Str.to_utf8(raw)
            match parse_flat_u64_object(bytes) {
                Err(_) => Err(InvalidSeed)
                Ok(fields) => validate_fields(fields)
            }
        }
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
