import Radix

## Base64, RFC 4648 sections 4 and 5: the standard alphabet padded with
## `=`, and the URL-safe alphabet (`-` and `_`) unpadded, as JWTs use it.
## Both decoders accept padding or its absence.
Base64 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| Radix.encode(bytes, standard, 6, 4)

    encode_unpadded : List(U8) -> Str
    encode_unpadded = |bytes| Radix.encode(bytes, standard, 6, 0)

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| Radix.decode(text, standard_value, 6, 4)

    encode_no_pad : List(U8) -> Str
    encode_no_pad = |bytes| Radix.encode(bytes, standard, 6, 0)

    encode_url : List(U8) -> Str
    encode_url = |bytes| Radix.encode(bytes, url, 6, 0)

    encode_url_padded : List(U8) -> Str
    encode_url_padded = |bytes| Radix.encode(bytes, url, 6, 4)

    decode_url : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_url = |text| Radix.decode(text, url_value, 6, 4)

    ## Exact encoded UTF-8 byte length for padded Base64 output.
    encoded_len : U64 -> U64
    encoded_len = |byte_len| {
        if byte_len == 0 { 0 }
        else { ((byte_len - 1) / 3 + 1) * 4 }
    }

    ## Exact encoded UTF-8 byte length for unpadded Base64 output.
    encoded_len_unpadded : U64 -> U64
    encoded_len_unpadded = |byte_len| {
        full = (byte_len / 3) * 4
        rem = match byte_len % 3 {
            0 => 0
            1 => 2
            _ => 3
        }
        full + rem
    }

    ## Encode a UTF-8 string directly as padded standard Base64.
    encode_str : Str -> Str
    encode_str = |text| encode(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as unpadded standard Base64.
    encode_unpadded_str : Str -> Str
    encode_unpadded_str = |text| encode_unpadded(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as unpadded URL-safe Base64.
    encode_url_str : Str -> Str
    encode_url_str = |text| encode_url(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as padded URL-safe Base64.
    encode_url_padded_str : Str -> Str
    encode_url_padded_str = |text| encode_url_padded(Str.to_utf8(text))

    ## Decode standard Base64 into a UTF-8 string, rejecting invalid UTF-8 bytes.
    decode_str : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits, BadUtf8])
    decode_str = |text| match decode(text) {
        Err(InvalidChar(pos)) => Err(InvalidChar(pos))
        Err(BadLength) => Err(BadLength)
        Err(BadPadding) => Err(BadPadding)
        Err(TrailingBits) => Err(TrailingBits)
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(decoded) => Ok(decoded)
            Err(_) => Err(BadUtf8)
        }
    }

    ## Decode URL-safe Base64 into a UTF-8 string, rejecting invalid UTF-8 bytes.
    decode_url_str : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits, BadUtf8])
    decode_url_str = |text| match decode_url(text) {
        Err(InvalidChar(pos)) => Err(InvalidChar(pos))
        Err(BadLength) => Err(BadLength)
        Err(BadPadding) => Err(BadPadding)
        Err(TrailingBits) => Err(TrailingBits)
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(decoded) => Ok(decoded)
            Err(_) => Err(BadUtf8)
        }
    }

    ## Upper bound on decoded byte length for a Base64 string of `encoded_bytes`
    ## ASCII bytes (exact for unpadded inputs and full 4-char blocks).
    decoded_max_len : U64 -> U64
    decoded_max_len = |encoded_bytes| (encoded_bytes / 4) * 3 + (encoded_bytes % 4) * 3 / 4

    ## True when `text` is valid standard Base64 (padded or unpadded).
    is_valid : Str -> Bool
    is_valid = |text| {
        match decode(text) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }

    ## True when `text` is valid URL-safe Base64 (padded or unpadded).
    is_valid_url : Str -> Bool
    is_valid_url = |text| {
        match decode_url(text) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }

    ## Validate and canonicalize standard Base64 (padded or unpadded) to padded standard Base64.
    normalize : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    normalize = |text| match decode(text) {
        Ok(bytes) => Ok(encode(bytes))
        Err(reason) => Err(reason)
    }

    ## Validate and canonicalize URL-safe Base64 (padded or unpadded) to unpadded URL-safe Base64.
    normalize_url : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    normalize_url = |text| match decode_url(text) {
        Ok(bytes) => Ok(encode_url(bytes))
        Err(reason) => Err(reason)
    }

    ## Convert standard Base64 (padded or unpadded) into unpadded URL-safe Base64.
    to_url : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    to_url = |text| match decode(text) {
        Ok(bytes) => Ok(encode_url(bytes))
        Err(reason) => Err(reason)
    }

    ## Convert URL-safe Base64 (padded or unpadded) into padded standard Base64.
    from_url : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    from_url = |text| match decode_url(text) {
        Ok(bytes) => Ok(encode(bytes))
        Err(reason) => Err(reason)
    }

    ## True when `text` ends with a Base64 `=` padding byte.
    has_padding : Str -> Bool
    has_padding = |text| match List.last(Str.to_utf8(text)) {
        Ok(b) => b == 61
        Err(_) => Bool.False
    }

    ## Decode standard Base64 requiring canonical `=` padding (length multiple of 4).
    decode_padded : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_padded = |text| match decode(text) {
        Err(reason) => Err(reason)
        Ok(bytes) => if List.len(Str.to_utf8(text)) % 4 == 0 { Ok(bytes) } else { Err(BadPadding) }
    }

    ## Decode standard Base64 rejecting any `=` padding characters.
    decode_unpadded : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_unpadded = |text| match decode(text) {
        Err(reason) => Err(reason)
        Ok(bytes) => if has_padding(text) { Err(BadPadding) } else { Ok(bytes) }
    }

    ## Decode URL-safe Base64 (RFC 7515 / JWT style) rejecting any `=` padding characters.
    decode_url_unpadded : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_url_unpadded = |text| match decode_url(text) {
        Err(reason) => Err(reason)
        Ok(bytes) => if has_padding(text) { Err(BadPadding) } else { Ok(bytes) }
    }

    ## Validate and canonicalize standard Base64 (padded or unpadded) to unpadded standard Base64.
    normalize_unpadded : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    normalize_unpadded = |text| match decode(text) {
        Ok(bytes) => Ok(encode_unpadded(bytes))
        Err(reason) => Err(reason)
    }
}

