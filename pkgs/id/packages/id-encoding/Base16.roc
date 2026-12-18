import Radix

## Base16 (hex), RFC 4648 section 8: lowercase out, either case in.
Base16 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| Radix.encode(bytes, alphabet, 4, 0)

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| Radix.decode(text, value, 4, 0)
}

alphabet : List(U8)
alphabet = Str.to_utf8("0123456789abcdef")

value : U8 -> U64
value = |c| Radix.index_of(alphabet, if c >= 65 and c <= 90 { c + 32 } else { c })

# RFC 4648 section 10 test vectors.
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base16.encode(Str.to_utf8(s))) == ["", "66", "666f", "666f6f", "666f6f62", "666f6f6261", "666f6f626172"]
expect Base16.decode("666F6F626172") == Ok(Str.to_utf8("foobar"))
expect Base16.decode("00ff") == Ok([0, 255])
expect Base16.decode("abc") == Err(BadLength)
expect Base16.decode("0g") == Err(InvalidChar(1))
expect Base16.decode("00==") == Err(BadPadding)
