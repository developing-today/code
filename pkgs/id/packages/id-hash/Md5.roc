import Bytes

## MD5 (RFC 1321). It is broken for security: collisions take seconds.
Md5 := {}.{
    ## Output digest length in bytes (128 bits).
    digest_bytes : U64
    digest_bytes = 16

    ## Compression block size in bytes (512 bits).
    block_bytes : U64
    block_bytes = 64

    hash_bytes : List(U8) -> Str
    hash_bytes = |bytes| {
        state = digest_state(bytes)
        Bytes.hex_le([state.a, state.b, state.c, state.d])
    }

    ## Convenience helper returning the lowercase hex MD5 digest of UTF-8 text.
    hash_str : Str -> Str
    hash_str = |text| hash_bytes(Str.to_utf8(text))

    ## Return the raw 16-byte MD5 digest in little-endian word order.
    digest_raw : List(U8) -> List(U8)
    digest_raw = |bytes| {
        state = digest_state(bytes)
        List.join_map([state.a, state.b, state.c, state.d], word_to_le_bytes)
    }
}

digest_state : List(U8) -> State
digest_state = |bytes| {
    padded = Bytes.pad(bytes, Little)
    blocks(padded, 0, List.len(padded) / 64, { a: 1732584193, b: 4023233417, c: 2562383102, d: 271733878 })
}

word_to_le_bytes : U32 -> List(U8)
word_to_le_bytes = |w| [
    U32.to_u8_wrap(w),
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 8)),
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 16)),
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 24)),
]

State : { a : U32, b : U32, c : U32, d : U32 }

blocks : List(U8), U64, U64, State -> State
blocks = |padded, index, count, state| {
    if index >= count {
        state
    } else {
        block = List.sublist(padded, { start: 64 * index, len: 64 })
        words = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| Bytes.word_le(block, i))
        mixed = steps(words, 0, state)
        next = {
            a: U32.plus_wrap(state.a, mixed.a),
            b: U32.plus_wrap(state.b, mixed.b),
            c: U32.plus_wrap(state.c, mixed.c),
            d: U32.plus_wrap(state.d, mixed.d),
        }
        blocks(padded, index + 1, count, next)
    }
}

steps : List(U32), U64, State -> State
steps = |words, i, s| {
    if i >= 64 {
        s
    } else {
        round = i / 16
        f = if round == 0 {
            U32.bitwise_or(U32.bitwise_and(s.b, s.c), U32.bitwise_and(Bytes.complement(s.b), s.d))
        } else if round == 1 {
            U32.bitwise_or(U32.bitwise_and(s.d, s.b), U32.bitwise_and(Bytes.complement(s.d), s.c))
        } else if round == 2 {
            U32.bitwise_xor(U32.bitwise_xor(s.b, s.c), s.d)
        } else {
            U32.bitwise_xor(s.c, U32.bitwise_or(s.b, Bytes.complement(s.d)))
        }
        g = if round == 0 { i } else if round == 1 { (5 * i + 1) % 16 } else if round == 2 { (3 * i + 5) % 16 } else { (7 * i) % 16 }
        sum = U32.plus_wrap(U32.plus_wrap(f, s.a), U32.plus_wrap(List.get(k, i) ?? 0, List.get(words, g) ?? 0))
        rotated = Bytes.rotl(sum, List.get(shifts, i) ?? 0)
        steps(words, i + 1, { a: s.d, d: s.c, c: s.b, b: U32.plus_wrap(s.b, rotated) })
    }
}

shifts : List(U8)
shifts = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
]

## floor(abs(sin(i + 1)) * 2^32), as RFC 1321 tabulates.
k : List(U32)
k = [
    3614090360, 3905402710, 606105819, 3250441966, 4118548399, 1200080426,
    2821735955, 4249261313, 1770035416, 2336552879, 4294925233, 2304563134,
    1804603682, 4254626195, 2792965006, 1236535329, 4129170786, 3225465664,
    643717713, 3921069994, 3593408605, 38016083, 3634488961, 3889429448,
    568446438, 3275163606, 4107603335, 1163531501, 2850285829, 4243563512,
    1735328473, 2368359562, 4294588738, 2272392833, 1839030562, 4259657740,
    2763975236, 1272893353, 4139469664, 3200236656, 681279174, 3936430074,
    3572445317, 76029189, 3654602809, 3873151461, 530742520, 3299628645,
    4096336452, 1126891415, 2878612391, 4237533241, 1700485571, 2399980690,
    4293915773, 2240044497, 1873313359, 4264355552, 2734768916, 1309151649,
    4149444226, 3174756917, 718787259, 3951481745,
]

## The RFC 1321 test suite.
expect Md5.hash_bytes([]) == "d41d8cd98f00b204e9800998ecf8427e"
expect Md5.hash_bytes(Str.to_utf8("a")) == "0cc175b9c0f1b6a831c399e269772661"
expect Md5.hash_bytes(Str.to_utf8("abc")) == "900150983cd24fb0d6963f7d28e17f72"
expect Md5.hash_bytes(Str.to_utf8("message digest")) == "f96b697d7cb7938d525a2f31aaf161d0"
expect Md5.hash_bytes(Str.to_utf8("abcdefghijklmnopqrstuvwxyz")) == "c3fcd3d76192e4007dfb496cca67e13b"
expect Md5.hash_bytes(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")) == "d174ab98d277d9f5a5611c2c9f419d9f"
expect Md5.hash_bytes(Str.to_utf8("12345678901234567890123456789012345678901234567890123456789012345678901234567890")) == "57edf4a22be3c955ac49da2e2107b67a"

# Unit expectations for digest_bytes, block_bytes, hash_str, and digest_raw.
expect Md5.digest_bytes == 16 and Md5.block_bytes == 64
expect Md5.hash_str("") == "d41d8cd98f00b204e9800998ecf8427e"
expect Md5.hash_str("abc") == "900150983cd24fb0d6963f7d28e17f72"
expect List.len(Md5.digest_raw([])) == 16
expect List.take_first(Md5.digest_raw([]), 4) == [212, 29, 140, 217]
expect List.take_first(Md5.digest_raw(Str.to_utf8("abc")), 4) == [144, 1, 80, 152]
