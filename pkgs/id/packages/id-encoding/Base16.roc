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
}

alphabet : List(U8)
alphabet = Str.to_utf8("0123456789abcdef")

upper_alphabet : List(U8)
upper_alphabet = Str.to_utf8("0123456789ABCDEF")

value : U8 -> U64
value = |c| Radix.index_of(alphabet, if c >= 65 and c <= 90 { c + 32 } else { c })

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
