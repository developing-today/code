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
    rotl = |x, n| U32.bitwise_or(U32.shl_wrap(x, n), U32.shr_zf_wrap(x, 32 - n))

    rotr : U32, U8 -> U32
    rotr = |x, n| U32.bitwise_or(U32.shr_zf_wrap(x, n), U32.shl_wrap(x, 32 - n))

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

expect Bytes.hex_le([1, 4294967295]) == "01000000ffffffff"
expect Bytes.hex_be([1]) == "00000001"
expect Bytes.hex_upper(3421780262) == "CBF43926"
expect List.len(Bytes.pad([], Big)) == 64
expect List.len(Bytes.pad(List.repeat(0, 56), Big)) == 128
expect Bytes.word_be([1, 2, 3, 4], 0) == 16909060 and Bytes.word_le([1, 2, 3, 4], 0) == 67305985
