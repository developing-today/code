import Radix

## Base32, RFC 4648 sections 6 and 7: the standard alphabet and the
## lexicographically order-preserving extended hex alphabet (`0-9A-V`).
## Padded and unpadded encoders are provided; both decoders accept either
## case and optional `=` padding.
Base32 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| Radix.encode(bytes, alphabet, 5, 8)

    encode_unpadded : List(U8) -> Str
    encode_unpadded = |bytes| Radix.encode(bytes, alphabet, 5, 0)

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| Radix.decode(text, value, 5, 8)

    encode_hex : List(U8) -> Str
    encode_hex = |bytes| Radix.encode(bytes, hex_alphabet, 5, 8)

    encode_hex_unpadded : List(U8) -> Str
    encode_hex_unpadded = |bytes| Radix.encode(bytes, hex_alphabet, 5, 0)

    decode_hex : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_hex = |text| Radix.decode(text, hex_value, 5, 8)

    ## Exact encoded UTF-8 byte length for padded Base32 / Base32hex output.
    encoded_len : U64 -> U64
    encoded_len = |byte_len| {
        if byte_len == 0 { 0 }
        else { ((byte_len - 1) / 5 + 1) * 8 }
    }

    ## Exact encoded UTF-8 byte length for unpadded Base32 / Base32hex output.
    encoded_len_unpadded : U64 -> U64
    encoded_len_unpadded = |byte_len| {
        full = (byte_len / 5) * 8
        rem = match byte_len % 5 {
            0 => 0
            1 => 2
            2 => 4
            3 => 5
            _ => 7
        }
        full + rem
    }

    ## Encode a UTF-8 string directly as padded standard Base32.
    encode_str : Str -> Str
    encode_str = |text| encode(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as unpadded standard Base32.
    encode_unpadded_str : Str -> Str
    encode_unpadded_str = |text| encode_unpadded(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as padded extended-hex Base32.
    encode_hex_str : Str -> Str
    encode_hex_str = |text| encode_hex(Str.to_utf8(text))

    ## Encode a UTF-8 string directly as unpadded extended-hex Base32.
    encode_hex_unpadded_str : Str -> Str
    encode_hex_unpadded_str = |text| encode_hex_unpadded(Str.to_utf8(text))

    ## Decode standard Base32 into a UTF-8 string, rejecting invalid UTF-8 bytes.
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

    ## Decode extended-hex Base32 into a UTF-8 string, rejecting invalid UTF-8 bytes.
    decode_hex_str : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits, BadUtf8])
    decode_hex_str = |text| match decode_hex(text) {
        Err(InvalidChar(pos)) => Err(InvalidChar(pos))
        Err(BadLength) => Err(BadLength)
        Err(BadPadding) => Err(BadPadding)
        Err(TrailingBits) => Err(TrailingBits)
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(decoded) => Ok(decoded)
            Err(_) => Err(BadUtf8)
        }
    }

    ## Upper bound on decoded byte length for a Base32 / Base32hex string of
    ## `encoded_bytes` ASCII bytes (exact for unpadded inputs and full 8-char blocks).
    decoded_max_len : U64 -> U64
    decoded_max_len = |encoded_bytes| (encoded_bytes / 8) * 5 + (encoded_bytes % 8) * 5 / 8

    ## True when `text` is valid standard Base32 (either case, optional padding).
    is_valid : Str -> Bool
    is_valid = |text| {
        match decode(text) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }

    ## True when `text` is valid extended-hex Base32 (either case, optional padding).
    is_valid_hex : Str -> Bool
    is_valid_hex = |text| {
        match decode_hex(text) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }

    ## True when `text` is valid standard Base32 whose decoded bytes are valid UTF-8.
    is_valid_str : Str -> Bool
    is_valid_str = |text| match decode_str(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## True when `text` is valid extended-hex Base32 whose decoded bytes are valid UTF-8.
    is_valid_hex_str : Str -> Bool
    is_valid_hex_str = |text| match decode_hex_str(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Normalize valid standard Base32 (any case, optional padding) to canonical
    ## uppercase padded RFC 4648 Base32.
    canonicalize : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    canonicalize = |text| match decode(text) {
        Ok(bytes) => Ok(encode(bytes))
        Err(err) => Err(err)
    }

    ## Normalize valid extended-hex Base32 (any case, optional padding) to
    ## canonical uppercase padded RFC 4648 Base32hex.
    canonicalize_hex : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    canonicalize_hex = |text| match decode_hex(text) {
        Ok(bytes) => Ok(encode_hex(bytes))
        Err(err) => Err(err)
    }
}

alphabet : List(U8)
alphabet = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")

hex_alphabet : List(U8)
hex_alphabet = Str.to_utf8("0123456789ABCDEFGHIJKLMNOPQRSTUV")

value : U8 -> U64
value = |c| Radix.index_of(alphabet, if c >= 97 and c <= 122 { c - 32 } else { c })

hex_value : U8 -> U64
hex_value = |c| Radix.index_of(hex_alphabet, if c >= 97 and c <= 122 { c - 32 } else { c })

# RFC 4648 section 10 test vectors (Base32).
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base32.encode(Str.to_utf8(s))) == ["", "MY======", "MZXQ====", "MZXW6===", "MZXW6YQ=", "MZXW6YTB", "MZXW6YTBOI======"]
expect List.map(["", "MY======", "MZXQ====", "MZXW6===", "MZXW6YQ=", "MZXW6YTB", "MZXW6YTBOI======"], Base32.decode) == List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Ok(Str.to_utf8(s)))
expect Base32.encode(Str.to_utf8("hello")) == "NBSWY3DP"
expect Base32.encode_unpadded(Str.to_utf8("foo")) == "MZXW6"
expect Base32.decode("nbswy3dp") == Ok(Str.to_utf8("hello"))
expect Base32.decode("MZXW6") == Ok(Str.to_utf8("foo"))
expect Base32.decode("MZX") == Err(BadLength)
expect Base32.decode("MZXW6==") == Err(BadPadding)
expect Base32.decode("MZXW1===") == Err(InvalidChar(4))
expect Base32.decode("MZ======") == Err(TrailingBits)

