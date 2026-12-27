import sim.Fixed

## Public package regression tests for `sim.Fixed` (Q16.16 signed fixed-point).
Fixed0014z := {}.{}

## Bounds, `from_int`, rounding modes (`to_int`, `floor_int`, `ceil_int`, `round_int_even`).
expect {
    pos_half = Fixed.from_raw(32768)
    neg_half = Fixed.from_raw(-32768)
    one_and_half = Fixed.from_raw(98304)
    neg_one_and_half = Fixed.from_raw(-98304)
    Fixed.from_int(-32769) == Err(Overflow)
        and Fixed.from_int(32768) == Err(Overflow)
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
        and Fixed.min(Fixed.neg_one, Fixed.one) == Fixed.neg_one
        and Fixed.max(Fixed.neg_one, Fixed.one) == Fixed.one
        and Fixed.clamp(Fixed.zero, Fixed.one, Fixed.neg_one) == Err(InvalidRange)
        and Fixed.clamp(Fixed.neg_one, Fixed.zero, Fixed.one) == Ok(Fixed.zero)
        and Fixed.clamp(Fixed.one, Fixed.zero, Fixed.half) == Ok(Fixed.half)
        and Fixed.negate(min_fixed) == Err(Overflow)
        and Fixed.abs(min_fixed) == Err(Overflow)
        and Fixed.abs(Fixed.neg_one) == Ok(Fixed.one)
}

## Checked `div`, `sqrt`, `hypot`, `sum_products`, and `difference_products`.
expect {
    three = Fixed.from_raw(3 * 65536)
    four = Fixed.from_raw(4 * 65536)
    five = Fixed.from_raw(5 * 65536)
    nine = Fixed.from_raw(9 * 65536)
    Fixed.div(Fixed.one, Fixed.zero) == Err(DivideByZero)
        and Fixed.div(nine, three) == Ok(three)
        and Fixed.sqrt(Fixed.neg_one) == Err(NegativeInput)
        and Fixed.sqrt(nine) == Ok(three)
        and Fixed.hypot(three, four) == Ok(five)
        and Fixed.sum_products(three, four, Fixed.one, five) == Ok(Fixed.from_raw(17 * 65536))
        and Fixed.difference_products(four, five, three, three) == Ok(Fixed.from_raw(11 * 65536))
}
