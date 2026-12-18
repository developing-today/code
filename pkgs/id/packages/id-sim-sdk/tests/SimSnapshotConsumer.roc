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
