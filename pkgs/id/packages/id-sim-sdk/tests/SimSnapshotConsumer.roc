import sim.Fixed
import sim.SimSnapshot

SimSnapshotConsumer := {}.{}

# Oracle: canonical FNV-1a 64-bit test vectors match IETF/Fowler-Noll-Vo reference output.
expect SimSnapshot.fnv1a64([]) == 14695981039346656037
expect SimSnapshot.hex_u64(SimSnapshot.fnv1a64([])) == "cbf29ce484222325"
expect SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8("foobar"))) == "85944171f73967e8"

# Oracle: Fixed checksum differentiates distinct raw Q16.16 states deterministically.
expect {
    a = Fixed.from_int(1) ?? Fixed.from_raw(0)
    b = Fixed.from_int(-2) ?? Fixed.from_raw(0)
    c = Fixed.from_int(2) ?? Fixed.from_raw(0)
    SimSnapshot.checksum_fixed([a, b]) == SimSnapshot.checksum_fixed([a, b]) and
        SimSnapshot.checksum_fixed([a, b]) != SimSnapshot.checksum_fixed([a, c])
}

# Oracle: snapshot envelope round-trips verbatim and rejects checksum corruption or malformed syntax.
expect {
    encoded = SimSnapshot.encode_envelope(42, 777, [1, 20, 300])
    match SimSnapshot.decode_envelope(encoded) {
        Ok(snap) =>
            snap.format == "sim1" and
            snap.tick == 42 and
            snap.seed == 777 and
            snap.values == [1, 20, 300] and
            SimSnapshot.encode_envelope(snap.tick, snap.seed, snap.values) == encoded
        Err(_) => Bool.False
    }
}

expect {
    empty_env = SimSnapshot.encode_envelope(0, 0, [])
    match SimSnapshot.decode_envelope(empty_env) {
        Ok(snap) => snap.tick == 0 and snap.seed == 0 and List.is_empty(snap.values)
        Err(_) => Bool.False
    }
}

expect match SimSnapshot.decode_envelope("sim1|42|777|0000000000000000|1,20,300") {
    Err(ChecksumMismatch) => Bool.True
    _ => Bool.False
}

expect match SimSnapshot.decode_envelope("sim1|042|777|cbf29ce484222325|") {
    Err(InvalidFormat) => Bool.True
    _ => Bool.False
}

expect match SimSnapshot.decode_envelope("bad") {
    Err(InvalidFormat) => Bool.True
    _ => Bool.False
}

# Oracle: seed mixing is deterministic and varies across step/salt inputs.
expect {
    m1 = SimSnapshot.mix_seed(0, 1)
    m2 = SimSnapshot.mix_seed(0, 2)
    m1 == SimSnapshot.mix_seed(0, 1) and m1 != m2 and m1 != 0
}

prng_step : U64 -> U64
prng_step = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# Oracle (PBT): 120 seeded rounds verify encode/decode/verify round-trip, checksum tamper refusal,
# leading-zero refusal, and deterministic seed mixing.
snapshot_pbt_loop : U64, U64 -> Bool
snapshot_pbt_loop = |rng, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        r1 = prng_step(rng)
        r2 = prng_step(r1)
        tick = r1 % 100000
        seed = SimSnapshot.mix_seed(r1, remaining)
        third = U64.plus_wrap(r1, r2) % 1000000
        values = [r1 % 997, r2 % 65535, third]
        encoded = SimSnapshot.encode_envelope(tick, seed, values)
        rt_ok = match (SimSnapshot.decode_envelope(encoded), SimSnapshot.verify_envelope(encoded)) {
            (Ok(snap), Ok(Bool.True)) =>
                snap.format == "sim1" and
                snap.tick == tick and
                snap.seed == seed and
                snap.values == values and
                SimSnapshot.encode_envelope(snap.tick, snap.seed, snap.values) == encoded
            _ => Bool.False
        }
        wrong_sum = SimSnapshot.hex_u64(U64.bitwise_xor(SimSnapshot.checksum_u64s(values), 1))
        tampered = "sim1|${U64.to_str(tick)}|${U64.to_str(seed)}|${wrong_sum}|${U64.to_str(r1 % 997)},${U64.to_str(r2 % 65535)},${U64.to_str(third)}"
        noncanonical = "sim1|0${U64.to_str(tick)}|${U64.to_str(seed)}|${SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(values))}|"
        tamper_ok = SimSnapshot.decode_envelope(tampered) == Err(ChecksumMismatch) and
            SimSnapshot.decode_envelope(noncanonical) == Err(InvalidFormat) and
            SimSnapshot.checksum_u64s(values) != SimSnapshot.checksum_u64s([(r1 % 997) + 1, r2 % 65535, third])
        if rt_ok and tamper_ok and seed != 0 {
            snapshot_pbt_loop(r2, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect snapshot_pbt_loop(424242, 120)
