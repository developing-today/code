## Byte helpers shared by the hashes: message padding, word packing and hex.
Bytes := {}.{
    ## MD5 and SHA padding: 0x80, zeros up to 56 mod 64, then the message
    ## length in bits as eight bytes in the given byte order.
    pad : List(U8), [Big, Little] -> List(U8)
    pad = |bytes, order| {
        len = List.len(bytes)
        zeros = (119 - len % 64) % 64
        bits = len * 8
        shifts = match order {
            Little => [0, 8, 16, 24, 32, 40, 48, 56]
            Big => [56, 48, 40, 32, 24, 16, 8, 0]
        }
        length = List.map(shifts, |s| U64.shr_zf_wrap(bits, s).to_u8_wrap())
        List.concat(List.concat(List.append(bytes, 128), List.repeat(0, zeros)), length)
    }

    ## The 32-bit word at word index `i`, least significant byte first.
    word_le : List(U8), U64 -> U32
    word_le = |bytes, i| pack(byte(bytes, 4 * i + 3), byte(bytes, 4 * i + 2), byte(bytes, 4 * i + 1), byte(bytes, 4 * i))

    ## The 32-bit word at word index `i`, most significant byte first.
    word_be : List(U8), U64 -> U32
    word_be = |bytes, i| pack(byte(bytes, 4 * i), byte(bytes, 4 * i + 1), byte(bytes, 4 * i + 2), byte(bytes, 4 * i + 3))

    rotl : U32, U8 -> U32
    rotl = |x, n| {
        k = n % 32
        if k == 0 { x } else { U32.bitwise_or(U32.shl_wrap(x, k), U32.shr_zf_wrap(x, 32 - k)) }
    }

    rotr : U32, U8 -> U32
    rotr = |x, n| {
        k = n % 32
        if k == 0 { x } else { U32.bitwise_or(U32.shr_zf_wrap(x, k), U32.shl_wrap(x, 32 - k)) }
    }

    complement : U32 -> U32
    complement = |x| U32.bitwise_xor(x, 4294967295)

    ## Lowercase hex of the words, each written least significant byte first.
    hex_le : List(U32) -> Str
    hex_le = |words| hex(words, [0, 8, 16, 24], 87)

    ## Lowercase hex of the words, each written most significant byte first.
    hex_be : List(U32) -> Str
    hex_be = |words| hex(words, [24, 16, 8, 0], 87)

    ## Uppercase hex of one word, most significant byte first, as CRC32
    ## check values are usually printed.
    hex_upper : U32 -> Str
    hex_upper = |word| hex([word], [24, 16, 8, 0], 55)

    ## Lowercase hex encoding of an arbitrary byte slice.
    hex_bytes : List(U8) -> Str
    hex_bytes = |bytes| hex_bytes_with(bytes, 87)

    ## Uppercase hex encoding of an arbitrary byte slice.
    hex_bytes_upper : List(U8) -> Str
    hex_bytes_upper = |bytes| hex_bytes_with(bytes, 55)

    ## Unpack 32-bit words into bytes, least significant byte first.
    words_to_bytes_le : List(U32) -> List(U8)
    words_to_bytes_le = |words| words_to_bytes(words, [0, 8, 16, 24])

    ## Unpack 32-bit words into bytes, most significant byte first.
    words_to_bytes_be : List(U32) -> List(U8)
    words_to_bytes_be = |words| words_to_bytes(words, [24, 16, 8, 0])

    ## Constant-time byte-slice equality for digest and MAC comparisons.
    constant_time_eq : List(U8), List(U8) -> Bool
    constant_time_eq = |left, right| {
        len = List.len(left)
        if len != List.len(right) {
            Bool.False
        } else {
            ct_diff(left, right, 0, len, 0) == 0
        }
    }

    ## Unpack a single 32-bit word into four bytes, least significant byte first.
    word_to_bytes_le : U32 -> List(U8)
    word_to_bytes_le = |word| words_to_bytes([word], [0, 8, 16, 24])

    ## Unpack a single 32-bit word into four bytes, most significant byte first.
    word_to_bytes_be : U32 -> List(U8)
    word_to_bytes_be = |word| words_to_bytes([word], [24, 16, 8, 0])

    ## Bytewise XOR over the shared prefix length of two byte slices.
    xor_bytes : List(U8), List(U8) -> List(U8)
    xor_bytes = |left, right| {
        ll = List.len(left)
        lr = List.len(right)
        len = if ll < lr { ll } else { lr }
        xor_loop(left, right, 0, len, [])
    }

    ## Constant-time check that every byte in a slice is zero.
    is_all_zero : List(U8) -> Bool
    is_all_zero = |bytes| List.fold(bytes, 0.U8, |acc, b| U8.bitwise_or(acc, b)) == 0.U8

    ## Constant-time UTF-8 string comparison for hex digests and tokens.
    constant_time_eq_str : Str, Str -> Bool
    constant_time_eq_str = |left, right| constant_time_eq(Str.to_utf8(left), Str.to_utf8(right))

    ## Decode an even-length ASCII hex string (case-insensitive) into raw bytes.
    from_hex : Str -> Try(List(U8), [InvalidHex])
    from_hex = |text| {
        raw = Str.to_utf8(text)
        len = List.len(raw)
        if len % 2 != 0 {
            Err(InvalidHex)
        } else {
            decode_hex_loop(raw, 0, len, [])
        }
    }

    ## The 64-bit word at word index `i`, least significant byte first.
    word64_le : List(U8), U64 -> U64
    word64_le = |bytes, i| {
        base = 8 * i
        pack64(
            byte64(bytes, base + 7),
            byte64(bytes, base + 6),
            byte64(bytes, base + 5),
            byte64(bytes, base + 4),
            byte64(bytes, base + 3),
            byte64(bytes, base + 2),
            byte64(bytes, base + 1),
            byte64(bytes, base),
        )
    }

    ## The 64-bit word at word index `i`, most significant byte first.
    word64_be : List(U8), U64 -> U64
    word64_be = |bytes, i| {
        base = 8 * i
        pack64(
            byte64(bytes, base),
            byte64(bytes, base + 1),
            byte64(bytes, base + 2),
            byte64(bytes, base + 3),
            byte64(bytes, base + 4),
            byte64(bytes, base + 5),
            byte64(bytes, base + 6),
            byte64(bytes, base + 7),
        )
    }

    ## Unpack a 64-bit word into eight bytes, least significant byte first.
    u64_to_bytes_le : U64 -> List(U8)
    u64_to_bytes_le = |word| List.map([0, 8, 16, 24, 32, 40, 48, 56], |s| U64.shr_zf_wrap(word, s).to_u8_wrap())

    ## Unpack a 64-bit word into eight bytes, most significant byte first.
    u64_to_bytes_be : U64 -> List(U8)
    u64_to_bytes_be = |word| List.map([56, 48, 40, 32, 24, 16, 8, 0], |s| U64.shr_zf_wrap(word, s).to_u8_wrap())

    ## Rotate a 64-bit word left by `n mod 64` bits.
    rotl64 : U64, U8 -> U64
    rotl64 = |x, n| {
        k = n % 64
        if k == 0 { x } else { U64.bitwise_or(U64.shl_wrap(x, k), U64.shr_zf_wrap(x, 64 - k)) }
    }

    ## Rotate a 64-bit word right by `n mod 64` bits.
    rotr64 : U64, U8 -> U64
    rotr64 = |x, n| {
        k = n % 64
        if k == 0 { x } else { U64.bitwise_or(U64.shr_zf_wrap(x, k), U64.shl_wrap(x, 64 - k)) }
    }
}

