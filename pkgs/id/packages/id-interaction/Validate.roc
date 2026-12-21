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

    ## Whether `raw` consists exclusively of ASCII space, tab, CR, or LF bytes.
    is_blank : Str -> Bool
    is_blank = |raw| List.all(Str.to_utf8(raw), |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10)

    ## Validate an optional bounded UTF-8 field, returning `Empty` when blank.
    optional : Str, U64 -> Try([Empty, Present(Str)], [TooLong])
    optional = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.all(bytes, |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10) {
                Ok(Empty)
            } else {
                Ok(Present(Str.from_utf8_lossy(bytes)))
            }
        }
    }

    ## Whether `raw` parses as an ASCII natural integer within inclusive `[lower, upper]`.
    is_valid_natural : Str, U64, U64 -> Bool
    is_valid_natural = |raw, lower, upper| match natural(raw, lower, upper) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Whether `value` falls within inclusive `[lower, upper]` (false when bounds are inverted).
    in_range : U64, U64, U64 -> Bool
    in_range = |value, lower, upper| lower <= upper and value >= lower and value <= upper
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

expect Validate.is_blank("")
expect Validate.is_blank(" \t\r\n ")
expect !Validate.is_blank(" a ")
expect Validate.required("hello", 8) == Ok("hello")
expect Validate.required("   ", 8) == Err(Blank)
expect Validate.required("too-long", 4) == Err(TooLong)
expect Validate.optional("  ", 8) == Ok(Empty)
expect Validate.optional("ok", 8) == Ok(Present("ok"))
expect Validate.optional("12345", 4) == Err(TooLong)
expect Validate.natural("0042", 1, 100) == Ok(42)
expect Validate.natural("101", 1, 100) == Err(OutOfRange)
expect Validate.natural("12a", 1, 100) == Err(BadDigits)
expect Validate.natural("5", 10, 1) == Err(InvalidBounds)
expect Validate.natural_with_limit("12345", 0, 99999, 4) == Err(TooLong)
expect Validate.is_valid_natural("50", 1, 100)
expect !Validate.is_valid_natural("0", 1, 100)
expect Validate.in_range(5, 1, 10)
expect !Validate.in_range(5, 10, 1)
