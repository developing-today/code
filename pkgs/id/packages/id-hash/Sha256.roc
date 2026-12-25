import Bytes

## SHA-256 (FIPS 180-4).
Sha256 := {}.{
    ## SHA-256 digest length in bytes.
    digest_len : U64
    digest_len = 32

    ## SHA-256 compression block length in bytes.
    block_len : U64
    block_len = 64

    hash_bytes : List(U8) -> Str
    hash_bytes = |bytes| Bytes.hex_be(hash_words(bytes))

    ## The 64-character lowercase hex SHA-256 digest of a UTF-8 string.
    hash_str : Str -> Str
    hash_str = |text| hash_bytes(Str.to_utf8(text))

    ## The 32-byte raw big-endian SHA-256 digest of a byte list.
    digest_bytes : List(U8) -> List(U8)
    digest_bytes = |bytes| words_to_bytes_be(hash_words(bytes))

    ## The 32-byte raw big-endian SHA-256 digest of a UTF-8 string.
    digest_str : Str -> List(U8)
    digest_str = |text| digest_bytes(Str.to_utf8(text))

    ## RFC 2104 / RFC 4231 HMAC-SHA256 returning the raw 32-byte tag.
    hmac_bytes : List(U8), List(U8) -> List(U8)
    hmac_bytes = |key, message| words_to_bytes_be(hmac_words(key, message))

    ## RFC 2104 / RFC 4231 HMAC-SHA256 returning the 64-char lowercase hex tag.
    hmac_hex : List(U8), List(U8) -> Str
    hmac_hex = |key, message| Bytes.hex_be(hmac_words(key, message))

    ## RFC 2104 / RFC 4231 HMAC-SHA256 of UTF-8 strings returning the 64-char lowercase hex tag.
    hmac_str : Str, Str -> Str
    hmac_str = |key, message| hmac_hex(Str.to_utf8(key), Str.to_utf8(message))

    ## RFC 2104 / RFC 4231 HMAC-SHA256 of UTF-8 strings returning the raw 32-byte tag.
    hmac_str_bytes : Str, Str -> List(U8)
    hmac_str_bytes = |key, message| hmac_bytes(Str.to_utf8(key), Str.to_utf8(message))

    ## Full-length XOR verification of a raw 32-byte HMAC-SHA256 tag.
    verify_hmac_bytes : List(U8), List(U8), List(U8) -> Bool
    verify_hmac_bytes = |key, message, expected| constant_time_eq(hmac_bytes(key, message), expected)

    ## Full-length XOR verification of a 64-char lowercase hex HMAC-SHA256 tag.
    verify_hmac_hex : List(U8), List(U8), Str -> Bool
    verify_hmac_hex = |key, message, expected_hex| constant_time_eq(Str.to_utf8(hmac_hex(key, message)), Str.to_utf8(expected_hex))
}

## The first 32 bits of the fractional parts of the square roots of the
## first eight primes.
initial : List(U32)
initial = [
    1779033703, 3144134277, 1013904242, 2773480762,
    1359893119, 2600822924, 528734635, 1541459225,
]

## The first 32 bits of the fractional parts of the cube roots of the
## first 64 primes.
k : List(U32)
k = [
    1116352408, 1899447441, 3049323471, 3921009573, 961987163, 1508970993,
    2453635748, 2870763221, 3624381080, 310598401, 607225278, 1426881987,
    1925078388, 2162078206, 2614888103, 3248222580, 3835390401, 4022224774,
    264347078, 604807628, 770255983, 1249150122, 1555081692, 1996064986,
    2554220882, 2821834349, 2952996808, 3210313671, 3336571891, 3584528711,
    113926993, 338241895, 666307205, 773529912, 1294757372, 1396182291,
    1695183700, 1986661051, 2177026350, 2456956037, 2730485921, 2820302411,
    3259730800, 3345764771, 3516065817, 3600352804, 4094571909, 275423344,
    430227734, 506948616, 659060556, 883997877, 958139571, 1322822218,
    1537002063, 1747873779, 1955562222, 2024104815, 2227730452, 2361852424,
    2428436474, 2756734187, 3204031479, 3329325298,
]

blocks : List(U8), U64, U64, List(U32) -> List(U32)
blocks = |padded, index, count, h| {
    if index >= count {
        h
    } else {
        block = List.sublist(padded, { start: 64 * index, len: 64 })
        w = schedule(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| Bytes.word_be(block, i)))
        mixed = steps(w, 0, h)
        blocks(padded, index + 1, count, List.map_with_index(h, |x, i| U32.plus_wrap(x, at(mixed, i))))
    }
}

## Words 16 to 63: s1(w[t-2]) + w[t-7] + s0(w[t-15]) + w[t-16].
schedule : List(U32) -> List(U32)
schedule = |w| {
    t = List.len(w)
    if t >= 64 {
        w
    } else {
        a = at(w, t - 15)
        b = at(w, t - 2)
        s0 = U32.bitwise_xor(U32.bitwise_xor(Bytes.rotr(a, 7), Bytes.rotr(a, 18)), U32.shr_zf_wrap(a, 3))
        s1 = U32.bitwise_xor(U32.bitwise_xor(Bytes.rotr(b, 17), Bytes.rotr(b, 19)), U32.shr_zf_wrap(b, 10))
        schedule(List.append(w, U32.plus_wrap(U32.plus_wrap(s1, at(w, t - 7)), U32.plus_wrap(s0, at(w, t - 16)))))
    }
}

