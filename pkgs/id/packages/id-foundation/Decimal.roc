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