standard = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/")

url = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_")

standard_value = |c| {
    if c >= 65 and c <= 90 { (c - 65).to_u64() }
    else if c >= 97 and c <= 122 { (c - 71).to_u64() }
    else if c >= 48 and c <= 57 { (c + 4).to_u64() }
    else if c == 43 { 62 }
    else if c == 47 { 63 }
    else { 64 }
}

url_value = |c| {
    if c >= 65 and c <= 90 { (c - 65).to_u64() }
    else if c >= 97 and c <= 122 { (c - 71).to_u64() }
    else if c >= 48 and c <= 57 { (c + 4).to_u64() }
    else if c == 45 { 62 }
    else if c == 95 { 63 }
    else { 64 }
}

# RFC 4648 section 10 test vectors.
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base64.encode(Str.to_utf8(s))) == ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy"]
expect List.map(["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy"], Base64.decode) == List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Ok(Str.to_utf8(s)))
expect Base64.encode(Str.to_utf8("hello")) == "aGVsbG8="
expect Base64.encode_url([251, 255, 102, 111]) == "-_9mbw"
expect Base64.decode_url("-_9mbw==") == Ok([251, 255, 102, 111])
expect Base64.decode("-_9mbw==") == Err(InvalidChar(0))
expect Base64.decode("Zm9vY") == Err(BadLength)
expect Base64.decode("Zg=") == Err(BadPadding)
expect Base64.decode("Zh==") == Err(TrailingBits)
expect Base64.decode("Zm=v") == Err(InvalidChar(2))
expect Base64.encode_unpadded(Str.to_utf8("hello")) == "aGVsbG8"
expect Base64.decode(Base64.encode_unpadded(Str.to_utf8("hello"))) == Ok(Str.to_utf8("hello"))
expect Base64.decode("+/9mbw==") == Ok([251, 255, 102, 111])
expect Base64.decode_url("+/9mbw==") == Err(InvalidChar(0))

