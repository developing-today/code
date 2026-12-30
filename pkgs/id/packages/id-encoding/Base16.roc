import Radix

## Base16 (hex), RFC 4648 section 8: lowercase or uppercase out, either case in.
Base16 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| Radix.encode(bytes, alphabet, 4, 0)

    encode_upper : List(U8) -> Str
    encode_upper = |bytes| Radix.encode(bytes, upper_alphabet, 4, 0)

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| Radix.decode(text, value, 4, 0)

    ## Exact encoded character length for a byte slice of length `byte_len`.
    encoded_len : U64 -> U64
    encoded_len = |byte_len| byte_len * 2

    ## Exact decoded byte count for an even-length hex string.
    decoded_len : Str -> Try(U64, [BadLength])
    decoded_len = |text| {
        len = List.len(Str.to_utf8(text))
        if len % 2 == 0 { Ok(len / 2) } else { Err(BadLength) }
    }

    ## Return Bool.True when `text` decodes cleanly as Base16.
    is_valid : Str -> Bool
    is_valid = |text| match Base16.decode(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Encode UTF-8 text directly as lowercase Base16.
    encode_str : Str -> Str
    encode_str = |text| Base16.encode(Str.to_utf8(text))

    ## Encode UTF-8 text directly as uppercase Base16.
    encode_str_upper : Str -> Str
    encode_str_upper = |text| Base16.encode_upper(Str.to_utf8(text))

    ## Decode Base16 hex into a UTF-8 string, rejecting invalid UTF-8 bytes.
    decode_str : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits, BadUtf8])
    decode_str = |text| match Base16.decode(text) {
        Err(InvalidChar(pos)) => Err(InvalidChar(pos))
        Err(BadLength) => Err(BadLength)
        Err(BadPadding) => Err(BadPadding)
        Err(TrailingBits) => Err(TrailingBits)
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(decoded) => Ok(decoded)
            Err(_) => Err(BadUtf8)
        }
    }

    ## Validate and canonicalize any mixed-case Base16 string to lowercase hex.
    normalize : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    normalize = |text| match Base16.decode(text) {
        Ok(bytes) => Ok(Base16.encode(bytes))
        Err(reason) => Err(reason)
    }

    ## True when `text` is valid even-length lowercase Base16 (`0-9`, `a-f`).
    is_lowercase : Str -> Bool
    is_lowercase = |text| {
        bytes = Str.to_utf8(text)
        List.len(bytes) % 2 == 0 and List.all(bytes, is_lower_hex_byte)
    }

    ## True when `text` is valid even-length uppercase Base16 (`0-9`, `A-F`).
    is_uppercase : Str -> Bool
    is_uppercase = |text| {
        bytes = Str.to_utf8(text)
        List.len(bytes) % 2 == 0 and List.all(bytes, is_upper_hex_byte)
    }

    ## Validate and canonicalize any mixed-case Base16 string to uppercase hex.
    normalize_upper : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    normalize_upper = |text| match Base16.decode(text) {
        Ok(bytes) => Ok(Base16.encode_upper(bytes))
        Err(reason) => Err(reason)
    }

    ## Decode Base16 hex and verify that the decoded byte length matches `expected_bytes`.
    decode_len_checked : Str, U64 -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_len_checked = |text, expected_bytes| match Base16.decode(text) {
        Ok(bytes) => if List.len(bytes) == expected_bytes { Ok(bytes) } else { Err(BadLength) }
        Err(reason) => Err(reason)
    }

    ## Strip an optional leading `"0x"` or `"0X"` prefix, leaving other strings unchanged.
    strip_prefix : Str -> Str
    strip_prefix = |text| {
        bytes = Str.to_utf8(text)
        b0 = List.get(bytes, 0) ?? 0
        b1 = List.get(bytes, 1) ?? 0
        if b0 == 48 and (b1 == 120 or b1 == 88) {
            Str.from_utf8_lossy(List.drop_first(bytes, 2))
        } else {
            text
        }
    }

    ## Encode bytes as `"0x"`-prefixed lowercase Base16.
    encode_prefixed : List(U8) -> Str
    encode_prefixed = |bytes| Str.concat("0x", Base16.encode(bytes))

    ## Decode Base16 hex, accepting an optional leading `"0x"` or `"0X"` prefix.
    decode_prefixed : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_prefixed = |text| Base16.decode(Base16.strip_prefix(text))

    ## Return Bool.True when both strings are valid Base16 decoding to the same bytes regardless of case.
    eq_ignore_case : Str, Str -> Bool
    eq_ignore_case = |a, b| match (Base16.decode(a), Base16.decode(b)) {
        (Ok(bytes_a), Ok(bytes_b)) => bytes_a == bytes_b
        _ => Bool.False
    }
}

