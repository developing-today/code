## Signed Q16.16 arithmetic with explicit overflow and rounding.
## The raw I32 gives values from -32768 to 32767 + 65535/65536.
Fixed := { raw : I32 }.{
    scale : I64
    scale = 65536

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

    add : Fixed, Fixed -> Try(Fixed, [Overflow])
    add = |left, right| checked(wide(left) + wide(right))

    sub : Fixed, Fixed -> Try(Fixed, [Overflow])
    sub = |left, right| checked(wide(left) - wide(right))

    negate : Fixed -> Try(Fixed, [Overflow])
    negate = |value| checked(0 - wide(value))

    ## Keep the full I64 product before rescaling toward zero.
    mul : Fixed, Fixed -> Try(Fixed, [Overflow])
    mul = |left, right| checked(I64.div_trunc_by(wide(left) * wide(right), scale))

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

    wide : Fixed -> I64
    wide = |value| I32.to_i64(value.raw)

    checked : I64 -> Try(Fixed, [Overflow])
    checked = |value| match I64.to_i32_try(value) {
        Ok(bits) => Ok({ raw: bits })
        Err(OutOfRange) => Err(Overflow)
    }
}
