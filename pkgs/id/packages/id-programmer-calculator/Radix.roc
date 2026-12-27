## ASCII U32 word input/output for the programmer calculator. This module
## does not evaluate expressions or infer a base from ambient preferences.
Radix := {}.{
    Base := [Binary, Octal, Decimal, Hexadecimal].{}
    Failure := [Empty, WrongPrefix, BadSeparator(U64), InvalidDigit(U64), TooLong, Overflow].{}

    ## ASCII only; optional matching prefixes, and underscores between digits.
    ## Errors with positions are one-based UTF-8 byte offsets.
    parse : Base, Str -> Try(U32, Failure)
    parse = |base, input| {
        if Str.count_utf8_bytes(input) > 96 {
            Err(Failure.TooLong)
        } else {
            bytes = Str.to_utf8(input)
            radix = base_number(base)
            prefix = literal_prefix(bytes)
            if prefix != 0 and prefix != radix { Err(Failure.WrongPrefix) }
            else {
                offset = if prefix == 0 { 0 } else { 2 }
                parse_digits(bytes, radix, offset, 0, Bool.False)
            }
        }
    }

    ## Canonical lowercase, unpadded, ungrouped, and unprefixed representation.
    format : Base, U32 -> Str
    format = |base, word| format_digits(base_number(base), word.to_u64(), "")
}

base_number : Radix.Base -> U64
base_number = |base| match base {
    Radix.Base.Binary => 2
    Radix.Base.Octal => 8
    Radix.Base.Decimal => 10
    Radix.Base.Hexadecimal => 16
}

literal_prefix : List(U8) -> U64
literal_prefix = |input| match (List.get(input, 0), List.get(input, 1)) {
    (Ok(48), Ok(66)) => 2
    (Ok(48), Ok(98)) => 2
    (Ok(48), Ok(79)) => 8
    (Ok(48), Ok(111)) => 8
    (Ok(48), Ok(88)) => 16
    (Ok(48), Ok(120)) => 16
    _ => 0
}

# Invalid ASCII and all non-ASCII bytes map outside every supported production base.
digit_number : U8 -> U64
digit_number = |byte| {
    if byte >= 48 and byte <= 57 { (byte - 48).to_u64() }
    else if byte >= 65 and byte <= 70 { (byte - 65).to_u64() + 10 }
    else if byte >= 97 and byte <= 102 { (byte - 97).to_u64() + 10 }
    else { 16 }
}

valid_digit_at : List(U8), U64, U64 -> Bool
valid_digit_at = |bytes, radix, index| match List.get(bytes, index) {
    Ok(byte) => digit_number(byte) < radix
    Err(_) => Bool.False
}

parse_digits : List(U8), U64, U64, U64, Bool -> Try(U32, Radix.Failure)
parse_digits = |bytes, radix, index, value, seen| match List.get(bytes, index) {
    Err(_) => if seen { Ok(value.to_u32_wrap()) } else { Err(Radix.Failure.Empty) }
    Ok(95) =>
        if seen and valid_digit_at(bytes, radix, index + 1) { parse_digits(bytes, radix, index + 1, value, seen) }
        else { Err(Radix.Failure.BadSeparator(index + 1)) }
    Ok(byte) => {
        digit = digit_number(byte)
        if digit >= radix { Err(Radix.Failure.InvalidDigit(index + 1)) }
        else {
            # Prior state is at most U32 max; times at most 16 plus 15 fits U64.
            next = value * radix + digit
            if next > 4294967295 { Err(Radix.Failure.Overflow) }
            else { parse_digits(bytes, radix, index + 1, next, Bool.True) }
        }
    }
}

alphabet : List(Str)
alphabet = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f"]

format_digits : U64, U64, Str -> Str
format_digits = |radix, value, tail| {
    digit = match List.get(alphabet, value % radix) {
        Err(_) => ""
        Ok(text) => text
    }
    next = Str.concat(digit, tail)
    rest = value / radix
    if rest == 0 { next } else { format_digits(radix, rest, next) }
}

word_is : Try(U32, Radix.Failure), U32 -> Bool
word_is = |result, expected| match result {
    Ok(word) => word == expected
    Err(_) => Bool.False
}

roundtrip : Radix.Base, U32 -> Bool
roundtrip = |base, word| word_is(Radix.parse(base, Radix.format(base, word)), word)

expect word_is(Radix.parse(Radix.Base.Hexadecimal, "0XAb_cd_EF"), 0xABCDEF)
expect word_is(Radix.parse(Radix.Base.Binary, "0B0101_0011"), 83)
expect word_is(Radix.parse(Radix.Base.Octal, "0o377"), 255)
expect word_is(Radix.parse(Radix.Base.Decimal, "4_294_967_295"), 4294967295)
expect word_is(Radix.parse(Radix.Base.Decimal, "000"), 0)
expect Radix.format(Radix.Base.Hexadecimal, 4294967295) == "ffffffff"
expect Radix.format(Radix.Base.Binary, 4294967295) == "11111111111111111111111111111111"
expect Radix.format(Radix.Base.Octal, 4294967295) == "37777777777"
expect Radix.format(Radix.Base.Decimal, 4294967295) == "4294967295"
expect Radix.format(Radix.Base.Decimal, 0) == "0"

expect List.all([0, 1, 10, 11, 255, 2147483648, 4294967295], |word|
    roundtrip(Radix.Base.Binary, word) and roundtrip(Radix.Base.Octal, word) and
    roundtrip(Radix.Base.Decimal, word) and roundtrip(Radix.Base.Hexadecimal, word)
)

expect match Radix.parse(Radix.Base.Hexadecimal, "0x") {
    Err(Radix.Failure.Empty) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, "0x10") {
    Err(Radix.Failure.WrongPrefix) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Octal, "78") {
    Err(Radix.Failure.InvalidDigit(offset)) => offset == 2
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Hexadecimal, "aé") {
    Err(Radix.Failure.InvalidDigit(offset)) => offset == 2
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Hexadecimal, "0x_A") {
    Err(Radix.Failure.BadSeparator(offset)) => offset == 3
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Hexadecimal, "a__b") {
    Err(Radix.Failure.BadSeparator(offset)) => offset == 2
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, "99_") {
    Err(Radix.Failure.BadSeparator(offset)) => offset == 3
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, "-1") {
    Err(Radix.Failure.InvalidDigit(offset)) => offset == 1
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, " 1") {
    Err(Radix.Failure.InvalidDigit(offset)) => offset == 1
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Hexadecimal, "0x1_0000_0000") {
    Err(Radix.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, "4294967296") {
    Err(Radix.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Binary, "100000000000000000000000000000000") {
    Err(Radix.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Octal, "40000000000") {
    Err(Radix.Failure.Overflow) => Bool.True
    _ => Bool.False
}

expect match Radix.parse(Radix.Base.Decimal, Str.join_with(List.repeat("0", 97), "")) {
    Err(Radix.Failure.TooLong) => Bool.True
    _ => Bool.False
}