alphabet : List(U8)
alphabet = Str.to_utf8("0123456789abcdef")

upper_alphabet : List(U8)
upper_alphabet = Str.to_utf8("0123456789ABCDEF")

value : U8 -> U64
value = |c| Radix.index_of(alphabet, if c >= 65 and c <= 90 { c + 32 } else { c })

is_lower_hex_byte : U8 -> Bool
is_lower_hex_byte = |c| (c >= 48 and c <= 57) or (c >= 97 and c <= 102)

is_upper_hex_byte : U8 -> Bool
is_upper_hex_byte = |c| (c >= 48 and c <= 57) or (c >= 65 and c <= 70)

# RFC 4648 section 10 test vectors.
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base16.encode(Str.to_utf8(s))) == ["", "66", "666f", "666f6f", "666f6f62", "666f6f6261", "666f6f626172"]
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base16.encode_upper(Str.to_utf8(s))) == ["", "66", "666F", "666F6F", "666F6F62", "666F6F6261", "666F6F626172"]
expect Base16.decode("666F6F626172") == Ok(Str.to_utf8("foobar"))
expect Base16.decode(Base16.encode_upper([0, 15, 16, 171, 255])) == Ok([0, 15, 16, 171, 255])
expect Base16.decode("00ff") == Ok([0, 255])
expect Base16.decode("abc") == Err(BadLength)
expect Base16.decode("0g") == Err(InvalidChar(1))
expect Base16.decode("00==") == Err(BadPadding)
expect Base16.encoded_len(0) == 0
expect Base16.encoded_len(6) == 12
expect Base16.decoded_len("") == Ok(0)
expect Base16.decoded_len("666f6f") == Ok(3)
expect Base16.decoded_len("abc") == Err(BadLength)
expect Base16.is_valid("") == Bool.True
expect Base16.is_valid("00Ff") == Bool.True
expect Base16.is_valid("abc") == Bool.False
expect Base16.is_valid("0g") == Bool.False
expect Base16.is_valid("00==") == Bool.False
expect Base16.encode_str("foobar") == "666f6f626172"
expect Base16.encode_str_upper("foobar") == "666F6F626172"
expect Base16.decode_str("666F6F626172") == Ok("foobar")
expect Base16.decode_str("") == Ok("")
expect Base16.decode_str("ff") == Err(BadUtf8)
expect Base16.decode_str("0g") == Err(InvalidChar(1))
expect Base16.decode_str("abc") == Err(BadLength)
expect Base16.normalize("00FfAb10") == Ok("00ffab10")
expect Base16.normalize("0g") == Err(InvalidChar(1))
expect Base16.is_lowercase("") == Bool.True
expect Base16.is_lowercase("00ffab10") == Bool.True
expect Base16.is_lowercase("00Ff") == Bool.False
expect Base16.is_lowercase("abc") == Bool.False
expect Base16.is_uppercase("") == Bool.True
expect Base16.is_uppercase("00FFAB10") == Bool.True
expect Base16.is_uppercase("00Ff") == Bool.False
expect Base16.is_uppercase("ABC") == Bool.False
expect Base16.normalize_upper("00ffAb10") == Ok("00FFAB10")
expect Base16.normalize_upper("0g") == Err(InvalidChar(1))
expect Base16.decode_len_checked("00ff", 2) == Ok([0, 255])
expect Base16.decode_len_checked("00ff", 3) == Err(BadLength)
expect Base16.decode_len_checked("0g", 1) == Err(InvalidChar(1))
expect Base16.strip_prefix("0xdeadbeef") == "deadbeef"
expect Base16.strip_prefix("0XDEAD") == "DEAD"
expect Base16.strip_prefix("dead") == "dead"
expect Base16.strip_prefix("0") == "0"
expect Base16.encode_prefixed([0, 255]) == "0x00ff"
expect Base16.encode_prefixed([]) == "0x"
expect Base16.decode_prefixed("0x00ff") == Ok([0, 255])
expect Base16.decode_prefixed("0X00FF") == Ok([0, 255])
expect Base16.decode_prefixed("00ff") == Ok([0, 255])
expect Base16.decode_prefixed("0x") == Ok([])
expect Base16.decode_prefixed("0x0g") == Err(InvalidChar(1))
expect Base16.eq_ignore_case("00ffAB", "00FFab") == Bool.True
expect Base16.eq_ignore_case("00ff", "00fe") == Bool.False
expect Base16.eq_ignore_case("0g", "0g") == Bool.False