## The working variables a to h, kept as a list of eight words.
steps : List(U32), U64, List(U32) -> List(U32)
steps = |w, t, v| {
    if t >= 64 {
        v
    } else {
        a = at(v, 0)
        b = at(v, 1)
        c = at(v, 2)
        d = at(v, 3)
        e = at(v, 4)
        f = at(v, 5)
        g = at(v, 6)
        h = at(v, 7)
        big_s1 = U32.bitwise_xor(U32.bitwise_xor(Bytes.rotr(e, 6), Bytes.rotr(e, 11)), Bytes.rotr(e, 25))
        ch = U32.bitwise_xor(U32.bitwise_and(e, f), U32.bitwise_and(Bytes.complement(e), g))
        t1 = U32.plus_wrap(U32.plus_wrap(U32.plus_wrap(h, big_s1), U32.plus_wrap(ch, at(k, t))), at(w, t))
        big_s0 = U32.bitwise_xor(U32.bitwise_xor(Bytes.rotr(a, 2), Bytes.rotr(a, 13)), Bytes.rotr(a, 22))
        maj = U32.bitwise_xor(U32.bitwise_xor(U32.bitwise_and(a, b), U32.bitwise_and(a, c)), U32.bitwise_and(b, c))
        t2 = U32.plus_wrap(big_s0, maj)
        steps(w, t + 1, [U32.plus_wrap(t1, t2), a, b, c, U32.plus_wrap(d, t1), e, f, g])
    }
}

at : List(U32), U64 -> U32
at = |list, i| List.get(list, i) ?? 0

hash_words : List(U8) -> List(U32)
hash_words = |bytes| {
    padded = Bytes.pad(bytes, Big)
    blocks(padded, 0, List.len(padded) / 64, initial)
}

words_to_bytes_be : List(U32) -> List(U8)
words_to_bytes_be = |words| List.fold(words, [], |acc, w| List.fold([24, 16, 8, 0], acc, |out, shift|
    List.append(out, U32.to_u64(U32.shr_zf_wrap(w, shift)).to_u8_wrap())
))

hmac_key_block : List(U8) -> List(U8)
hmac_key_block = |key| {
    normalized = if List.len(key) > 64 { words_to_bytes_be(hash_words(key)) } else { key }
    pad_len = 64 - List.len(normalized)
    if pad_len == 0 { normalized } else { List.concat(normalized, List.repeat(0, pad_len)) }
}

xor_block : List(U8), U32 -> List(U8)
xor_block = |block, mask| List.map(block, |b| U32.to_u64(U32.bitwise_xor(U8.to_u32(b), mask)).to_u8_wrap())

hmac_words : List(U8), List(U8) -> List(U32)
hmac_words = |key, message| {
    k0 = hmac_key_block(key)
    ipad = xor_block(k0, 54)
    opad = xor_block(k0, 92)
    inner = words_to_bytes_be(hash_words(List.concat(ipad, message)))
    hash_words(List.concat(opad, inner))
}

constant_time_eq : List(U8), List(U8) -> Bool
constant_time_eq = |left, right| {
    if List.len(left) != List.len(right) {
        Bool.False
    } else {
        xors = List.map_with_index(left, |a, i| U32.bitwise_xor(U8.to_u32(a), U8.to_u32(List.get(right, i) ?? 0)))
        List.fold(xors, 0, |acc, x| U32.bitwise_or(acc, x)) == 0
    }
}

## FIPS 180 examples.
expect Sha256.hash_bytes([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect Sha256.hash_bytes(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect Sha256.hash_bytes(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
expect Sha256.hash_bytes(List.repeat(97, 1000)) == "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
expect Sha256.digest_len == 32 and Sha256.block_len == 64
expect Sha256.hash_str("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect List.len(Sha256.digest_str("abc")) == 32
expect List.take_first(Sha256.digest_str("abc"), 4) == [186, 120, 22, 191]
expect List.last(Sha256.digest_str("abc")) == Ok(173)
# RFC 4231 HMAC-SHA256 test cases 1, 2, and 6 (key > 64 bytes).
expect Sha256.hmac_hex(List.repeat(11, 20), Str.to_utf8("Hi There")) == "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
expect Sha256.hmac_hex(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?")) == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
expect Sha256.hmac_hex(List.repeat(170, 131), Str.to_utf8("Test Using Larger Than Block-Size Key - Hash Key First")) == "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
expect List.len(Sha256.hmac_bytes(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"))) == 32
expect Sha256.hmac_str("Jefe", "what do ya want for nothing?") == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
expect List.len(Sha256.hmac_str_bytes("Jefe", "what do ya want for nothing?")) == 32
expect Sha256.verify_hmac_hex(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
expect !Sha256.verify_hmac_hex(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3844")
expect !Sha256.verify_hmac_hex(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"), "")
expect Sha256.verify_hmac_bytes(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"), Sha256.hmac_str_bytes("Jefe", "what do ya want for nothing?"))
expect !Sha256.verify_hmac_bytes(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?"), [])
