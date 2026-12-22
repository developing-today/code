## Validate required UTF-8 input and bounded unsigned decimal fields.
Validate := {}.{
    ## Preserve original text. Only ASCII space, tab, CR and LF count as blank.
    required : Str, U64 -> Try(Str, [TooLong, Blank])
    required = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.all(bytes, is_ascii_blank) {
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

    ## True when every byte is ASCII space (32), tab (9), CR (13), or LF (10), including empty text.
    is_blank : Str -> Bool
    is_blank = |raw| List.all(Str.to_utf8(raw), is_ascii_blank)

    ## Validate an optional bounded UTF-8 field, preserving original text when non-blank.
    optional : Str, U64 -> Try([Empty, Present(Str)], [TooLong])
    optional = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.all(bytes, is_ascii_blank) {
                Ok(Empty)
            } else {
                # Do not reuse raw after Str.to_utf8 on wasm32.
                Ok(Present(Str.from_utf8_lossy(bytes)))
            }
        }
    }

    ## Validate a non-empty bounded ASCII token consisting of [A-Za-z0-9._-].
    ascii_token : Str, U64 -> Try(Str, [TooLong, Empty, BadChar])
    ascii_token = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.len(bytes) == 0 {
                Err(Empty)
            } else if List.all(bytes, is_token_byte) {
                # Do not reuse raw after Str.to_utf8 on wasm32.
                Ok(Str.from_utf8_lossy(bytes))
            } else {
                Err(BadChar)
            }
        }
    }

    ## Validate that an unsigned value lies within inclusive [lower, upper] bounds.
    in_bounds : U64, U64, U64 -> Try(U64, [InvalidBounds, OutOfRange])
    in_bounds = |value, lower, upper| {
        if lower > upper {
            Err(InvalidBounds)
        } else if value < lower or value > upper {
            Err(OutOfRange)
        } else {
            Ok(value)
        }
    }

}

is_ascii_blank : U8 -> Bool
is_ascii_blank = |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10

is_token_byte : U8 -> Bool
is_token_byte = |byte|
    (byte >= 48 and byte <= 57)
        or (byte >= 65 and byte <= 90)
        or (byte >= 97 and byte <= 122)
        or byte == 45
        or byte == 46
        or byte == 95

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
expect Validate.is_blank(" \t\r\n")
expect Validate.is_blank(" a ") == Bool.False

expect Validate.optional("", 8) == Ok(Empty)
expect Validate.optional(" \r\n\t", 4) == Ok(Empty)
expect Validate.optional("hello", 4) == Err(TooLong)
expect Validate.optional("é", 1) == Err(TooLong)
expect Validate.optional(" é ", 4) == Ok(Present(" é "))

expect Validate.ascii_token("app_v1.2-rc", 16) == Ok("app_v1.2-rc")
expect Validate.ascii_token("", 8) == Err(Empty)
expect Validate.ascii_token("too-long", 4) == Err(TooLong)
expect Validate.ascii_token("bad space", 16) == Err(BadChar)
expect Validate.ascii_token("é", 4) == Err(BadChar)

expect Validate.in_bounds(5, 1, 10) == Ok(5)
expect Validate.in_bounds(1, 1, 1) == Ok(1)
expect Validate.in_bounds(0, 1, 10) == Err(OutOfRange)
expect Validate.in_bounds(11, 1, 10) == Err(OutOfRange)
expect Validate.in_bounds(5, 10, 1) == Err(InvalidBounds)
