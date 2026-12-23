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
