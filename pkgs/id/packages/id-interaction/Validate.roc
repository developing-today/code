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

    ## Whether text is empty or consists solely of ASCII space, tab, CR, or LF.
    is_blank : Str -> Bool
    is_blank = |raw| {
        bytes = Str.to_utf8(raw)
        List.all(bytes, |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10)
    }

    ## Require non-blank UTF-8 text whose byte length is within `[min_bytes, max_bytes]`.
    bounded_text : Str, U64, U64 -> Try(Str, [InvalidBounds, TooShort, TooLong, Blank])
    bounded_text = |raw, min_bytes, max_limit| {
        if min_bytes > max_limit {
            Err(InvalidBounds)
        } else {
            len = Str.count_utf8_bytes(raw)
            if len > max_limit {
                Err(TooLong)
            } else {
                bytes = Str.to_utf8(raw)
                if List.all(bytes, |byte| byte == 32 or byte == 9 or byte == 13 or byte == 10) {
                    Err(Blank)
                } else if List.len(bytes) < min_bytes {
                    Err(TooShort)
                } else {
                    # Do not reuse raw after conversion on wasm32.
                    Ok(Str.from_utf8_lossy(bytes))
                }
            }
        }
    }

    ## Validate a non-empty, bounded printable-ASCII token (`0x21..=0x7E`, no whitespace).
    ascii_token : Str, U64 -> Try(Str, [TooLong, Blank, InvalidChar])
    ascii_token = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.len(bytes) == 0 {
                Err(Blank)
            } else if List.any(bytes, |byte| byte < 33 or byte > 126) {
                Err(InvalidChar)
            } else {
                Ok(Str.from_utf8_lossy(bytes))
            }
        }
    }

    ## Accept `raw` only when it exactly matches an entry in `allowed`.
    one_of : Str, List(Str) -> Try(Str, [NotAllowed])
    one_of = |raw, allowed| {
        if List.any(allowed, |option| option == raw) {
            Ok(raw)
        } else {
            Err(NotAllowed)
        }
    }

    ## Whether `raw` is non-empty and consists solely of ASCII digits (`0..9`).
    is_ascii_digits : Str -> Bool
    is_ascii_digits = |raw| {
        bytes = Str.to_utf8(raw)
        List.len(bytes) > 0 and List.all(bytes, |byte| byte >= 48 and byte <= 57)
    }

    ## Whether `raw` is non-empty and consists solely of printable non-whitespace ASCII (`0x21..=0x7E`).
    is_ascii_token : Str -> Bool
    is_ascii_token = |raw| {
        bytes = Str.to_utf8(raw)
        List.len(bytes) > 0 and List.all(bytes, |byte| byte >= 33 and byte <= 126)
    }

    ## Accept any UTF-8 text (including empty or blank) whose byte length is at most `byte_limit`.
    max_bytes : Str, U64 -> Try(Str, [TooLong])
    max_bytes = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            Ok(raw)
        }
    }

    ## Validate a bounded lowercase ASCII slug (`a-z`, `0-9`, `-`) with no leading, trailing, or consecutive hyphens.
    slug : Str, U64 -> Try(Str, [TooLong, Blank, InvalidSlug])
    slug = |raw, byte_limit| {
        if Str.count_utf8_bytes(raw) > byte_limit {
            Err(TooLong)
        } else {
            bytes = Str.to_utf8(raw)
            if List.len(bytes) == 0 {
                Err(Blank)
            } else if is_valid_slug_bytes(bytes, 0, Bool.False) {
                # Do not reuse raw after conversion on wasm32.
                Ok(Str.from_utf8_lossy(bytes))
            } else {
                Err(InvalidSlug)
            }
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

is_valid_slug_bytes : List(U8), U64, Bool -> Bool
is_valid_slug_bytes = |bytes, index, prev_hyphen| match List.get(bytes, index) {
    Err(_) => !prev_hyphen
    Ok(byte) => {
        is_hyphen = byte == 45
        is_alnum = (byte >= 97 and byte <= 122) or (byte >= 48 and byte <= 57)
        if is_hyphen {
            if index == 0 or prev_hyphen {
                Bool.False
            } else {
                is_valid_slug_bytes(bytes, index + 1, Bool.True)
            }
        } else if is_alnum {
            is_valid_slug_bytes(bytes, index + 1, Bool.False)
        } else {
            Bool.False
        }
    }
}

expect Validate.is_blank("")
expect Validate.is_blank(" \t\r\n")
expect !Validate.is_blank(" a ")
expect Validate.bounded_text("hello", 3, 8) == Ok("hello")
expect Validate.bounded_text("hi", 3, 8) == Err(TooShort)
expect Validate.bounded_text("too long text", 3, 8) == Err(TooLong)
expect Validate.bounded_text("    ", 3, 8) == Err(Blank)
expect Validate.bounded_text("hello", 9, 4) == Err(InvalidBounds)
expect Validate.ascii_token("v1.2-rc", 16) == Ok("v1.2-rc")
expect Validate.ascii_token("", 16) == Err(Blank)
expect Validate.ascii_token("has space", 16) == Err(InvalidChar)
expect Validate.ascii_token("toolongtoken", 4) == Err(TooLong)
expect Validate.one_of("dark", ["light", "dark"]) == Ok("dark")
expect Validate.one_of("sepia", ["light", "dark"]) == Err(NotAllowed)

expect Validate.is_ascii_digits("0123456789")
expect !Validate.is_ascii_digits("")
expect !Validate.is_ascii_digits("12a")
expect Validate.is_ascii_token("v1.2-rc")
expect !Validate.is_ascii_token("")
expect !Validate.is_ascii_token("a b")
expect Validate.max_bytes("", 0) == Ok("")
expect Validate.max_bytes("   ", 4) == Ok("   ")
expect Validate.max_bytes("hello", 4) == Err(TooLong)
expect Validate.slug("id-core-01", 32) == Ok("id-core-01")
expect Validate.slug("a", 1) == Ok("a")
expect Validate.slug("", 16) == Err(Blank)
expect Validate.slug("too-long-slug", 4) == Err(TooLong)
expect Validate.slug("-lead", 16) == Err(InvalidSlug)
expect Validate.slug("trail-", 16) == Err(InvalidSlug)
expect Validate.slug("a--b", 16) == Err(InvalidSlug)
expect Validate.slug("Upper", 16) == Err(InvalidSlug)
