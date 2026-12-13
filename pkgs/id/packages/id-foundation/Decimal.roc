## Read and write unsigned fixed-point values without rounding or floating point.
Decimal := {}.{
    parse : Str, U64 -> Try(U64, [InvalidScale, InvalidNumber, Precision, Overflow])
    parse = |text, places| {
        if places > 19 {
            Err(InvalidScale)
        } else if Str.count_utf8_bytes(text) == 0 or Str.count_utf8_bytes(text) > 64 {
            Err(InvalidNumber)
        } else {
            parts = Str.split_on(text, ".")
            whole = List.get(parts, 0) ?? ""
            fraction = List.get(parts, 1) ?? ""
            n = Str.count_utf8_bytes(fraction)
            if List.len(parts) > 2 or whole == "" or (List.len(parts) == 2 and n == 0) {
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
