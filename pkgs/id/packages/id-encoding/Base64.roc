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

    encode_url : List(U8) -> Str
    encode_url = |bytes| Radix.encode(bytes, url, 6, 0)

    decode_url : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_url = |text| Radix.decode(text, url_value, 6, 4)
}

standard : List(U8)
standard = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/")

url : List(U8)
url = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_")

standard_value : U8 -> U64
standard_value = |c| {
    if c >= 65 and c <= 90 { (c - 65).to_u64() }
    else if c >= 97 and c <= 122 { (c - 71).to_u64() }
    else if c >= 48 and c <= 57 { (c + 4).to_u64() }
    else if c == 43 { 62 }
    else if c == 47 { 63 }
    else { 64 }
}

url_value : U8 -> U64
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
