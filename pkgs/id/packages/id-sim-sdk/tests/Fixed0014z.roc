import sim.Fixed

## Public package regression tests for `sim.Fixed` (Q16.16 signed fixed-point).
Fixed0014z := {}.{}

equals_raw = |result, expected| match result {
    Ok(value) => Fixed.to_raw(value) == expected
    Err(_) => Bool.False
}

has_overflow = |result| match result {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

## Bounds, `from_int`, rounding modes (`to_int`, `floor_int`, `ceil_int`, `round_int_even`).
expect {
    pos_half = Fixed.from_raw(32768)
    neg_half = Fixed.from_raw(-32768)
    one_and_half = Fixed.from_raw(98304)
    neg_one_and_half = Fixed.from_raw(-98304)
    has_overflow(Fixed.from_int(-32769))
        and has_overflow(Fixed.from_int(32768))
        and Fixed.to_int(one_and_half) == 1
        and Fixed.floor_int(one_and_half) == 1
        and Fixed.ceil_int(one_and_half) == 2
        and Fixed.to_int(neg_one_and_half) == -1
        and Fixed.floor_int(neg_one_and_half) == -2
        and Fixed.ceil_int(neg_one_and_half) == -1
        and Fixed.round_int_even(pos_half) == 0
        and Fixed.round_int_even(neg_half) == 0
        and Fixed.round_int_even(one_and_half) == 2
        and Fixed.round_int_even(neg_one_and_half) == -2
}

## Sign, min/max, clamp validation, and checked `abs` / `negate` on `I32` min.
expect {
    min_fixed = Fixed.from_raw(-2147483648)
    Fixed.sign(Fixed.neg_one) == -1
        and Fixed.sign(Fixed.zero) == 0
        and Fixed.sign(Fixed.one) == 1
        and Fixed.to_raw(Fixed.min(Fixed.neg_one, Fixed.one)) == -65536
        and Fixed.to_raw(Fixed.max(Fixed.neg_one, Fixed.one)) == 65536
        and (match Fixed.clamp(Fixed.zero, Fixed.one, Fixed.neg_one) {
            Err(InvalidRange) => Bool.True
            _ => Bool.False
        })
        and equals_raw(Fixed.clamp(Fixed.neg_one, Fixed.zero, Fixed.one), 0)
        and equals_raw(Fixed.clamp(Fixed.one, Fixed.zero, Fixed.half), 32768)
        and has_overflow(Fixed.negate(min_fixed))
        and has_overflow(Fixed.abs(min_fixed))
        and equals_raw(Fixed.abs(Fixed.neg_one), 65536)
}

## Checked `div`, `sqrt`, `hypot`, `sum_products`, and `difference_products`.
expect {
    three = Fixed.from_raw(3 * 65536)
    four = Fixed.from_raw(4 * 65536)
    five = Fixed.from_raw(5 * 65536)
    nine = Fixed.from_raw(9 * 65536)
    match (Fixed.div(Fixed.one, Fixed.zero), Fixed.sqrt(Fixed.neg_one)) {
        (Err(DivideByZero), Err(NegativeInput)) =>
            equals_raw(Fixed.div(nine, three), 3 * 65536)
                and equals_raw(Fixed.sqrt(nine), 3 * 65536)
                and equals_raw(Fixed.hypot(three, four), 5 * 65536)
                and equals_raw(Fixed.sum_products(three, four, Fixed.one, five), 17 * 65536)
                and equals_raw(Fixed.difference_products(four, five, three, three), 11 * 65536)
        _ => Bool.False
    }
}
