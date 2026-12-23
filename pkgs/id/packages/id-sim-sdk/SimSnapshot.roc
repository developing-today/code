import Fixed

## Deterministic FNV-1a checksums, seed mixing, and verified snapshot envelopes for simulations.
SimSnapshot := {}.{
    Snapshot : { format : Str, tick : U64, seed : U64, checksum : Str, values : List(U64) }

    ## 64-bit FNV-1a offset basis.
    fnv_offset : U64
    fnv_offset = 14695981039346656037

    ## Feed one byte into a 64-bit FNV-1a state using shift-add prime multiplication.
    fnv_step : U64, U8 -> U64
    fnv_step = |hash, byte| {
        x = U64.bitwise_xor(hash, U8.to_u64(byte))
        # Exact 64-bit FNV prime: 1099511628211 = 2^40 + 2^8 + 2^7 + 2^5 + 2^4 + 2^1 + 1
        p1 = U64.plus_wrap(U64.shl_wrap(x, 40), U64.shl_wrap(x, 8))
        p2 = U64.plus_wrap(U64.shl_wrap(x, 7), U64.shl_wrap(x, 5))
        p3 = U64.plus_wrap(U64.shl_wrap(x, 4), U64.shl_wrap(x, 1))
        U64.plus_wrap(U64.plus_wrap(p1, p2), U64.plus_wrap(p3, x))
    }

    ## Compute canonical 64-bit FNV-1a over raw bytes.
    fnv1a64 : List(U8) -> U64
    fnv1a64 = |bytes| List.fold(bytes, fnv_offset, fnv_step)

    ## Compute canonical 64-bit FNV-1a over UTF-8 bytes of a string.
    checksum_str : Str -> U64
    checksum_str = |text| fnv1a64(Str.to_utf8(text))

    ## Deterministic 64-bit FNV-1a checksum over little-endian encoded U64 values.
    checksum_u64s : List(U64) -> U64
    checksum_u64s = |values| List.fold(values, fnv_offset, feed_u64_le)

    ## Deterministic 64-bit FNV-1a checksum over Q16.16 Fixed array elements (little-endian I32).
    checksum_fixed : List(Fixed) -> U64
    checksum_fixed = |values| List.fold(values, fnv_offset, |h, f| feed_u32_le(h, I64.to_u64_wrap(I32.to_i64(Fixed.to_raw(f)))))

    ## Compute the 16-character lowercase hex FNV-1a digest of a U64 value list.
    checksum_hex : List(U64) -> Str
    checksum_hex = |values| hex_u64(checksum_u64s(values))

    ## Format a 64-bit checksum as 16 lowercase hexadecimal digits.
    hex_u64 : U64 -> Str
    hex_u64 = |value| {
        shifts = [60, 56, 52, 48, 44, 40, 36, 32, 28, 24, 20, 16, 12, 8, 4, 0]
        digits = List.map(shifts, |shift| {
            nibble = U64.bitwise_and(U64.shr_zf_wrap(value, shift), 15).to_u8_wrap()
            if nibble < 10 { 48 + nibble } else { 87 + nibble }
        })
        bytes_to_str(digits)
    }

    ## Derive a deterministic child seed from a base seed and step/salt via xorshift64.
    mix_seed : U64, U64 -> U64
    mix_seed = |seed, salt| {
        combined = U64.bitwise_xor(seed, U64.plus_wrap(salt, 11400714819323198485))
        s = if combined == 0 { 88172645463325252 } else { combined }
        a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
        b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
        U64.bitwise_xor(b, U64.shl_wrap(b, 17))
    }

    ## Encode a bounded canonical simulation snapshot envelope with an integrity checksum.
    encode_envelope : U64, U64, List(U64) -> Str
    encode_envelope = |tick, seed, values| {
        sum = checksum_hex(values)
        body = Str.join_with(List.map(values, U64.to_str), ",")
        "sim1|${U64.to_str(tick)}|${U64.to_str(seed)}|${sum}|${body}"
    }

    ## Total decoder verifying format version, canonical unsigned fields, and state checksum.
    decode_envelope : Str -> Try(Snapshot, [InvalidFormat, ChecksumMismatch])
    decode_envelope = |raw| {
        if Str.count_utf8_bytes(raw) > 65536 {
            Err(InvalidFormat)
        } else {
            bytes = Str.to_utf8(raw)
            parts = split_byte(bytes, 124)
            match parts {
                [fmt_b, tick_b, seed_b, sum_b, vals_b] => {
                    if fmt_b != [115, 105, 109, 49] or List.len(sum_b) != 16 or !is_lower_hex(sum_b) {
                        Err(InvalidFormat)
                    } else {
                        match (parse_u64_bytes(tick_b), parse_u64_bytes(seed_b), parse_u64_csv(vals_b)) {
                            (Ok(tick), Ok(seed), Ok(values)) => {
                                expected = checksum_hex(values)
                                checksum = bytes_to_str(sum_b)
                                if checksum != expected {
                                    Err(ChecksumMismatch)
                                } else {
                                    Ok({ format: "sim1", tick, seed, checksum, values })
                                }
                            }
                            _ => Err(InvalidFormat)
                        }
                    }
                }
                _ => Err(InvalidFormat)
            }
        }
    }

    ## Return Ok(Bool.True) iff the snapshot envelope parses cleanly and matches its checksum.
    verify_envelope : Str -> Try(Bool, [InvalidFormat, ChecksumMismatch])
    verify_envelope = |raw| match decode_envelope(raw) {
        Ok(_) => Ok(Bool.True)
        Err(reason) => Err(reason)
    }

    ## Total boolean check for whether a raw envelope is well-formed and checksum-valid.
    is_valid_envelope : Str -> Bool
    is_valid_envelope = |raw| match decode_envelope(raw) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Return Bool.True iff two snapshots carry identical state values and checksums.
    same_state : Snapshot, Snapshot -> Bool
    same_state = |left, right| left.checksum == right.checksum and left.values == right.values

    ## Canonical wire format version tag emitted by encode_envelope.
    format_version : Str
    format_version = "sim1"

    ## Maximum raw UTF-8 byte length accepted by decode_envelope.
    max_envelope_bytes : U64
    max_envelope_bytes = 65536

    ## Maximum number of U64 state values accepted by decode_envelope.
    max_values : U64
    max_values = 2048

    ## Number of U64 state values carried by a decoded snapshot.
    value_count : Snapshot -> U64
    value_count = |snap| List.len(snap.values)

    ## Return Bool.True iff a decoded snapshot carries zero state values.
    is_empty_state : Snapshot -> Bool
    is_empty_state = |snap| List.is_empty(snap.values)

    ## Re-encode a decoded snapshot back into its canonical wire envelope.
    reencode : Snapshot -> Str
    reencode = |snap| encode_envelope(snap.tick, snap.seed, snap.values)

    ## Derive up to max_values deterministic child seeds for sequential salts 0..count.
    derive_seeds : U64, U64 -> List(U64)
    derive_seeds = |base_seed, count| {
        capped = if count > max_values { max_values } else { count }
        derive_seeds_step(base_seed, 0, capped, List.with_capacity(capped))
    }
}

