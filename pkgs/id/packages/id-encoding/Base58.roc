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

    ## Encode a UTF-8 string directly as Base58.
    encode_str : Str -> Str
    encode_str = |text| encode(Str.to_utf8(text))

    decode : Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text| {
        chars = Str.to_utf8(text)
        ones = leading(chars, 49, 0)
        match Radix.digits(chars, decode_digit, 58) {
            Err(InvalidChar(offset)) => Err(InvalidChar(offset))
            Ok(found) => {
                places = List.fold(List.drop_first(found, ones), [], |bs, d| times(bs, 58, d, 256))
                Ok(List.concat(List.repeat(0, ones), List.map(Radix.backwards(places), |b| b.to_u8_wrap())))
            }
        }
    }

    ## True when every byte of `text` belongs to the Bitcoin Base58 alphabet.
    ## Runs in O(n) without performing big-integer base conversion.
    is_valid : Str -> Bool
    is_valid = |text| List.all(Str.to_utf8(text), |c| decode_digit(c) < 58)

    ## True when a single ASCII byte belongs to the Bitcoin Base58 alphabet.
    is_valid_char : U8 -> Bool
    is_valid_char = |c| decode_digit(c) < 58

    ## Canonical 58-character Bitcoin Base58 alphabet string.
    alphabet_str : Str
    alphabet_str = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

    ## Count leading `'1'` characters (which encode leading zero bytes).
    leading_zeros : Str -> U64
    leading_zeros = |text| leading(Str.to_utf8(text), 49, 0)

    ## Decode Base58 text into a UTF-8 string using lossy replacement for invalid UTF-8 bytes.
    decode_str_lossy : Str -> Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode_str_lossy = |text| match decode(text) {
        Ok(bytes) => Ok(Str.from_utf8_lossy(bytes))
        Err(reason) => Err(reason)
    }
}

## O(1) ASCII range lookup for the Bitcoin Base58 alphabet; returns 58 if invalid.
decode_digit : U8 -> U64
decode_digit = |c| {
    if c >= 49 and c <= 57 {
        (c - 49).to_u64()
    } else if c >= 65 and c <= 72 {
        (c - 56).to_u64()
    } else if c >= 74 and c <= 78 {
        (c - 57).to_u64()
    } else if c >= 80 and c <= 90 {
        (c - 58).to_u64()
    } else if c >= 97 and c <= 107 {
        (c - 64).to_u64()
    } else if c >= 109 and c <= 122 {
        (c - 65).to_u64()
    } else {
        58
    }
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
expect Base58.encode_str("hello") == "Cn8eVZg"
expect Base58.encode_str("") == ""
expect Base58.is_valid("")
expect Base58.is_valid("123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz")
expect !Base58.is_valid("Cn0eVZg")
expect !Base58.is_valid("1O")
expect !Base58.is_valid("1I")
expect !Base58.is_valid("1l")
expect Str.count_utf8_bytes(Base58.alphabet_str) == 58
expect Base58.is_valid_char(49) == Bool.True
expect Base58.is_valid_char(48) == Bool.False
expect Base58.is_valid_char(79) == Bool.False
expect Base58.is_valid_char(73) == Bool.False
expect Base58.is_valid_char(108) == Bool.False
expect Base58.leading_zeros("111abc") == 3
expect Base58.leading_zeros("abc") == 0
expect Base58.decode_str_lossy("Cn8eVZg") == Ok("hello")
expect Base58.decode_str_lossy("Cn0eVZg") == Err(InvalidChar(2))
