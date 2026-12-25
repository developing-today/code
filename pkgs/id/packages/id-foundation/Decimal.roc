## Read and write unsigned fixed-point values without rounding or floating point.
Decimal := {}.{
    parse : Str, U64 -> Try(U64, [InvalidScale, InvalidNumber, Precision, Overflow])
    parse = |text, places| {
        if places > 19 {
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
        if places > 19 {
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

    ## Exact integer scale factor `10^places` for valid scales (`0..=19`).
    scale_factor : U64 -> Try(U64, [InvalidScale])
    scale_factor = |places| {
        if places > 19 { Err(InvalidScale) }
        else { Ok(pow10(places)) }
    }

    ## Integer whole-number portion of a scaled fixed-point value.
    whole_part : U64, U64 -> Try(U64, [InvalidScale])
    whole_part = |value, places| {
        if places > 19 { Err(InvalidScale) }
        else { Ok(value / pow10(places)) }
    }

    ## Scaled fractional remainder in `0..(10^places)`.
    fractional_part : U64, U64 -> Try(U64, [InvalidScale])
    fractional_part = |value, places| {
        if places > 19 { Err(InvalidScale) }
        else { Ok(value % pow10(places)) }
    }

    ## Losslessly convert a scaled fixed-point value between two decimal scales.
    ## Fails with `Precision` if downscaling would discard non-zero digits, or
    ## `Overflow` if upscaling exceeds `U64` capacity.
    rescale : U64, U64, U64 -> Try(U64, [InvalidScale, Precision, Overflow])
    rescale = |value, from_places, to_places| {
        if from_places > 19 or to_places > 19 {
            Err(InvalidScale)
        } else if from_places == to_places {
            Ok(value)
        } else if to_places > from_places {
            factor = pow10(to_places - from_places)
            if value > 18446744073709551615 / factor { Err(Overflow) }
            else { Ok(value * factor) }
        } else {
            factor = pow10(from_places - to_places)
            if value % factor != 0 { Err(Precision) }
            else { Ok(value / factor) }
        }
    }

    ## Overflow-checked addition of two same-scale fixed-point values.
    add_checked : U64, U64 -> Try(U64, [Overflow])
    add_checked = |a, b| {
        if a > 18446744073709551615 - b { Err(Overflow) }
        else { Ok(a + b) }
    }

    ## Underflow-checked subtraction of two same-scale fixed-point values.
    sub_checked : U64, U64 -> Try(U64, [Underflow])
    sub_checked = |a, b| {
        if a < b { Err(Underflow) }
        else { Ok(a - b) }
    }

    ## Combine a whole part and scaled fractional remainder (`0..<10^places`) into a fixed-point value.
    from_parts : U64, U64, U64 -> Try(U64, [InvalidScale, Precision, Overflow])
    from_parts = |whole, fraction, places| {
        if places > 19 {
            Err(InvalidScale)
        } else {
            factor = pow10(places)
            if fraction >= factor {
                Err(Precision)
            } else if whole > (18446744073709551615 - fraction) / factor {
                Err(Overflow)
            } else {
                Ok(whole * factor + fraction)
            }
        }
    }

    ## Format a scaled fixed-point value, stripping trailing fractional zeros and any trailing decimal point.
    format_trimmed : U64, U64 -> Try(Str, [InvalidScale])
    format_trimmed = |value, places| match Decimal.format(value, places) {
        Err(reason) => Err(reason)
        Ok(formatted) => {
            if places == 0 {
                Ok(formatted)
            } else {
                bytes = Str.to_utf8(formatted)
                trimmed_len = trim_trailing_zeros_len(bytes, List.len(bytes))
                final_len = if trimmed_len > 0 and (List.get(bytes, trimmed_len - 1) ?? 0) == 46 {
                    trimmed_len - 1
                } else {
                    trimmed_len
                }
                Ok(Str.from_utf8_lossy(List.take_first(bytes, final_len)))
            }
        }
    }

    ## True when the scaled integer value is zero.
    is_zero : U64 -> Bool
    is_zero = |value| value == 0

    ## Absolute difference between two same-scale unsigned values without underflow.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Clamp a scaled value into the inclusive range `[lo, hi]`.
    ## If `lo > hi`, returns `lo`.
    clamp : U64, U64, U64 -> U64
    clamp = |value, lo, hi| {
        if value < lo { lo }
        else if value > hi { hi }
        else { value }
    }

    ## Multiply a scaled value by an integer factor with overflow protection.
    mul_u64_checked : U64, U64 -> Try(U64, [Overflow])
    mul_u64_checked = |value, factor| {
        if factor == 0 {
            Ok(0)
        } else if value > 18446744073709551615 / factor {
            Err(Overflow)
        } else {
            Ok(value * factor)
        }
    }

    ## True when the scaled value has no nonzero fractional digits at `places`.
    is_whole : U64, U64 -> Try(Bool, [InvalidScale])
    is_whole = |value, places| {
        if places > 19 {
            Err(InvalidScale)
        } else {
            Ok(value % pow10(places) == 0)
        }
    }

    ## Saturating addition of two same-scale fixed-point values, clamping at `U64` max.
    add_saturating : U64, U64 -> U64
    add_saturating = |a, b| {
        if a > 18446744073709551615 - b { 18446744073709551615 }
        else { a + b }
    }

    ## Saturating subtraction of two same-scale fixed-point values, flooring at zero.
    sub_saturating : U64, U64 -> U64
    sub_saturating = |a, b| {
        if a <= b { 0 }
        else { a - b }
    }

    ## Truncating division of a scaled value by an unsigned integer divisor.
    div_u64_checked : U64, U64 -> Try(U64, [DivisionByZero])
    div_u64_checked = |value, divisor| {
        if divisor == 0 { Err(DivisionByZero) }
        else { Ok(value / divisor) }
    }

    ## Exact division of a scaled value by an unsigned integer divisor.
    ## Fails with `Precision` if a non-zero remainder would be discarded.
    div_u64_exact : U64, U64 -> Try(U64, [DivisionByZero, Precision])
    div_u64_exact = |value, divisor| {
        if divisor == 0 { Err(DivisionByZero) }
        else if value % divisor != 0 { Err(Precision) }
        else { Ok(value / divisor) }
    }

    ## Overflow-checked sum of a list of same-scale fixed-point values.
    sum_checked : List(U64) -> Try(U64, [Overflow])
    sum_checked = |values| {
        List.fold(values, Ok(0), |acc, item| match acc {
            Err(Overflow) => Err(Overflow)
            Ok(total) => Decimal.add_checked(total, item)
        })
    }

    ## Align two unsigned fixed-point values `(a, places_a)` and `(b, places_b)` to
    ## their higher common decimal scale without discarding precision.
    scale_to_common : U64, U64, U64, U64 -> Try({ a : U64, b : U64, places : U64 }, [InvalidScale, Overflow])
    scale_to_common = |a, places_a, b, places_b| {
        if places_a > 19 or places_b > 19 {
            Err(InvalidScale)
        } else if places_a == places_b {
            Ok({ a, b, places: places_a })
        } else if places_a < places_b {
            factor = pow10(places_b - places_a)
            if a > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                Ok({ a: a * factor, b, places: places_b })
            }
        } else {
            factor = pow10(places_a - places_b)
            if b > 18446744073709551615 / factor {
                Err(Overflow)
            } else {
                Ok({ a, b: b * factor, places: places_a })
            }
        }
    }

    ## Compare two unsigned fixed-point values at potentially different scales.
    compare_scaled : U64, U64, U64, U64 -> Try([LT, EQ, GT], [InvalidScale, Overflow])
    compare_scaled = |a, places_a, b, places_b| match Decimal.scale_to_common(a, places_a, b, places_b) {
        Err(reason) => Err(reason)
        Ok(aligned) => {
            if aligned.a < aligned.b { Ok(LT) }
            else if aligned.a > aligned.b { Ok(GT) }
            else { Ok(EQ) }
        }
    }

    ## Saturating multiplication of a scaled value by an integer factor, clamping at `U64` max.
    mul_u64_saturating : U64, U64 -> U64
    mul_u64_saturating = |value, factor| {
        if factor == 0 {
            0
        } else if value > 18446744073709551615 / factor {
            18446744073709551615
        } else {
            value * factor
        }
    }
}

scaled : Str, Str, U64 -> Try(U64, [InvalidScale, InvalidNumber, Precision, Overflow])
scaled = |whole, fraction, places| {
    n = Str.count_utf8_bytes(fraction)
    if whole == "" or !all_ascii_digits(whole) or !all_ascii_digits(fraction) {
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

all_ascii_digits : Str -> Bool
all_ascii_digits = |text| List.all(Str.to_utf8(text), |byte| byte >= 48 and byte <= 57)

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

pow10 : U64 -> U64
pow10 = |n| pow10_loop(n, 1)

pow10_loop : U64, U64 -> U64
pow10_loop = |rem, acc| if rem == 0 { acc } else { pow10_loop(rem - 1, acc * 10) }

trim_trailing_zeros_len : List(U8), U64 -> U64
trim_trailing_zeros_len = |bytes, len| {
    if len > 0 and (List.get(bytes, len - 1) ?? 0) == 48 {
        trim_trailing_zeros_len(bytes, len - 1)
    } else {
        len
    }
}

expect Decimal.parse("12.34", 2) == Ok(1234)
expect Decimal.parse("12", 2) == Ok(1200)
expect Decimal.parse("0.05", 2) == Ok(5)
expect Decimal.parse("12.345", 2) == Err(Precision)
expect Decimal.parse("12.abc", 2) == Err(InvalidNumber)
expect Decimal.parse("ab.123", 2) == Err(InvalidNumber)
expect Decimal.parse("12.", 2) == Err(InvalidNumber)
expect Decimal.parse("1", 20) == Err(InvalidScale)
expect Decimal.format(1234, 2) == Ok("12.34")
expect Decimal.format(5, 2) == Ok("0.05")
expect Decimal.format(42, 0) == Ok("42")
expect Decimal.format(1, 20) == Err(InvalidScale)
expect Decimal.scale_factor(0) == Ok(1)
expect Decimal.scale_factor(3) == Ok(1000)
expect Decimal.scale_factor(19) == Ok(10000000000000000000)
expect Decimal.scale_factor(20) == Err(InvalidScale)
expect Decimal.whole_part(1234, 2) == Ok(12)
expect Decimal.fractional_part(1234, 2) == Ok(34)
expect Decimal.whole_part(42, 0) == Ok(42)
expect Decimal.fractional_part(42, 0) == Ok(0)
expect Decimal.rescale(1250, 2, 4) == Ok(125000)
expect Decimal.rescale(125000, 4, 2) == Ok(1250)
expect Decimal.rescale(125005, 4, 2) == Err(Precision)
expect Decimal.rescale(2, 0, 19) == Err(Overflow)
expect Decimal.rescale(1, 0, 19) == Ok(10000000000000000000)
expect Decimal.rescale(10, 20, 2) == Err(InvalidScale)
expect Decimal.add_checked(1200, 34) == Ok(1234)
expect Decimal.add_checked(18446744073709551615, 1) == Err(Overflow)
expect Decimal.sub_checked(1234, 34) == Ok(1200)
expect Decimal.sub_checked(10, 11) == Err(Underflow)
expect Decimal.from_parts(12, 34, 2) == Ok(1234)
expect Decimal.from_parts(42, 0, 0) == Ok(42)
expect Decimal.from_parts(12, 100, 2) == Err(Precision)
expect Decimal.from_parts(2, 0, 19) == Err(Overflow)
expect Decimal.from_parts(1, 0, 20) == Err(InvalidScale)
expect Decimal.format_trimmed(1200, 2) == Ok("12")
expect Decimal.format_trimmed(1250, 2) == Ok("12.5")
expect Decimal.format_trimmed(5, 2) == Ok("0.05")
expect Decimal.format_trimmed(0, 2) == Ok("0")
expect Decimal.format_trimmed(100, 0) == Ok("100")
expect Decimal.format_trimmed(1, 20) == Err(InvalidScale)
expect Decimal.is_zero(0) == Bool.True
expect Decimal.is_zero(1) == Bool.False
expect Decimal.abs_diff(1234, 1200) == 34
expect Decimal.abs_diff(1200, 1234) == 34
expect Decimal.abs_diff(500, 500) == 0
expect Decimal.clamp(50, 10, 100) == 50
expect Decimal.clamp(5, 10, 100) == 10
expect Decimal.clamp(150, 10, 100) == 100
expect Decimal.clamp(50, 80, 20) == 80
expect Decimal.mul_u64_checked(1234, 0) == Ok(0)
expect Decimal.mul_u64_checked(1234, 3) == Ok(3702)
expect Decimal.mul_u64_checked(18446744073709551615, 2) == Err(Overflow)
expect Decimal.is_whole(1200, 2) == Ok(Bool.True)
expect Decimal.is_whole(1205, 2) == Ok(Bool.False)
expect Decimal.is_whole(42, 0) == Ok(Bool.True)
expect Decimal.is_whole(1, 20) == Err(InvalidScale)
expect Decimal.add_saturating(1200, 34) == 1234
expect Decimal.add_saturating(18446744073709551615, 10) == 18446744073709551615
expect Decimal.sub_saturating(1234, 34) == 1200
expect Decimal.sub_saturating(10, 25) == 0
expect Decimal.div_u64_checked(1234, 10) == Ok(123)
expect Decimal.div_u64_checked(1234, 0) == Err(DivisionByZero)
expect Decimal.div_u64_exact(1230, 10) == Ok(123)
expect Decimal.div_u64_exact(1234, 10) == Err(Precision)
expect Decimal.div_u64_exact(1234, 0) == Err(DivisionByZero)
expect Decimal.sum_checked([]) == Ok(0)
expect Decimal.sum_checked([100, 250, 50]) == Ok(400)
expect Decimal.sum_checked([18446744073709551615, 1]) == Err(Overflow)
expect Decimal.scale_to_common(125, 2, 12500, 4) == Ok({ a: 12500, b: 12500, places: 4 })
expect Decimal.scale_to_common(12500, 4, 125, 2) == Ok({ a: 12500, b: 12500, places: 4 })
expect Decimal.scale_to_common(42, 0, 42, 0) == Ok({ a: 42, b: 42, places: 0 })
expect Decimal.scale_to_common(2, 0, 1, 19) == Err(Overflow)
expect Decimal.scale_to_common(1, 20, 1, 2) == Err(InvalidScale)
expect Decimal.compare_scaled(125, 2, 1250, 3) == Ok(EQ)
expect Decimal.compare_scaled(125, 2, 1251, 3) == Ok(LT)
expect Decimal.compare_scaled(126, 2, 1259, 3) == Ok(GT)
expect Decimal.compare_scaled(2, 0, 1, 19) == Err(Overflow)
expect Decimal.compare_scaled(1, 2, 1, 20) == Err(InvalidScale)
expect Decimal.mul_u64_saturating(1234, 0) == 0
expect Decimal.mul_u64_saturating(1234, 3) == 3702
expect Decimal.mul_u64_saturating(18446744073709551615, 2) == 18446744073709551615
