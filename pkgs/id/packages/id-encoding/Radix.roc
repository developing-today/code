## The shared engine for encodings that write a fixed number of bits per
## character (base16 writes 4, base32 5 and base64 6), and the problems a
## decoder can report.
Radix := {}.{
    ## Write `width` bits per character from `alphabet`, then pad with `=`
    ## to a multiple of `block` characters (0 for no padding).
    encode : List(U8), List(U8), U8, U64 -> Str
    encode = |bytes, alphabet, width, block| {
        mask = U64.shl_wrap(1, width) - 1
        start = { acc: 0, bits: 0, out: [] }
        state = List.fold(bytes, start, |s, b| drain({ acc: U64.bitwise_or(U64.shl_wrap(s.acc, 8), b.to_u64()), bits: s.bits + 8, out: s.out }, alphabet, width, mask))
        tail = if state.bits > 0 { List.append(state.out, symbol(alphabet, U64.bitwise_and(U64.shl_wrap(state.acc, width - state.bits), mask))) } else { state.out }
        padded = if block == 0 { tail } else { List.concat(tail, List.repeat(61, (block - List.len(tail) % block) % block)) }
        Str.from_utf8_lossy(padded)
    }

    ## Read `width` bits per character. `value` gives a character's digit, or
    ## 64 or more when the character is not in the alphabet. Trailing `=`
    ## padding is optional, but when present it must fill out the last block
    ## exactly. Unused bits in the last character must be zero, so every byte
    ## string has exactly one encoding. `InvalidChar` holds the byte offset
    ## of the first character outside the alphabet, counting from 0.
    decode : Str, (U8 -> U64), U8, U64 -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
    decode = |text, value, width, block| {
        chars = Str.to_utf8(text)
        data = without_padding(chars)
        pad = List.len(chars) - List.len(data)
        expected = if block == 0 { 0 } else { (block - List.len(data) % block) % block }
        match collect(data, value, U64.shl_wrap(1, width), 0, []) {
            Err(InvalidChar(offset)) => Err(InvalidChar(offset))
            Ok(found) => if pad > 0 and (block == 0 or pad != expected) { Err(BadPadding) } else { gather(found, 0, width, { acc: 0, bits: 0, out: [] }) }
        }
    }

    ## Each character's digit, or the offset of the first character whose
    ## digit is `limit` or more.
    digits : List(U8), (U8 -> U64), U64 -> Try(List(U64), [InvalidChar(U64)])
    digits = |chars, value, limit| collect(chars, value, limit, 0, [])

    ## The position of `c` in `alphabet`, or the alphabet's length if absent.
    index_of : List(U8), U8 -> U64
    index_of = |alphabet, c| find(alphabet, c, 0)

    ## Reverse a list.
    backwards : List(a) -> List(a)
    backwards = |items| List.fold(items, [], |acc, item| List.prepend(acc, item))

    ## Number of trailing `=` padding characters needed to round `unpadded_len`
    ## up to a multiple of `block` (0 when `block == 0`).
    padding_len : U64, U64 -> U64
    padding_len = |unpadded_len, block| {
        if block == 0 { 0 } else { (block - unpadded_len % block) % block }
    }

    ## Exact encoded character length for `byte_count` bytes at `width` bits per
    ## character, padded to a multiple of `block` (0 for no padding).
    encoded_len : U64, U8, U64 -> U64
    encoded_len = |byte_count, width, block| {
        if width == 0 or byte_count == 0 {
            0
        } else {
            w = width.to_u64()
            unpadded = (byte_count * 8 + w - 1) // w
            unpadded + padding_len(unpadded, block)
        }
    }

    ## Return Bool.True when `c` is present in `alphabet`.
    contains : List(U8), U8 -> Bool
    contains = |alphabet, c| index_of(alphabet, c) < List.len(alphabet)

    ## Return Bool.True when `text` decodes cleanly under `(value, width, block)`.
    is_valid : Str, (U8 -> U64), U8, U64 -> Bool
    is_valid = |text, value, width, block| match decode(text, value, width, block) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

symbol : List(U8), U64 -> U8
symbol = |alphabet, digit| List.get(alphabet, digit) ?? 63

drain : { acc : U64, bits : U8, out : List(U8) }, List(U8), U8, U64 -> { acc : U64, bits : U8, out : List(U8) }
drain = |s, alphabet, width, mask| {
    if s.bits >= width {
        rest = s.bits - width
        digit = U64.bitwise_and(U64.shr_zf_wrap(s.acc, rest), mask)
        drain({ acc: U64.bitwise_and(s.acc, U64.shl_wrap(1, rest) - 1), bits: rest, out: List.append(s.out, symbol(alphabet, digit)) }, alphabet, width, mask)
    } else {
        s
    }
}

without_padding : List(U8) -> List(U8)
without_padding = |chars| if List.last(chars) == Ok(61) { without_padding(List.drop_last(chars, 1)) } else { chars }

collect : List(U8), (U8 -> U64), U64, U64, List(U64) -> Try(List(U64), [InvalidChar(U64)])
collect = |chars, value, limit, offset, out| match List.get(chars, offset) {
    Err(_) => Ok(out)
    Ok(c) => {
        digit = value(c)
        if digit >= limit { Err(InvalidChar(offset)) } else { collect(chars, value, limit, offset + 1, List.append(out, digit)) }
    }
}

gather : List(U64), U64, U8, { acc : U64, bits : U8, out : List(U8) } -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
gather = |found, i, width, s| match List.get(found, i) {
    Err(_) => {
        if s.bits >= width {
            Err(BadLength)
        } else if s.acc != 0 {
            Err(TrailingBits)
        } else {
            Ok(s.out)
        }
    }
    Ok(digit) => {
        acc = U64.bitwise_or(U64.shl_wrap(s.acc, width), digit)
        bits = s.bits + width
        if bits >= 8 {
            rest = bits - 8
            byte = U64.shr_zf_wrap(acc, rest).to_u8_wrap()
            gather(found, i + 1, width, { acc: U64.bitwise_and(acc, U64.shl_wrap(1, rest) - 1), bits: rest, out: List.append(s.out, byte) })
        } else {
            gather(found, i + 1, width, { acc, bits, out: s.out })
        }
    }
}

find : List(U8), U8, U64 -> U64
find = |alphabet, c, i| match List.get(alphabet, i) {
    Err(_) => i
    Ok(a) => if a == c { i } else { find(alphabet, c, i + 1) }
}

expect Radix.index_of(Str.to_utf8("abc"), 99) == 2
expect Radix.index_of(Str.to_utf8("abc"), 100) == 3
expect Radix.backwards([1, 2, 3]) == [3, 2, 1]
expect Radix.digits([0, 1, 9], |c| c.to_u64(), 4) == Err(InvalidChar(2))
expect Radix.padding_len(0, 4) == 0
expect Radix.padding_len(2, 4) == 2
expect Radix.padding_len(3, 0) == 0
expect Radix.encoded_len(0, 6, 4) == 0
expect Radix.encoded_len(1, 6, 4) == 4
expect Radix.encoded_len(1, 6, 0) == 2
expect Radix.encoded_len(3, 4, 0) == 6
expect Radix.encoded_len(1, 5, 8) == 8
expect Radix.contains(Str.to_utf8("0123456789abcdef"), 102) == Bool.True
expect Radix.contains(Str.to_utf8("0123456789abcdef"), 122) == Bool.False
expect {
    hex_alpha = Str.to_utf8("0123456789abcdef")
    encoded = Radix.encode([0xde, 0xad], hex_alpha, 4, 0)
    encoded == "dead"
        and Radix.is_valid(encoded, |c| Radix.index_of(hex_alpha, c), 4, 0) == Bool.True
        and Radix.is_valid("dezz", |c| Radix.index_of(hex_alpha, c), 4, 0) == Bool.False
}
