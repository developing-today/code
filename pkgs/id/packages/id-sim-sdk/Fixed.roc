## Signed Q16.16 arithmetic with explicit overflow and rounding.
## The raw I32 gives values from -32768 to 32767 + 65535/65536.
Fixed := { raw : I32 }.{
    scale : I64
    scale = 65536

    ## Canonical additive and multiplicative Q16.16 identities.
    zero : Fixed
    zero = { raw: 0 }

    one : Fixed
    one = { raw: 65536 }

    from_raw : I32 -> Fixed
    from_raw = |bits| { raw: bits }

    to_raw : Fixed -> I32
    to_raw = |value| value.raw

    from_int : I64 -> Try(Fixed, [Overflow])
    from_int = |value|
        if value < -32768 or value > 32767 { Err(Overflow) }
        else { checked(value * scale) }

    ## Discard the fractional part, rounding toward zero.
    to_int : Fixed -> I64
    to_int = |value| I64.div_trunc_by(wide(value), scale)

    ## Round toward negative infinity, for example to the containing cell.
    floor_int : Fixed -> I64
    floor_int = |value| {
        whole = to_int(value)
        if wide(value) < whole * scale { whole - 1 } else { whole }
    }

    ## Round toward positive infinity. The widened integer can hold 32768.
    ceil_int : Fixed -> I64
    ceil_int = |value| {
        whole = to_int(value)
        if wide(value) > whole * scale { whole + 1 } else { whole }
    }

    ## Round to the closest integer without floats; exact halves choose even.
    round_int_even : Fixed -> I64
    round_int_even = |value| {
        whole = to_int(value)
        fraction = wide(value) - whole * scale
        magnitude = if fraction < 0 { 0 - fraction } else { fraction }
        half = scale / 2
        if magnitude < half or (magnitude == half and whole % 2 == 0) {
            whole
        } else if fraction < 0 {
            whole - 1
        } else {
            whole + 1
        }
    }

    add : Fixed, Fixed -> Try(Fixed, [Overflow])
    add = |left, right| checked(wide(left) + wide(right))

    sub : Fixed, Fixed -> Try(Fixed, [Overflow])
    sub = |left, right| checked(wide(left) - wide(right))

    negate : Fixed -> Try(Fixed, [Overflow])
    negate = |value| checked(0 - wide(value))

    ## Exact checked magnitude; rejects I32 min (-32768.0) instead of wrapping.
    abs : Fixed -> Try(Fixed, [Overflow])
    abs = |value| if value.raw < 0 { negate(value) } else { Ok(value) }

    ## Return -1 for negative, 0 for zero, and 1 for positive values.
    sign : Fixed -> I64
    sign = |value|
        if value.raw < 0 { -1 }
        else if value.raw > 0 { 1 }
        else { 0 }

    min : Fixed, Fixed -> Fixed
    min = |left, right| if left.raw <= right.raw { left } else { right }

    max : Fixed, Fixed -> Fixed
    max = |left, right| if left.raw >= right.raw { left } else { right }

    ## Clamp a value to an inclusive [low, high] interval.
    clamp : Fixed, Fixed, Fixed -> Try(Fixed, [InvalidRange])
    clamp = |value, low, high|
        if low.raw > high.raw { Err(InvalidRange) }
        else if value.raw < low.raw { Ok(low) }
        else if value.raw > high.raw { Ok(high) }
        else { Ok(value) }

    ## Keep the full I64 product before rescaling toward zero.
    mul : Fixed, Fixed -> Try(Fixed, [Overflow])
    mul = |left, right| checked(I64.div_trunc_by(wide(left) * wide(right), scale))

    ## Add two full-width products before rescaling once toward zero.
    ## Reject an unrepresentable final value without adding terms that
    ## could overflow I64. Opposing products may cancel without narrowing.
    sum_products : Fixed, Fixed, Fixed, Fixed -> Try(Fixed, [Overflow])
    sum_products = |a, b, c, d| round_products(wide(a) * wide(b), wide(c) * wide(d))

    ## Compute a*b - c*d before one rescaling toward zero. Negating a
    ## widened product is safe even when a fixed-point operand is I32 min.
    difference_products : Fixed, Fixed, Fixed, Fixed -> Try(Fixed, [Overflow])
    difference_products = |a, b, c, d| round_products(wide(a) * wide(b), 0 - (wide(c) * wide(d)))

    round_products : I64, I64 -> Try(Fixed, [Overflow])
    round_products = |first, second| {
        # Exclusive bounds in product units, accounting for signed truncation.
        # Subtracting a single I32 product from either bound fits in I64.
        lower = -2147483649 * scale
        upper = 2147483648 * scale
        if second <= lower - first or second >= upper - first {
            Err(Overflow)
        } else {
            checked(I64.div_trunc_by(first + second, scale))
        }
    }

    ## Scale before dividing, and round toward zero. Never saturate or wrap.
    div : Fixed, Fixed -> Try(Fixed, [Overflow, DivideByZero])
    div = |left, right| {
        if right.raw == 0 { Err(DivideByZero) }
        else {
            match checked(I64.div_trunc_by(wide(left) * scale, wide(right))) {
                Err(Overflow) => Err(Overflow)
                Ok(value) => Ok(value)
            }
        }
    }

    ## Square root rounded down to the nearest representable Q16.16 value.
    ## The nonnegative I32 raw input times scale is below 2^47. The trial
    ## interval uses an exclusive 2^24 upper bound; its squares fit in I64.
    sqrt : Fixed -> Try(Fixed, [NegativeInput, Overflow])
    sqrt = |value| {
        if value.raw < 0 {
            Err(NegativeInput)
        } else {
            root = floor_root(wide(value) * scale, 0, 16777216)
            match checked(root) {
                Ok(result) => Ok(result)
                Err(Overflow) => Err(Overflow)
            }
        }
    }

    ## Euclidean length of two Q16.16 components, floored to one raw unit.
    ## The square of each signed I32 fits I64. Test the sum against the
    ## exclusive I32 output bound before adding, even for two minimum axes.
    hypot : Fixed, Fixed -> Try(Fixed, [Overflow])
    hypot = |x, y| {
        left = wide(x)
        right = wide(y)
        left_squared = left * left
        right_squared = right * right
        limit : I64
        limit = 4611686018427387904
        if right_squared >= limit - left_squared {
            Err(Overflow)
        } else {
            checked(floor_root(left_squared + right_squared, 0, 2147483648))
        }
    }

    floor_root : I64, I64, I64 -> I64
    floor_root = |target, lower, upper| {
        if upper - lower <= 1 {
            lower
        } else {
            middle = lower + I64.div_trunc_by(upper - lower, 2)
            if middle * middle <= target {
                floor_root(target, middle, upper)
            } else {
                floor_root(target, lower, middle)
            }
        }
    }

    ## Canonical Q16.16 one-half (`0.5`) and negative one (`-1.0`).
    half : Fixed
    half = { raw: 32768 }

    neg_one : Fixed
    neg_one = { raw: -65536 }

    ## True when the value is exactly zero.
    is_zero : Fixed -> Bool
    is_zero = |value| value.raw == 0

    ## True when the value is strictly greater than zero.
    is_positive : Fixed -> Bool
    is_positive = |value| value.raw > 0

    ## True when the value is strictly less than zero.
    is_negative : Fixed -> Bool
    is_negative = |value| value.raw < 0

    ## Signed fractional component toward zero (`value - to_int(value)`).
    frac : Fixed -> Fixed
    frac = |value| {
        whole = to_int(value)
        match checked(wide(value) - whole * scale) {
            Ok(part) => part
            Err(Overflow) => zero
        }
    }

    ## Checked linear interpolation `a + (b - a) * t` in Q16.16 fixed point.
    lerp : Fixed, Fixed, Fixed -> Try(Fixed, [Overflow])
    lerp = |a, b, t| match sub(b, a) {
        Err(Overflow) => Err(Overflow)
        Ok(delta) => match mul(delta, t) {
            Err(Overflow) => Err(Overflow)
            Ok(step) => add(a, step)
        }
    }

    wide : Fixed -> I64
    wide = |value| I32.to_i64(value.raw)

    checked : I64 -> Try(Fixed, [Overflow])
    checked = |value| match I64.to_i32_try(value) {
        Ok(bits) => Ok({ raw: bits })
        Err(OutOfRange) => Err(Overflow)
    }

    ## Q16.16 zero constant.
    zero : Fixed
    zero = { raw: 0 }

    ## Q16.16 unit constant (1.0).
    one : Fixed
    one = { raw: 65536 }

    ## Checked absolute value; returns Err(Overflow) on I32 min (-32768.0).
    abs : Fixed -> Try(Fixed, [Overflow])
    abs = |value| if value.raw < 0 { negate(value) } else { Ok(value) }

    ## Smaller of two Q16.16 values.
    min : Fixed, Fixed -> Fixed
    min = |left, right| if left.raw <= right.raw { left } else { right }

    ## Larger of two Q16.16 values.
    max : Fixed, Fixed -> Fixed
    max = |left, right| if left.raw >= right.raw { left } else { right }

    ## Clamp value into the inclusive range [low, high].
    clamp : Fixed, Fixed, Fixed -> Fixed
    clamp = |value, low, high|
        if value.raw < low.raw { low }
        else if value.raw > high.raw { high }
        else { value }

    ## Signum of a Q16.16 value: -1, 0, or 1.
    sign : Fixed -> I64
    sign = |value| if value.raw < 0 { -1 } else if value.raw > 0 { 1 } else { 0 }
}

expect Fixed.is_zero(Fixed.zero) == Bool.True
expect Fixed.is_positive(Fixed.one) == Bool.True
expect Fixed.is_negative(Fixed.neg_one) == Bool.True
expect Fixed.to_raw(Fixed.frac({ raw: 98304 })) == 32768
expect Fixed.to_raw(Fixed.frac({ raw: -98304 })) == -32768
expect match Fixed.lerp(Fixed.zero, { raw: 655360 }, Fixed.half) {
    Ok(mid) => Fixed.to_int(mid) == 5
    Err(_) => Bool.False
}
