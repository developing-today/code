import Radix

## Base58 with the Bitcoin alphabet, which drops 0, O, I and l so that no
## two characters look alike. Each leading zero byte is written as `1`.
Base58 := {}.{
    encode : List(U8) -> Str
    encode = |bytes| {
        zeros = leading(bytes, 0, 0)
        places = List.fold(List.drop_first(bytes, zeros), [], |ds, b| times(ds, 256, b.to_u64(), 58))
        chars = List.map(Radix.backwards(places), |d| List.get(alphabet, d) ?? 49)
        Str.from_utf8_lossy(List.concat(List.repeat(49, zeros), chars))
    }

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| {
        chars = Str.to_utf8(text)
        ones = leading(chars, 49, 0)
        match Radix.digits(chars, |c| Radix.index_of(alphabet, c), 58) {
            Err(InvalidChar(offset)) => Err(InvalidChar(offset))
            Ok(found) => {
                places = List.fold(List.drop_first(found, ones), [], |bs, d| times(bs, 58, d, 256))
                Ok(List.concat(List.repeat(0, ones), List.map(Radix.backwards(places), |b| b.to_u8_wrap())))
            }
        }
    }

    ## Return Bool.True when `byte` belongs to the Bitcoin Base58 alphabet.
    is_valid_char : U8 -> Bool
    is_valid_char = |byte| Radix.index_of(alphabet, byte) < 58

    ## Return Bool.True when `text` contains only valid Base58 characters.
    is_valid : Str -> Bool
    is_valid = |text| match Base58.decode(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Count leading `1` characters, which represent leading zero bytes.
    leading_zeros : Str -> U64
    leading_zeros = |text| leading(Str.to_utf8(text), 49, 0)

    ## Encode UTF-8 text directly as Base58.
    encode_str : Str -> Str
    encode_str = |text| Base58.encode(Str.to_utf8(text))
}

alphabet : List(U8)
alphabet = Str.to_utf8("123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz")

leading : List(U8), U8, U64 -> U64
leading = |items, mark, count| match List.get(items, count) {
    Ok(item) => if item == mark { leading(items, mark, count + 1) } else { count }
    Err(_) => count
}

## Multiply a little-endian number in base `base` by `radix` and add `start`.
times : List(U64), U64, U64, U64 -> List(U64)
times = |places, radix, start, base| {
    step = List.fold(places, { out: [], carry: start }, |s, d| {
        total = d * radix + s.carry
        { out: List.append(s.out, total % base), carry: total / base }
    })
    spill(step.out, step.carry, base)
}

spill : List(U64), U64, U64 -> List(U64)
spill = |out, carry, base| if carry == 0 { out } else { spill(List.append(out, carry % base), carry / base, base) }

hex : Str -> List(U8)
hex = |text| match Radix.decode(text, |c| Radix.index_of(Str.to_utf8("0123456789abcdef"), c), 4, 0) {
    Ok(bytes) => bytes
    Err(_) => []
}

# The Bitcoin Core base58 test vectors (src/test/data/base58_encode_decode.json).
vectors : List({ raw : Str, encoded : Str })
vectors = [
    { raw: "", encoded: "" },
    { raw: "61", encoded: "2g" },
    { raw: "626262", encoded: "a3gV" },
    { raw: "636363", encoded: "aPEr" },
    { raw: "73696d706c792061206c6f6e6720737472696e67", encoded: "2cFupjhnEsSn59qHXstmK2ffpLv2" },
    { raw: "00eb15231dfceb60925886b67d065299925915aeb172c06647", encoded: "1NS17iag9jJgTHD1VXjvLCEnZuQ3rJDE9L" },
    { raw: "516b6fcd0f", encoded: "ABnLTmg" },
    { raw: "bf4f89001e670274dd", encoded: "3SEo3LWLoPntC" },
    { raw: "572e4794", encoded: "3EFU7m" },
    { raw: "ecac89cad93923c02321", encoded: "EJDM8drfXA6uyA" },
    { raw: "10c8511e", encoded: "Rt5zm" },
    { raw: "00000000000000000000", encoded: "1111111111" },
]

expect List.all(vectors, |v| Base58.encode(hex(v.raw)) == v.encoded)
expect List.all(vectors, |v| Base58.decode(v.encoded) == Ok(hex(v.raw)))
expect Base58.encode(Str.to_utf8("hello")) == "Cn8eVZg"
expect Base58.encode(Str.to_utf8("hello world")) == "StV1DL6CwTryKyV"
expect Base58.decode("Cn0eVZg") == Err(InvalidChar(2))
expect Base58.decode("1l") == Err(InvalidChar(1))
expect Base58.is_valid_char(49) == Bool.True
expect Base58.is_valid_char(122) == Bool.True
expect Base58.is_valid_char(48) == Bool.False
expect Base58.is_valid_char(79) == Bool.False
expect Base58.is_valid_char(73) == Bool.False
expect Base58.is_valid_char(108) == Bool.False
expect Base58.is_valid("") == Bool.True
expect Base58.is_valid("Cn8eVZg") == Bool.True
expect Base58.is_valid("Cn0eVZg") == Bool.False
expect Base58.is_valid("1l") == Bool.False
expect Base58.leading_zeros("") == 0
expect Base58.leading_zeros("Cn8eVZg") == 0
expect Base58.leading_zeros("111Cn8eVZg") == 3
expect Base58.leading_zeros("11111") == 5
expect Base58.encode_str("hello") == "Cn8eVZg"
