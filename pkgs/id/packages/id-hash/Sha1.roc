import Bytes

## SHA-1 (FIPS 180-4). Broken for collisions since 2017 (SHAttered), so it
## should not protect anything new.
Sha1 := {}.{
    ## Output digest length in bytes (160 bits).
    digest_bytes : U64
    digest_bytes = 20

    ## Compression block size in bytes (512 bits).
    block_bytes : U64
    block_bytes = 64

    hash_bytes : List(U8) -> Str
    hash_bytes = |bytes| {
        h = digest_state(bytes)
        Bytes.hex_be([h.a, h.b, h.c, h.d, h.e])
    }

    ## Convenience helper returning the lowercase hex SHA-1 digest of UTF-8 text.
    hash_str : Str -> Str
    hash_str = |text| hash_bytes(Str.to_utf8(text))

    ## Return the raw 20-byte SHA-1 digest in big-endian word order.
    digest_raw : List(U8) -> List(U8)
    digest_raw = |bytes| {
        h = digest_state(bytes)
        List.join_map([h.a, h.b, h.c, h.d, h.e], word_to_be_bytes)
    }
}

digest_state : List(U8) -> State
digest_state = |bytes| {
    padded = Bytes.pad(bytes, Big)
    start = { a: 1732584193, b: 4023233417, c: 2562383102, d: 271733878, e: 3285377520 }
    blocks(padded, 0, List.len(padded) / 64, start)
}

word_to_be_bytes : U32 -> List(U8)
word_to_be_bytes = |w| [
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 24)),
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 16)),
    U32.to_u8_wrap(U32.shr_zf_wrap(w, 8)),
    U32.to_u8_wrap(w),
]

State : { a : U32, b : U32, c : U32, d : U32, e : U32 }

blocks : List(U8), U64, U64, State -> State
blocks = |padded, index, count, h| {
    if index >= count {
        h
    } else {
        block = List.sublist(padded, { start: 64 * index, len: 64 })
        w = schedule(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| Bytes.word_be(block, i)))
        m = steps(w, 0, h)
        next = {
            a: U32.plus_wrap(h.a, m.a),
            b: U32.plus_wrap(h.b, m.b),
            c: U32.plus_wrap(h.c, m.c),
            d: U32.plus_wrap(h.d, m.d),
            e: U32.plus_wrap(h.e, m.e),
        }
        blocks(padded, index + 1, count, next)
    }
}

## Words 16 to 79: rotl1(w[t-3] xor w[t-8] xor w[t-14] xor w[t-16]).
schedule : List(U32) -> List(U32)
schedule = |w| {
    t = List.len(w)
    if t >= 80 {
        w
    } else {
        x = U32.bitwise_xor(U32.bitwise_xor(at(w, t - 3), at(w, t - 8)), U32.bitwise_xor(at(w, t - 14), at(w, t - 16)))
        schedule(List.append(w, Bytes.rotl(x, 1)))
    }
}

steps : List(U32), U64, State -> State
steps = |w, t, s| {
    if t >= 80 {
        s
    } else {
        parity = U32.bitwise_xor(U32.bitwise_xor(s.b, s.c), s.d)
        f_k = if t < 20 {
            { f: U32.bitwise_or(U32.bitwise_and(s.b, s.c), U32.bitwise_and(Bytes.complement(s.b), s.d)), k: 1518500249 }
        } else if t < 40 {
            { f: parity, k: 1859775393 }
        } else if t < 60 {
            { f: U32.bitwise_or(U32.bitwise_or(U32.bitwise_and(s.b, s.c), U32.bitwise_and(s.b, s.d)), U32.bitwise_and(s.c, s.d)), k: 2400959708 }
        } else {
            { f: parity, k: 3395469782 }
        }
        temp = U32.plus_wrap(U32.plus_wrap(Bytes.rotl(s.a, 5), f_k.f), U32.plus_wrap(U32.plus_wrap(s.e, f_k.k), at(w, t)))
        steps(w, t + 1, { a: temp, b: s.a, c: Bytes.rotl(s.b, 30), d: s.c, e: s.d })
    }
}

at : List(U32), U64 -> U32
at = |list, i| List.get(list, i) ?? 0

## FIPS 180 and RFC 3174 examples.
expect Sha1.hash_bytes([]) == "da39a3ee5e6b4b0d3255bfef95601890afd80709"
expect Sha1.hash_bytes(Str.to_utf8("abc")) == "a9993e364706816aba3e25717850c26c9cd0d89d"
expect Sha1.hash_bytes(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
expect Sha1.hash_bytes(Str.to_utf8("The quick brown fox jumps over the lazy dog")) == "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"

# Unit expectations for digest_bytes, block_bytes, hash_str, and digest_raw.
expect Sha1.digest_bytes == 20 and Sha1.block_bytes == 64
expect Sha1.hash_str("") == "da39a3ee5e6b4b0d3255bfef95601890afd80709"
expect Sha1.hash_str("abc") == "a9993e364706816aba3e25717850c26c9cd0d89d"
expect List.len(Sha1.digest_raw([])) == 20
expect List.take_first(Sha1.digest_raw([]), 4) == [218, 57, 163, 238]
expect List.take_first(Sha1.digest_raw(Str.to_utf8("abc")), 4) == [169, 153, 62, 54]
