import Radix

## Base32, RFC 4648 section 6: uppercase and padded out; either case and
## optional padding in.
Base32 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| Radix.encode(bytes, alphabet, 5, 8)

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| Radix.decode(text, value, 5, 8)
}

alphabet : List(U8)
alphabet = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")

value : U8 -> U64
value = |c| Radix.index_of(alphabet, if c >= 97 and c <= 122 { c - 32 } else { c })

# RFC 4648 section 10 test vectors.
expect List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Base32.encode(Str.to_utf8(s))) == ["", "MY======", "MZXQ====", "MZXW6===", "MZXW6YQ=", "MZXW6YTB", "MZXW6YTBOI======"]
expect List.map(["", "MY======", "MZXQ====", "MZXW6===", "MZXW6YQ=", "MZXW6YTB", "MZXW6YTBOI======"], Base32.decode) == List.map(["", "f", "fo", "foo", "foob", "fooba", "foobar"], |s| Ok(Str.to_utf8(s)))
expect Base32.encode(Str.to_utf8("hello")) == "NBSWY3DP"
expect Base32.decode("nbswy3dp") == Ok(Str.to_utf8("hello"))
expect Base32.decode("MZXW6") == Ok(Str.to_utf8("foo"))
expect Base32.decode("MZX") == Err(BadLength)
expect Base32.decode("MZXW6==") == Err(BadPadding)
expect Base32.decode("MZXW1===") == Err(InvalidChar(4))
expect Base32.decode("MZ======") == Err(TrailingBits)