# RFC 4648 section 10 test vectors (Base32hex).
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base32.encode_hex(Str.to_utf8(s))) == ["", "CO======", "CPNG====", "CPNMU===", "CPNMUOG=", "CPNMUOJ1", "CPNMUOJ1E8======"]
expect List.map(["", "CO======", "CPNG====", "CPNMU===", "CPNMUOG=", "CPNMUOJ1", "CPNMUOJ1E8======"], Base32.decode_hex) == List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Ok(Str.to_utf8(s)))
expect Base32.encode_hex(Str.to_utf8("hello")) == "D1IMOR3F"
expect Base32.encode_hex_unpadded(Str.to_utf8("foo")) == "CPNMU"
expect Base32.decode_hex("d1imor3f") == Ok(Str.to_utf8("hello"))
expect Base32.decode_hex("CPNMU") == Ok(Str.to_utf8("foo"))
expect Base32.decode_hex("CPN") == Err(BadLength)
expect Base32.decode_hex("CPNMU==") == Err(BadPadding)
expect Base32.decode_hex("CPNMW===") == Err(InvalidChar(4))
expect Base32.decode_hex("CP======") == Err(TrailingBits)

expect List.map([0, 1, 2, 3, 4, 5, 6], Base32.encoded_len) == [0, 8, 8, 8, 8, 8, 16]
expect List.map([0, 1, 2, 3, 4, 5, 6], Base32.encoded_len_unpadded) == [0, 2, 4, 5, 7, 8, 10]
expect Base32.is_valid("NBSWY3DP") == Bool.True
expect Base32.is_valid("MZXW6") == Bool.True
expect Base32.is_valid("MZXW1===") == Bool.False
expect Base32.is_valid_hex("D1IMOR3F") == Bool.True
expect Base32.is_valid_hex("CPNMU") == Bool.True
expect Base32.is_valid_hex("CPNMW===") == Bool.False

expect Base32.encode_str("hello") == "NBSWY3DP"
expect Base32.encode_unpadded_str("foo") == "MZXW6"
expect Base32.encode_hex_str("hello") == "D1IMOR3F"
expect Base32.encode_hex_unpadded_str("foo") == "CPNMU"
expect Base32.decode_str("NBSWY3DP") == Ok("hello")
expect Base32.decode_str("MZXW6") == Ok("foo")
expect Base32.decode_str("MZXW1===") == Err(InvalidChar(4))
expect Base32.decode_str("74======") == Err(BadUtf8)
expect Base32.decode_hex_str("D1IMOR3F") == Ok("hello")
expect Base32.decode_hex_str("CPNMU") == Ok("foo")
expect Base32.decode_hex_str("CPNMW===") == Err(InvalidChar(4))
expect Base32.decode_hex_str("VS======") == Err(BadUtf8)
expect List.map([0, 2, 4, 5, 7, 8, 10, 16], Base32.decoded_max_len) == [0, 1, 2, 3, 4, 5, 6, 10]
expect Base32.is_valid_str("NBSWY3DP") == Bool.True
expect Base32.is_valid_str("74======") == Bool.False
expect Base32.is_valid_hex_str("D1IMOR3F") == Bool.True
expect Base32.is_valid_hex_str("VS======") == Bool.False
expect Base32.canonicalize("mzxw6") == Ok("MZXW6===")
expect Base32.canonicalize("MZXW1===") == Err(InvalidChar(4))
expect Base32.canonicalize_hex("cpnmu") == Ok("CPNMU===")
expect Base32.canonicalize_hex("CPNMW===") == Err(InvalidChar(4))
