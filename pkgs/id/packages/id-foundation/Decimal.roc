## Read and write unsigned fixed-point values without rounding or floating point.
Decimal := {}.{
    ## Maximum decimal places representable in an unsigned 64-bit integer.
    max_scale : U64
    max_scale = 19

    ## Exact integer power of ten (10^places) for scales 0..19.
    pow10 : U64 -> Try(U64, [InvalidScale])
    pow10 = |places| {
        if places > max_scale {
            Err(InvalidScale)
        } else {
            Ok(pow10_valid(places, 1))
        }
    }

    ## Overflow-checked addition for same-scale fixed-point values.
    checked_add : U64, U64 -> Try(U64, [Overflow])
    checked_add = |a, b| {
        if a > 18446744073709551615 - b {
            Err(Overflow)
        } else {
            Ok(a + b)
        }
    }

    ## Underflow-checked subtraction for same-scale fixed-point values.
    checked_sub : U64, U64 -> Try(U64, [Underflow])
    checked_sub = |a, b| {
        if a < b {
            Err(Underflow)
        } else {
            Ok(a - b)
        }
    }

    ## Exact scale increase from `from_places` to `to_places` without rounding.
    ## Fails with `Precision` when `to_places < from_places`.
    rescale_up : U64, U64, U64 -> Try(U64, [InvalidScale, Precision, Overflow])
    rescale_up = |value, from_places, to_places| {
        if from_places > max_scale or to_places > max_scale {
            Err(InvalidScale)
        } else if to_places < from_places {
            Err(Precision)
        } else {
            factor = pow10_valid(to_places - from_places, 1)
            if value > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                Ok(value * factor)
            }
        }
    }

    parse : Str, U64 -> Try(U64, [InvalidScale, InvalidNumber, Precision, Overflow])
    parse = |text, places| {
        if places > max_scale {
            Err(InvalidScale)
        } else if Str.count_utf8_bytes(text) == 0 or Str.count_utf8_bytes(text) > 64 {
            Err(InvalidNumber)
        } else {
            match Str.split_on(text, ".") {
                [whole] => scaled(whole, "", places)
                [whole, fraction] => {
                    if fraction == "" { Err(InvalidNumber) } else { scaled(whole, fraction, places) }
                }
                _ => Err(InvalidNumber)
            }
        }
    }

    format : U64, U64 -> Try(Str, [InvalidScale])
    format = |value, places| {
        if places > max_scale {
            Err(InvalidScale)
        } else if places == 0 {
            Ok(value.to_str())
        } else {
            text = value.to_str()
            n = Str.count_utf8_bytes(text)
            padding = if n > places { 0 } else { places + 1 - n }
            bytes = Str.to_utf8(Str.concat(zeros(padding), text))
            point = List.len(bytes) - places
            left = Str.from_utf8_lossy(List.take_first(bytes, point))
            right = Str.from_utf8_lossy(List.drop_first(bytes, point))
            Ok(Str.join_with([left, right], "."))
        }
    }

    ## Format like `format`, then trim trailing fractional zeros and any trailing decimal point.
    format_trimmed : U64, U64 -> Try(Str, [InvalidScale])
    format_trimmed = |value, places| {
        match format(value, places) {
            Err(InvalidScale) => Err(InvalidScale)
            Ok(formatted) => {
                if places == 0 {
                    Ok(formatted)
                } else {
                    match Str.split_on(formatted, ".") {
                        [left, right] => {
                            trimmed = trim_trailing_zeros(Str.to_utf8(right))
                            if List.is_empty(trimmed) {
                                Ok(left)
                            } else {
                                Ok(Str.join_with([left, Str.from_utf8_lossy(trimmed)], "."))
                            }
                        }
                        _ => Ok(formatted)
                    }
                }
            }
        }
    }
}

pow10_valid : U64, U64 -> U64
pow10_valid = |remaining, acc| {
    if remaining == 0 {
        acc
    } else {
        pow10_valid(remaining - 1, acc * 10)
    }
}

trim_trailing_zeros : List(U8) -> List(U8)
trim_trailing_zeros = |bytes| {
    match List.last(bytes) {
        Ok(48) => trim_trailing_zeros(List.drop_last(bytes, 1))
        _ => bytes
    }
}

scaled : Str, Str, U64 -> Try(U64, [InvalidScale, InvalidNumber, Precision, Overflow])
scaled = |whole, fraction, places| {
    n = Str.count_utf8_bytes(fraction)
    if whole == "" {
        Err(InvalidNumber)
    } else if n > places {
        Err(Precision)
    } else {
        digits = Str.join_with([whole, fraction, zeros(places - n)], "")
        parsed = List.fold(Str.to_utf8(digits), { value: 0, valid: Bool.True, overflow: Bool.False }, accumulate)
        if !parsed.valid { Err(InvalidNumber) }
        else if parsed.overflow { Err(Overflow) }
        else { Ok(parsed.value) }
    }
}

zeros : U64 -> Str
zeros = |count| Str.join_with(List.repeat("0", count), "")

Scan : { value : U64, valid : Bool, overflow : Bool }

accumulate : Scan, U8 -> Scan
accumulate = |acc, byte| {
    if byte < 48 or byte > 57 {
        { ..acc, valid: Bool.False }
    } else {
        digit = (byte - 48).to_u64()
        if acc.value > (18446744073709551615 - digit) / 10 {
            { ..acc, overflow: Bool.True }
        } else {
            { ..acc, value: acc.value * 10 + digit }
        }
    }
}

expect Decimal.max_scale == 19
expect Decimal.pow10(0) == Ok(1)
expect Decimal.pow10(3) == Ok(1000)
expect Decimal.pow10(19) == Ok(10000000000000000000)
expect Decimal.pow10(20) == Err(InvalidScale)
expect Decimal.checked_add(120, 30) == Ok(150)
expect Decimal.checked_add(18446744073709551615, 0) == Ok(18446744073709551615)
expect Decimal.checked_add(18446744073709551615, 1) == Err(Overflow)
expect Decimal.checked_sub(120, 30) == Ok(90)
expect Decimal.checked_sub(30, 30) == Ok(0)
expect Decimal.checked_sub(29, 30) == Err(Underflow)
expect Decimal.rescale_up(42, 1, 3) == Ok(4200)
expect Decimal.rescale_up(42, 2, 2) == Ok(42)
expect Decimal.rescale_up(42, 3, 2) == Err(Precision)
expect Decimal.rescale_up(42, 0, 20) == Err(InvalidScale)
expect Decimal.rescale_up(2, 0, 19) == Err(Overflow)
expect Decimal.format_trimmed(420, 2) == Ok("4.2")
expect Decimal.format_trimmed(400, 2) == Ok("4")
expect Decimal.format_trimmed(0, 2) == Ok("0")
expect Decimal.format_trimmed(7, 4) == Ok("0.0007")
expect Decimal.format_trimmed(42, 0) == Ok("42")
expect Decimal.format_trimmed(1, 20) == Err(InvalidScale)