feed_u32_le : U64, U64 -> U64
feed_u32_le = |hash, value| {
    b0 = U64.bitwise_and(value, 255).to_u8_wrap()
    b1 = U64.bitwise_and(U64.shr_zf_wrap(value, 8), 255).to_u8_wrap()
    b2 = U64.bitwise_and(U64.shr_zf_wrap(value, 16), 255).to_u8_wrap()
    b3 = U64.bitwise_and(U64.shr_zf_wrap(value, 24), 255).to_u8_wrap()
    h0 = SimSnapshot.fnv_step(hash, b0)
    h1 = SimSnapshot.fnv_step(h0, b1)
    h2 = SimSnapshot.fnv_step(h1, b2)
    SimSnapshot.fnv_step(h2, b3)
}

feed_u64_le : U64, U64 -> U64
feed_u64_le = |hash, value| {
    low = feed_u32_le(hash, value)
    feed_u32_le(low, U64.shr_zf_wrap(value, 32))
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, sep| {
    state = List.fold(bytes, { cur: [], out: [] }, |acc, b| {
        if b == sep {
            { cur: [], out: List.append(acc.out, acc.cur) }
        } else {
            { ..acc, cur: List.append(acc.cur, b) }
        }
    })
    List.append(state.out, state.cur)
}

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bytes| List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

parse_u64_bytes : List(U8) -> Try(U64, [InvalidUint])
parse_u64_bytes = |bytes| {
    n = List.len(bytes)
    if n == 0 or n > 20 {
        Err(InvalidUint)
    } else if n > 1 and (List.get(bytes, 0) ?? 0) == 48 {
        Err(InvalidUint)
    } else {
        List.fold_until(bytes, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) =>
                if b < 48 or b > 57 {
                    Break(Err(InvalidUint))
                } else {
                    digit = U8.to_u64(b - 48)
                    if v > (18446744073709551615 - digit) / 10 {
                        Break(Err(InvalidUint))
                    } else {
                        Continue(Ok(v * 10 + digit))
                    }
                }
        })
    }
}