expect Base64.encode_url_padded([251, 255, 102, 111]) == "-_9mbw=="
expect Base64.decode_url(Base64.encode_url_padded([251, 255, 102, 111])) == Ok([251, 255, 102, 111])
expect List.map([0, 1, 2, 3, 4, 5, 6], Base64.encoded_len) == [0, 4, 4, 4, 8, 8, 8]
expect List.map([0, 1, 2, 3, 4, 5, 6], Base64.encoded_len_unpadded) == [0, 2, 3, 4, 6, 7, 8]
expect Base64.is_valid("aGVsbG8=") == Bool.True
expect Base64.is_valid("aGVsbG8") == Bool.True
expect Base64.is_valid("-_9mbw==") == Bool.False
expect Base64.is_valid_url("-_9mbw") == Bool.True
expect Base64.is_valid_url("+/9mbw==") == Bool.False
expect Base64.encode_str("hello") == "aGVsbG8="
expect Base64.encode_unpadded_str("hello") == "aGVsbG8"
expect Base64.encode_url_str("hello?") == "aGVsbG8_"
expect Base64.encode_url_padded_str("hello?") == "aGVsbG8_"
expect Base64.decode_str("aGVsbG8=") == Ok("hello")
expect Base64.decode_str("aGVsbG8") == Ok("hello")
expect Base64.decode_str("-_9mbw==") == Err(InvalidChar(0))
expect Base64.decode_str("/w==") == Err(BadUtf8)
expect Base64.decode_url_str("aGVsbG8_") == Ok("hello?")
expect Base64.decode_url_str("+/9mbw==") == Err(InvalidChar(0))
expect Base64.decode_url_str("_w") == Err(BadUtf8)
expect List.map([0, 2, 3, 4, 6, 7, 8], Base64.decoded_max_len) == [0, 1, 2, 3, 4, 5, 6]
expect Base64.normalize("aGVsbG8") == Ok("aGVsbG8=")
expect Base64.normalize("aGVsbG8=") == Ok("aGVsbG8=")
expect Base64.normalize("-_9mbw==") == Err(InvalidChar(0))
expect Base64.normalize_url("-_9mbw==") == Ok("-_9mbw")
expect Base64.normalize_url("-_9mbw") == Ok("-_9mbw")
expect Base64.normalize_url("+/9mbw==") == Err(InvalidChar(0))
expect Base64.to_url("+/9mbw==") == Ok("-_9mbw")
expect Base64.to_url("aGVsbG8=") == Ok("aGVsbG8")
expect Base64.to_url("Zm9vY") == Err(BadLength)
expect Base64.from_url("-_9mbw") == Ok("+/9mbw==")
expect Base64.from_url("aGVsbG8") == Ok("aGVsbG8=")
expect Base64.from_url("+/9mbw==") == Err(InvalidChar(0))

expect Base64.has_padding("aGVsbG8=") == Bool.True
expect Base64.has_padding("aGVsbG8") == Bool.False
expect Base64.has_padding("") == Bool.False
expect Base64.decode_padded("aGVsbG8=") == Ok(Str.to_utf8("hello"))
expect Base64.decode_padded("Zm9v") == Ok(Str.to_utf8("foo"))
expect Base64.decode_padded("") == Ok([])
expect Base64.decode_padded("aGVsbG8") == Err(BadPadding)
expect Base64.decode_padded("Zm=v") == Err(InvalidChar(2))
expect Base64.decode_unpadded("aGVsbG8") == Ok(Str.to_utf8("hello"))
expect Base64.decode_unpadded("Zm9v") == Ok(Str.to_utf8("foo"))
expect Base64.decode_unpadded("") == Ok([])
expect Base64.decode_unpadded("aGVsbG8=") == Err(BadPadding)
expect Base64.decode_url_unpadded("-_9mbw") == Ok([251, 255, 102, 111])
expect Base64.decode_url_unpadded("-_9mbw==") == Err(BadPadding)
expect Base64.decode_url_unpadded("+/9mbw") == Err(InvalidChar(0))
expect Base64.normalize_unpadded("aGVsbG8=") == Ok("aGVsbG8")
expect Base64.normalize_unpadded("aGVsbG8") == Ok("aGVsbG8")
expect Base64.normalize_unpadded("-_9mbw==") == Err(InvalidChar(0))
expect Base64.encode_no_pad(Str.to_utf8("f")) == "Zg"
expect Base64.encode_no_pad(Str.to_utf8("fo")) == "Zm8"
expect Base64.encode_no_pad(Str.to_utf8("foo")) == "Zm9v"
expect Base64.decode(Base64.encode_no_pad(Str.to_utf8("hello"))) == Ok(Str.to_utf8("hello"))
expect Base64.encode_url_padded([251, 255, 102, 111]) == "-_9mbw=="
expect Base64.decode_url(Base64.encode_url_padded([251, 255, 102, 111])) == Ok([251, 255, 102, 111])
