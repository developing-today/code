## Validate required UTF-8 input and bounded unsigned decimal fields.
Validate := {}.{
    ## Preserve original text. Only ASCII space, tab, CR and LF count as blank.
    required : Str, U64 -> Try(Str, [TooLong, Blank])
    required = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.all(bytes, |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10) {
                Err(Blank)
            } else {
                # As in Line, do not reuse raw after conversion on wasm32.
                Ok(Str.from_utf8_lossy(bytes))
            }
        }
    }

    ## Accept ASCII digits only, including leading zeros. Bounds are inclusive.
    natural : Str, U64, U64 -> Try(U64, [InvalidBounds, BadDigits, OutOfRange])
    natural = |raw, lower, upper| {
        if lower > upper {
            Err(InvalidBounds)
        } else {
            bytes = Str.to_utf8(raw)
            if List.len(bytes) == 0 or List.any(bytes, |byte| byte < 48 or byte > 57) {
                Err(BadDigits)
            } else {
                accumulate(bytes, 0, 0, lower, upper)
            }
        }
    }
    ## Reject oversized input before decoding any digits.
    ## Bounds and leading-zero behavior match the unbounded method.
    natural_with_limit : Str, U64, U64, U64 -> Try(U64, [TooLong, InvalidBounds, BadDigits, OutOfRange])
    natural_with_limit = |raw, lower, upper, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit { Err(TooLong) }
        else match natural(raw, lower, upper) {
            Ok(value) => Ok(value)
            Err(InvalidBounds) => Err(InvalidBounds)
            Err(BadDigits) => Err(BadDigits)
            Err(OutOfRange) => Err(OutOfRange)
        }
    }

}

accumulate : List(U8), U64, U64, U64, U64 -> Try(U64, [InvalidBounds, BadDigits, OutOfRange])
accumulate = |bytes, index, value, lower, upper| match List.get(bytes, index) {
    Err(_) => if value < lower { Err(OutOfRange) } else { Ok(value) }
    Ok(byte) => {
        digit = (byte - 48).to_u64()
        if digit > upper or value > (upper - digit) / 10 {
            Err(OutOfRange)
        } else {
            accumulate(bytes, index + 1, value * 10 + digit, lower, upper)
        }
    }
}