parse_u64_csv : List(U8) -> Try(List(U64), [InvalidCsv])
parse_u64_csv = |bytes| {
    if List.is_empty(bytes) {
        Ok([])
    } else {
        parts = split_byte(bytes, 44)
        if List.len(parts) > 2048 {
            Err(InvalidCsv)
        } else {
            List.fold_until(parts, Ok([]), |acc, part| match acc {
                Err(e) => Break(Err(e))
                Ok(values) => match parse_u64_bytes(part) {
                    Err(_) => Break(Err(InvalidCsv))
                    Ok(v) => Continue(Ok(List.append(values, v)))
                }
            })
        }
    }
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

derive_seeds_step : U64, U64, U64, List(U64) -> List(U64)
derive_seeds_step = |base_seed, index, limit, acc|
    if index >= limit {
        acc
    } else {
        derive_seeds_step(base_seed, index + 1, limit, List.append(acc, SimSnapshot.mix_seed(base_seed, index)))
    }

expect {
    SimSnapshot.fnv1a64([]) == SimSnapshot.fnv_offset
        and SimSnapshot.checksum_str("") == SimSnapshot.fnv_offset
        and SimSnapshot.checksum_str("sim") != SimSnapshot.fnv_offset
        and Str.count_utf8_bytes(SimSnapshot.checksum_hex([1, 2, 3])) == 16
        and SimSnapshot.mix_seed(42, 1) == SimSnapshot.mix_seed(42, 1)
        and SimSnapshot.mix_seed(42, 1) != SimSnapshot.mix_seed(42, 2)
}

expect {
    empty_raw = SimSnapshot.encode_envelope(0, 7, [])
    populated_raw = SimSnapshot.encode_envelope(12, 99, [10, 20, 30])
    match (
        SimSnapshot.decode_envelope(empty_raw),
        SimSnapshot.decode_envelope(populated_raw),
        SimSnapshot.verify_envelope(populated_raw),
    ) {
        (Ok(empty_snap), Ok(pop_snap), Ok(Bool.True)) =>
            empty_snap.tick == 0
                and empty_snap.seed == 7
                and List.is_empty(empty_snap.values)
                and pop_snap.tick == 12
                and pop_snap.seed == 99
                and pop_snap.values == [10, 20, 30]
                and SimSnapshot.is_valid_envelope(populated_raw)
        _ => Bool.False
    }
}

expect {
    first_raw = SimSnapshot.encode_envelope(1, 10, [4, 8])
    second_raw = SimSnapshot.encode_envelope(9, 20, [4, 8])
    other_raw = SimSnapshot.encode_envelope(9, 20, [4, 9])
    bad_sum = "sim1|1|10|0000000000000000|4,8"
    bad_fmt = "sim2|1|10|0000000000000000|4,8"
    match (
        SimSnapshot.decode_envelope(first_raw),
        SimSnapshot.decode_envelope(second_raw),
        SimSnapshot.decode_envelope(other_raw),
        SimSnapshot.decode_envelope(bad_sum),
        SimSnapshot.decode_envelope(bad_fmt),
    ) {
        (Ok(a), Ok(b), Ok(c), Err(ChecksumMismatch), Err(InvalidFormat)) =>
            SimSnapshot.same_state(a, b)
                and !SimSnapshot.same_state(a, c)
                and !SimSnapshot.is_valid_envelope(bad_sum)
                and !SimSnapshot.is_valid_envelope(bad_fmt)
        _ => Bool.False
    }
}

expect {
    raw = SimSnapshot.encode_envelope(42, 777, [11, 22, 33])
    empty_raw = SimSnapshot.encode_envelope(0, 1, [])
    seeds = SimSnapshot.derive_seeds(777, 3)
    match (SimSnapshot.decode_envelope(raw), SimSnapshot.decode_envelope(empty_raw)) {
        (Ok(snap), Ok(empty_snap)) =>
            SimSnapshot.format_version == "sim1"
                and SimSnapshot.max_envelope_bytes == 65536
                and SimSnapshot.max_values == 2048
                and SimSnapshot.value_count(snap) == 3
                and !SimSnapshot.is_empty_state(snap)
                and SimSnapshot.value_count(empty_snap) == 0
                and SimSnapshot.is_empty_state(empty_snap)
                and SimSnapshot.reencode(snap) == raw
                and List.len(seeds) == 3
                and seeds == [
                    SimSnapshot.mix_seed(777, 0),
                    SimSnapshot.mix_seed(777, 1),
                    SimSnapshot.mix_seed(777, 2),
                ]
        _ => Bool.False
    }
}
