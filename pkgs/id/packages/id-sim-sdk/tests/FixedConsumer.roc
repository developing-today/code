import sim.Fixed

FixedConsumer := {}.{}

equals_raw = |result, expected| match result {
    Ok(value) => Fixed.to_raw(value) == expected
    Err(_) => Bool.False
}

has_overflow = |result| match result {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

expect equals_raw(Fixed.from_int(-32768), -2147483648) and
    equals_raw(Fixed.from_int(32767), 2147418112) and
    has_overflow(Fixed.from_int(32768)) and has_overflow(Fixed.from_int(-9223372036854775808))

expect Fixed.to_int(Fixed.from_raw(131071)) == 1 and
    Fixed.to_int(Fixed.from_raw(-131071)) == -1 and Fixed.to_int(Fixed.from_raw(-65535)) == 0

expect equals_raw(Fixed.add(Fixed.from_raw(32768), Fixed.from_raw(98304)), 131072) and
    equals_raw(Fixed.sub(Fixed.from_raw(32768), Fixed.from_raw(98304)), -65536)

expect has_overflow(Fixed.add(Fixed.from_raw(2147483647), Fixed.from_raw(1))) and
    has_overflow(Fixed.sub(Fixed.from_raw(-2147483648), Fixed.from_raw(1))) and
    has_overflow(Fixed.negate(Fixed.from_raw(-2147483648))) and
    equals_raw(Fixed.negate(Fixed.from_raw(-65537)), 65537)

expect equals_raw(Fixed.mul(Fixed.from_raw(98304), Fixed.from_raw(-131072)), -196608) and
    equals_raw(Fixed.mul(Fixed.from_raw(-1), Fixed.from_raw(32768)), 0) and
    equals_raw(Fixed.mul(Fixed.from_raw(-3), Fixed.from_raw(32768)), -1)

expect has_overflow(Fixed.mul(Fixed.from_raw(-2147483648), Fixed.from_raw(-2147483648))) and
    equals_raw(Fixed.mul(Fixed.from_raw(2147483647), Fixed.from_raw(65536)), 2147483647)

expect equals_raw(Fixed.div(Fixed.from_raw(65536), Fixed.from_raw(196608)), 21845) and
    equals_raw(Fixed.div(Fixed.from_raw(-65536), Fixed.from_raw(196608)), -21845) and
    equals_raw(Fixed.div(Fixed.from_raw(65536), Fixed.from_raw(-196608)), -21845)

expect match Fixed.div(Fixed.from_raw(65536), Fixed.from_raw(0)) {
    Err(DivideByZero) => Bool.True
    _ => Bool.False
}

expect has_overflow(Fixed.div(Fixed.from_raw(-2147483648), Fixed.from_raw(-65536))) and
    has_overflow(Fixed.div(Fixed.from_raw(2147483647), Fixed.from_raw(1))) and
    equals_raw(Fixed.div(Fixed.from_raw(-2147483648), Fixed.from_raw(65536)), -2147483648)

expect Fixed.floor_int(Fixed.from_raw(-1)) == -1 and Fixed.ceil_int(Fixed.from_raw(-1)) == 0 and
    Fixed.floor_int(Fixed.from_raw(1)) == 0 and Fixed.ceil_int(Fixed.from_raw(1)) == 1

expect Fixed.floor_int(Fixed.from_raw(-2147483648)) == -32768 and
    Fixed.ceil_int(Fixed.from_raw(-2147483648)) == -32768 and
    Fixed.floor_int(Fixed.from_raw(2147483647)) == 32767 and
    Fixed.ceil_int(Fixed.from_raw(2147483647)) == 32768 and
    Fixed.round_int_even(Fixed.from_raw(2147483647)) == 32768

expect Fixed.round_int_even(Fixed.from_raw(32767)) == 0 and
    Fixed.round_int_even(Fixed.from_raw(32768)) == 0 and
    Fixed.round_int_even(Fixed.from_raw(32769)) == 1 and
    Fixed.round_int_even(Fixed.from_raw(98304)) == 2 and
    Fixed.round_int_even(Fixed.from_raw(163840)) == 2

expect Fixed.round_int_even(Fixed.from_raw(-32767)) == 0 and
    Fixed.round_int_even(Fixed.from_raw(-32768)) == 0 and
    Fixed.round_int_even(Fixed.from_raw(-32769)) == -1 and
    Fixed.round_int_even(Fixed.from_raw(-98304)) == -2 and
    Fixed.round_int_even(Fixed.from_raw(-163840)) == -2

expect Fixed.to_raw(Fixed.zero) == 0 and Fixed.to_raw(Fixed.one) == 65536

expect equals_raw(Fixed.abs(Fixed.from_raw(-65537)), 65537) and
    equals_raw(Fixed.abs(Fixed.zero), 0) and
    equals_raw(Fixed.abs(Fixed.from_raw(2147483647)), 2147483647) and
    has_overflow(Fixed.abs(Fixed.from_raw(-2147483648)))

expect Fixed.sign(Fixed.from_raw(-1)) == -1 and
    Fixed.sign(Fixed.zero) == 0 and
    Fixed.sign(Fixed.from_raw(1)) == 1

expect Fixed.to_raw(Fixed.min(Fixed.from_raw(-5), Fixed.from_raw(3))) == -5 and
    Fixed.to_raw(Fixed.max(Fixed.from_raw(-5), Fixed.from_raw(3))) == 3

expect equals_raw(Fixed.clamp(Fixed.from_raw(10), Fixed.from_raw(0), Fixed.from_raw(100)), 10) and
    equals_raw(Fixed.clamp(Fixed.from_raw(-10), Fixed.from_raw(0), Fixed.from_raw(100)), 0) and
    equals_raw(Fixed.clamp(Fixed.from_raw(150), Fixed.from_raw(0), Fixed.from_raw(100)), 100)

expect match Fixed.clamp(Fixed.from_raw(50), Fixed.from_raw(100), Fixed.from_raw(0)) {
    Err(InvalidRange) => Bool.True
    _ => Bool.False
}
