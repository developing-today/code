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

    ## Encode with the URL-safe alphabet (`-` and `_`) and standard `=` padding.
    encode_url_padded : List(U8) -> Str
    encode_url_padded = |bytes| Radix.encode(bytes, url, 6, 4)

    ## Exact padded Base64 output length for `byte_len` input bytes.
    encoded_len : U64 -> Try(U64, [Overflow])
    encoded_len = |byte_len| {
        groups = byte_len / 3 + (if byte_len % 3 == 0 { 0 } else { 1 })
        if groups > 4611686018427387903 { Err(Overflow) } else { Ok(groups * 4) }
    }

    ## Exact unpadded Base64 output length for `byte_len` input bytes.
    encoded_len_unpadded : U64 -> Try(U64, [Overflow])
    encoded_len_unpadded = |byte_len| {
        full = byte_len / 3
        rem = byte_len % 3
        tail = if rem == 0 { 0 } else { rem + 1 }
        if full > (18446744073709551615 - tail) / 4 { Err(Overflow) }
        else { Ok(full * 4 + tail) }
    }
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
expect Base64.encode_url_padded([251, 255, 102, 111]) == "-_9mbw=="
expect Base64.encode_url_padded([]) == ""
expect Base64.decode_url(Base64.encode_url_padded([251, 255, 102, 111])) == Ok([251, 255, 102, 111])
expect List.map([0, 1, 2, 3, 4, 5, 6], Base64.encoded_len) == [Ok(0), Ok(4), Ok(4), Ok(4), Ok(8), Ok(8), Ok(8)]
expect List.map([0, 1, 2, 3, 4, 5, 6], Base64.encoded_len_unpadded) == [Ok(0), Ok(2), Ok(3), Ok(4), Ok(6), Ok(7), Ok(8)]
expect Base64.encoded_len(18446744073709551615) == Err(Overflow)
expect Base64.encoded_len_unpadded(18446744073709551615) == Err(Overflow)
