# Strictly additive cross-alphabet encoding round-trip and error-boundary tests (Refs #5199).
import encoding.Base16
import encoding.Base32
import encoding.Base58
import encoding.Base64

EncodingBoundary1533z := {}.{}

round_trip_all : List(U8) -> Bool
round_trip_all = |payload| {
    b16 = Base16.decode(Base16.encode(payload)) == Ok(payload)
        and Base16.decode(Base16.encode_upper(payload)) == Ok(payload)
        and Base16.normalize(Base16.encode_upper(payload)) == Ok(Base16.encode(payload))
    b32 = Base32.decode(Base32.encode(payload)) == Ok(payload)
        and Base32.decode(Base32.encode_unpadded(payload)) == Ok(payload)
        and Base32.decode_hex(Base32.encode_hex(payload)) == Ok(payload)
        and Base32.decode_hex(Base32.encode_hex_unpadded(payload)) == Ok(payload)
    b58 = Base58.decode(Base58.encode(payload)) == Ok(payload)
    b64 = Base64.decode(Base64.encode(payload)) == Ok(payload)
        and Base64.decode_url(Base64.encode_url(payload)) == Ok(payload)
    b16 and b32 and b58 and b64
}

expect {
    vectors : List(List(U8))
    vectors = [
        [],
        [0],
        [255],
        [0, 0, 0, 1],
        [1, 2, 3, 4, 5, 6, 7],
        [0, 15, 16, 127, 128, 254, 255],
        List.map_with_index(List.repeat(0.U8, 32), |_, i| U64.to_u8_wrap(i * 7 + 3)),
    ]
    List.all(vectors, round_trip_all)
}

expect {
    # Base16 case detection and UTF-8 string helpers.
    Base16.is_lowercase("") == Bool.True
        and Base16.is_lowercase("0123456789abcdef") == Bool.True
        and Base16.is_lowercase("0123456789abcdeF") == Bool.False
        and Base16.decode_str(Base16.encode_str_upper("roc-id-1533z")) == Ok("roc-id-1533z")
        and Base16.decode_str("c0af") == Err(BadUtf8)
}

expect {
    # Base58 rejects visually ambiguous characters 0, O, I, l.
    List.all(["0", "O", "I", "l"], |bad| Base58.decode(bad) == Err(InvalidChar(0)))
}

expect {
    # Base64 standard and URL-safe alphabets reject each other's distinguishing characters.
    payload = [251.U8, 239, 190, 255]
    std = Base64.encode(payload)
    url = Base64.encode_url(payload)
    std != url
        and Base64.decode(std) == Ok(payload)
        and Base64.decode_url(url) == Ok(payload)
        and Base64.decode(url) != Ok(payload)
        and Base64.decode_url(std) != Ok(payload)
}