byte64 : List(U8), U64 -> U64
byte64 = |bytes, i| U8.to_u64(List.get(bytes, i) ?? 0)

pack64 : U64, U64, U64, U64, U64, U64, U64, U64 -> U64
pack64 = |b7, b6, b5, b4, b3, b2, b1, b0| {
    hi = U64.bitwise_or(
        U64.bitwise_or(U64.shl_wrap(b7, 56), U64.shl_wrap(b6, 48)),
        U64.bitwise_or(U64.shl_wrap(b5, 40), U64.shl_wrap(b4, 32)),
    )
    lo = U64.bitwise_or(
        U64.bitwise_or(U64.shl_wrap(b3, 24), U64.shl_wrap(b2, 16)),
        U64.bitwise_or(U64.shl_wrap(b1, 8), b0),
    )
    U64.bitwise_or(hi, lo)
}

byte : List(U8), U64 -> U32
byte = |bytes, i| U8.to_u32(List.get(bytes, i) ?? 0)

pack : U32, U32, U32, U32 -> U32
pack = |b3, b2, b1, b0| U32.bitwise_or(U32.bitwise_or(U32.shl_wrap(b3, 24), U32.shl_wrap(b2, 16)), U32.bitwise_or(U32.shl_wrap(b1, 8), b0))

