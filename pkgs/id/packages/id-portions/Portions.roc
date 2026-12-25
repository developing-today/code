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

    ## True when a parsed or computed fixed-point amount is below the invalid sentinel.
    is_valid : U64 -> Bool
    is_valid = |value| value < invalid

    ## Format a valid fixed-point integer back to canonical decimal text without floats.
    format : U64, U64 -> Try(Str, [InvalidAmount, InvalidPlaces])
    format = |value, places| {
        if value >= invalid {
            Err(InvalidAmount)
        } else if places > 3 {
            Err(InvalidPlaces)
        } else {
            match places {
                0 => Ok(U64.to_str(value))
                1 => {
                    whole = value / 10
                    frac = value % 10
                    Ok("${U64.to_str(whole)}.${U64.to_str(frac)}")
                }
                2 => {
                    whole = value / 100
                    frac = value % 100
                    pad = if frac < 10 { "0" } else { "" }
                    Ok("${U64.to_str(whole)}.${pad}${U64.to_str(frac)}")
                }
                _ => {
                    whole = value / 1000
                    frac = value % 1000
                    pad = if frac < 10 { "00" } else if frac < 100 { "0" } else { "" }
                    Ok("${U64.to_str(whole)}.${pad}${U64.to_str(frac)}")
                }
            }
        }
    }

    ## Split a valid fixed-point total evenly into integer shares plus exact remainder.
    split_even : U64, U64 -> Try({ share : U64, remainder : U64 }, [InvalidAmount, ZeroWays])
    split_even = |total, ways| {
        if total >= invalid {
            Err(InvalidAmount)
        } else if ways == 0 {
            Err(ZeroWays)
        } else {
            Ok({ share: total / ways, remainder: total % ways })
        }
    }

    ## Parse fixed-point decimal text into a Try result instead of returning the invalid sentinel.
    parse : Str, U64 -> Try(U64, [InvalidAmount])
    parse = |text, places| {
        value = amount(text, places)
        if is_valid(value) {
            Ok(value)
        } else {
            Err(InvalidAmount)
        }
    }

    ## Checked fixed-point addition that rejects invalid sentinels and sums reaching invalid.
    add : U64, U64 -> Try(U64, [InvalidAmount, Overflow])
    add = |left, right| {
        if left >= invalid or right >= invalid {
            Err(InvalidAmount)
        } else if right >= invalid - left {
            Err(Overflow)
        } else {
            Ok(left + right)
        }
    }

    ## Checked fixed-point subtraction that rejects invalid sentinels and negative results.
    sub : U64, U64 -> Try(U64, [InvalidAmount, Underflow])
    sub = |left, right| {
        if left >= invalid or right >= invalid {
            Err(InvalidAmount)
        } else if right > left {
            Err(Underflow)
        } else {
            Ok(left - right)
        }
    }

    ## Split a valid fixed-point total into up to 64 integer shares whose sum equals total.
    ## Any remainder is distributed +1 to the earliest shares in order.
    split_shares : U64, U64 -> Try(List(U64), [InvalidAmount, ZeroWays, TooManyWays])
    split_shares = |total, ways| {
        if total >= invalid {
            Err(InvalidAmount)
        } else if ways == 0 {
            Err(ZeroWays)
        } else if ways > 64 {
            Err(TooManyWays)
        } else {
            base = total / ways
            rem = total % ways
            Ok(List.map_with_index(List.repeat(Bool.True, ways), |_, index| {
                if index < rem { base + 1 } else { base }
            }))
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

expect Portions.is_valid(0) and Portions.is_valid(999999999) and !Portions.is_valid(Portions.invalid)
expect Portions.format(42, 0) == Ok("42")
expect Portions.format(1, 2) == Ok("0.01")
expect Portions.format(105, 2) == Ok("1.05")
expect Portions.format(1500, 3) == Ok("1.500")
expect Portions.format(7, 3) == Ok("0.007")
expect Portions.format(999999999, 3) == Ok("999999.999")
expect match Portions.format(12345, 2) {
    Ok(text) => Portions.amount(text, 2) == 12345
    Err(_) => Bool.False
}
expect Portions.format(Portions.invalid, 2) == Err(InvalidAmount)
expect Portions.format(10, 4) == Err(InvalidPlaces)
expect Portions.split_even(1000, 3) == Ok({ share: 333, remainder: 1 })
expect Portions.split_even(1000, 4) == Ok({ share: 250, remainder: 0 })
expect Portions.split_even(0, 5) == Ok({ share: 0, remainder: 0 })
expect Portions.split_even(Portions.invalid, 2) == Err(InvalidAmount)
expect Portions.split_even(100, 0) == Err(ZeroWays)

expect Portions.parse("12.34", 2) == Ok(1234)
expect Portions.parse("1.5", 3) == Ok(1500)
expect Portions.parse("bad", 2) == Err(InvalidAmount)
expect Portions.parse("1.234", 2) == Err(InvalidAmount)
expect Portions.add(125, 375) == Ok(500)
expect Portions.add(0, 999999999) == Ok(999999999)
expect Portions.add(999999999, 1) == Err(Overflow)
expect Portions.add(Portions.invalid, 1) == Err(InvalidAmount)
expect Portions.add(1, Portions.invalid) == Err(InvalidAmount)
expect Portions.sub(500, 125) == Ok(375)
expect Portions.sub(500, 500) == Ok(0)
expect Portions.sub(100, 101) == Err(Underflow)
expect Portions.sub(Portions.invalid, 1) == Err(InvalidAmount)
expect Portions.sub(1, Portions.invalid) == Err(InvalidAmount)
expect Portions.split_shares(1000, 3) == Ok([334, 333, 333])
expect Portions.split_shares(1001, 3) == Ok([334, 334, 333])
expect Portions.split_shares(1000, 4) == Ok([250, 250, 250, 250])
expect Portions.split_shares(0, 3) == Ok([0, 0, 0])
expect Portions.split_shares(Portions.invalid, 2) == Err(InvalidAmount)
expect Portions.split_shares(100, 0) == Err(ZeroWays)
expect Portions.split_shares(100, 65) == Err(TooManyWays)
