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

    ## Checked addition for two fixed-point values sharing the same scale.
    add : U64, U64 -> Try(U64, [Overflow])
    add = |left, right| {
        if left > 18446744073709551615 - right {
            Err(Overflow)
        } else {
            Ok(left + right)
        }
    }

    ## Checked subtraction for two fixed-point values sharing the same scale.
    sub : U64, U64 -> Try(U64, [Underflow])
    sub = |left, right| {
        if left < right {
            Err(Underflow)
        } else {
            Ok(left - right)
        }
    }

    ## Losslessly upscale a value from `from_places` to `to_places` without rounding.
    rescale_up : U64, U64, U64 -> Try(U64, [InvalidScale, NarrowingScale, Overflow])
    rescale_up = |value, from_places, to_places| {
        if from_places > 19 or to_places > 19 {
            Err(InvalidScale)
        } else if to_places < from_places {
            Err(NarrowingScale)
        } else {
            mul_pow10(value, to_places - from_places)
        }
    }

    ## Format a fixed-point value while stripping redundant trailing fractional zeros.
    format_trimmed : U64, U64 -> Try(Str, [InvalidScale])
    format_trimmed = |value, places| {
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
            frac_bytes = List.drop_first(bytes, point)
            keep = last_nonzero_len(frac_bytes)
            if keep == 0 {
                Ok(left)
            } else {
                right = Str.from_utf8_lossy(List.take_first(frac_bytes, keep))
                Ok(Str.join_with([left, right], "."))
            }
        }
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

mul_pow10 : U64, U64 -> Try(U64, [Overflow])
mul_pow10 = |value, steps| {
    if steps == 0 {
        Ok(value)
    } else if value > 18446744073709551615 / 10 {
        Err(Overflow)
    } else {
        mul_pow10(value * 10, steps - 1)
    }
}

last_nonzero_len : List(U8) -> U64
last_nonzero_len = |bytes| {
    scanned = List.fold(bytes, { index: 0, keep: 0 }, |state, byte| {
        next = state.index + 1
        if byte == 48 { { index: next, keep: state.keep } }
        else { { index: next, keep: next } }
    })
    scanned.keep
}