## `letters` is the ASCII offset for digits above 9: 87 for a, 55 for A.
hex : List(U32), List(U8), U8 -> Str
hex = |words, shifts, letters| Str.from_utf8_lossy(List.fold(words, [], |acc, w| List.fold(shifts, acc, |out, s| {
    b = U32.to_u64(U32.shr_zf_wrap(w, s)).to_u8_wrap()
    List.concat(out, [digit(U8.shr_zf_wrap(b, 4), letters), digit(U8.bitwise_and(b, 15), letters)])
})))

digit : U8, U8 -> U8
digit = |n, letters| if n < 10 { 48 + n } else { letters + n }

hex_bytes_with : List(U8), U8 -> Str
hex_bytes_with = |bytes, letters| Str.from_utf8_lossy(List.fold(bytes, [], |out, b|
    List.concat(out, [digit(U8.shr_zf_wrap(b, 4), letters), digit(U8.bitwise_and(b, 15), letters)])
))

words_to_bytes : List(U32), List(U8) -> List(U8)
words_to_bytes = |words, shifts| List.fold(words, [], |acc, w| List.fold(shifts, acc, |out, s|
    List.append(out, U32.to_u64(U32.shr_zf_wrap(w, s)).to_u8_wrap())
))

ct_diff : List(U8), List(U8), U64, U64, U32 -> U32
ct_diff = |left, right, i, len, acc| {
    if i >= len {
        acc
    } else {
        a = U8.to_u32(List.get(left, i) ?? 0)
        b = U8.to_u32(List.get(right, i) ?? 0)
        ct_diff(left, right, i + 1, len, U32.bitwise_or(acc, U32.bitwise_xor(a, b)))
    }
}

xor_loop : List(U8), List(U8), U64, U64, List(U8) -> List(U8)
xor_loop = |left, right, i, len, acc| {
    if i >= len {
        acc
    } else {
        a = List.get(left, i) ?? 0
        b = List.get(right, i) ?? 0
        xor_loop(left, right, i + 1, len, List.append(acc, U8.bitwise_xor(a, b)))
    }
}

