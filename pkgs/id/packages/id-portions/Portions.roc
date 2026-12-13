## Fixed point inputs for Bill Split and Recipe Scaler.
## Parse digit by digit, never passing through floating point.
Portions := {}.{
    ## A sentinel above every valid input, including the largest
    ## six-digit quantity with three fractional places.
    invalid : U64
    invalid = 1000000000

    amount : Str, U64 -> U64
    amount = |text, places| {
        bytes = Str.to_utf8(text)
        if places > 3 or List.len(bytes) > 16 {
            invalid
        } else {
            parsed = List.fold(bytes, { value: 0, dot: Bool.False, whole: 0, fraction: 0, ok: Bool.True }, |acc, b| {
                if !acc.ok {
                    acc
                } else if b == 46 and !acc.dot and acc.whole > 0 and places > 0 {
                    { ..acc, dot: Bool.True }
                } else if b < 48 or b > 57 or (acc.dot and acc.fraction >= places) or (!acc.dot and acc.whole >= 6) {
                    { ..acc, ok: Bool.False }
                } else {
                    value = acc.value * 10 + (b - 48).to_u64()
                    if acc.dot {
                        { ..acc, value, fraction: acc.fraction + 1 }
                    } else {
                        { ..acc, value, whole: acc.whole + 1 }
                    }
                }
            })
            if !parsed.ok or parsed.whole == 0 or (parsed.dot and parsed.fraction == 0) {
                invalid
            } else {
                match places - parsed.fraction {
                    0 => parsed.value
                    1 => parsed.value * 10
                    2 => parsed.value * 100
                    _ => parsed.value * 1000
                }
            }
        }
    }
}

expect Portions.amount("0.01", 2) == 1
expect Portions.amount("999999.999", 3) == 999999999
expect Portions.amount("1.5", 3) == 1500
expect Portions.amount("1.", 2) == Portions.invalid
expect Portions.amount("-1", 2) == Portions.invalid
expect Portions.amount("3.0", 0) == Portions.invalid
expect Portions.amount("1234567", 2) == Portions.invalid
expect Portions.amount("1.234", 2) == Portions.invalid
