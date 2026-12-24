import sim.Fixed

FixedSqrtConsumer := {}.{}

raw_is : I32, I32 -> Bool
raw_is = |raw, expected| match Fixed.sqrt(Fixed.from_raw(raw)) {
    Ok(answer) => Fixed.to_raw(answer) == expected
    Err(_) => Bool.False
}

rejects : I32 -> Bool
rejects = |raw| match Fixed.sqrt(Fixed.from_raw(raw)) {
    Err(NegativeInput) => Bool.True
    _ => Bool.False
}

## Integer characterization of the rounded root; independent of the
## solver's search, no float or compare to the solver itself.
valid_floor : I32 -> Bool
valid_floor = |raw| match Fixed.sqrt(Fixed.from_raw(raw)) {
    Err(_) => Bool.False
    Ok(answer) => {
        root = I32.to_i64(Fixed.to_raw(answer))
        target = I32.to_i64(raw) * 65536
        next = root + 1
        root >= 0 and root * root <= target and target < next * next
    }
}

expect raw_is(0, 0) and raw_is(1, 256) and raw_is(16384, 32768) and raw_is(589824, 196608)
expect raw_is(65535, 65535) and raw_is(65536, 65536) and raw_is(131072, 92681)
expect rejects(-1) and rejects(-2147483648)
expect List.all([0.I32, 1, 2, 255, 256, 32768, 65535, 65536, 65537, 589823, 589824, 589825, 2147483647], valid_floor)
expect {
    samples = List.map_with_index(List.repeat(0.I32, 64), |_, i|
        match I64.to_i32_try(U64.to_i64_wrap(i * 33554431)) {
            Ok(raw) => raw
            Err(_) => -1
        })
    List.all(samples, valid_floor)
}