expect Bytes.hex_le([1, 4294967295]) == "01000000ffffffff"
expect Bytes.hex_be([1]) == "00000001"
expect Bytes.hex_upper(3421780262) == "CBF43926"
expect List.len(Bytes.pad([], Big)) == 64
expect List.len(Bytes.pad(List.repeat(0, 56), Big)) == 128
expect Bytes.word_be([1, 2, 3, 4], 0) == 16909060 and Bytes.word_le([1, 2, 3, 4], 0) == 67305985
expect Bytes.hex_bytes([]) == ""
expect Bytes.hex_bytes([0, 15, 16, 255]) == "000f10ff"
expect Bytes.hex_bytes_upper([0, 171, 205, 239]) == "00ABCDEF"
expect Bytes.words_to_bytes_le([16909060]) == [4, 3, 2, 1]
expect Bytes.words_to_bytes_be([16909060]) == [1, 2, 3, 4]
expect Bytes.constant_time_eq([], []) == Bool.True
expect Bytes.constant_time_eq([1, 2, 3], [1, 2, 3]) == Bool.True
expect Bytes.constant_time_eq([1, 2, 3], [1, 2, 4]) == Bool.False
expect Bytes.constant_time_eq([1, 2], [1, 2, 3]) == Bool.False
expect Bytes.rotr(Bytes.rotl(305419896, 13), 13) == 305419896
expect Bytes.word_to_bytes_le(16909060) == [4, 3, 2, 1]
expect Bytes.word_to_bytes_be(16909060) == [1, 2, 3, 4]
expect Bytes.word_le(Bytes.word_to_bytes_le(305419896), 0) == 305419896
expect Bytes.word_be(Bytes.word_to_bytes_be(305419896), 0) == 305419896
expect Bytes.xor_bytes([], []) == []
expect Bytes.xor_bytes([170, 240, 15], [85, 240, 255, 1]) == [255, 0, 240]
expect Bytes.is_all_zero([]) == Bool.True
expect Bytes.is_all_zero([0, 0, 0]) == Bool.True
expect Bytes.is_all_zero([0, 1, 0]) == Bool.False
expect Bytes.constant_time_eq_str("000f10ff", "000f10ff") == Bool.True
expect Bytes.constant_time_eq_str("000f10ff", "000f10fe") == Bool.False
parse_hex_nibble : U8 -> Try(U8, [InvalidHex])
parse_hex_nibble = |b| if b >= 48 and b <= 57 {
    Ok(b - 48)
} else if b >= 97 and b <= 102 {
    Ok(b - 87)
} else if b >= 65 and b <= 70 {
    Ok(b - 55)
} else {
    Err(InvalidHex)
}

decode_hex_loop : List(U8), U64, U64, List(U8) -> Try(List(U8), [InvalidHex])
decode_hex_loop = |raw, i, len, acc| {
    if i >= len {
        Ok(acc)
    } else {
        hi_b = List.get(raw, i) ?? 0
        lo_b = List.get(raw, i + 1) ?? 0
        match (parse_hex_nibble(hi_b), parse_hex_nibble(lo_b)) {
            (Ok(hi), Ok(lo)) => decode_hex_loop(raw, i + 2, len, List.append(acc, hi * 16 + lo))
            _ => Err(InvalidHex)
        }
    }
}

expect Bytes.constant_time_eq_str("abc", "abcd") == Bool.False
expect Bytes.rotl(305419896, 0) == 305419896
expect Bytes.rotr(305419896, 0) == 305419896
expect Bytes.rotl(305419896, 32) == 305419896
expect Bytes.rotr(Bytes.rotl(305419896, 35), 35) == 305419896
expect Bytes.from_hex("") == Ok([])
expect Bytes.from_hex("000f10ff") == Ok([0, 15, 16, 255])
expect Bytes.from_hex("00ABCDEF") == Ok([0, 171, 205, 239])
expect Bytes.from_hex("abc") == Err(InvalidHex)
expect Bytes.from_hex("zz") == Err(InvalidHex)
expect Bytes.u64_to_bytes_be(72623859790382856) == [1, 2, 3, 4, 5, 6, 7, 8]
expect Bytes.u64_to_bytes_le(72623859790382856) == [8, 7, 6, 5, 4, 3, 2, 1]
expect Bytes.word64_be(Bytes.u64_to_bytes_be(72623859790382856), 0) == 72623859790382856
expect Bytes.word64_le(Bytes.u64_to_bytes_le(72623859790382856), 0) == 72623859790382856
expect Bytes.rotl64(72623859790382856, 0) == 72623859790382856
expect Bytes.rotr64(72623859790382856, 64) == 72623859790382856
expect Bytes.rotr64(Bytes.rotl64(72623859790382856, 19), 19) == 72623859790382856
