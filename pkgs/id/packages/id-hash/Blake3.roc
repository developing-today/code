## BLAKE3 with its default 32-byte output, read byte by byte through a
## function so that a large fixture never has to exist as one list.
Blake3 := {}.{
    ## The 64-character lowercase hex digest of `len` bytes.
    hash : U64, (U64 -> U8) -> Str
    hash = |len, byte_at| hex(root_words(len, byte_at))

    ## Default BLAKE3 digest length in bytes.
    digest_len : U64
    digest_len = 32

    hash_bytes : List(U8) -> Str
    hash_bytes = |bytes| hash(List.len(bytes), |i| List.get(bytes, i) ?? 0)

    ## The 64-character lowercase hex digest of a UTF-8 string.
    hash_str : Str -> Str
    hash_str = |text| hash_bytes(Str.to_utf8(text))

    ## The 32-byte raw BLAKE3 digest of `len` bytes read via `byte_at`.
    digest : U64, (U64 -> U8) -> List(U8)
    digest = |len, byte_at| words_to_bytes_le(root_words(len, byte_at))

    ## The 32-byte raw BLAKE3 digest of a byte list.
    digest_bytes : List(U8) -> List(U8)
    digest_bytes = |bytes| digest(List.len(bytes), |i| List.get(bytes, i) ?? 0)

    ## The 32-byte raw BLAKE3 digest of a UTF-8 string.
    digest_str : Str -> List(U8)
    digest_str = |text| digest_bytes(Str.to_utf8(text))

    ## BLAKE3 compression block length in bytes.
    block_len : U64
    block_len = 64

    ## BLAKE3 Merkle tree chunk length in bytes.
    chunk_len : U64
    chunk_len = 1024

    ## Number of 1024-byte Merkle chunks required to hash `len` bytes (at least 1).
    chunks_for_len : U64 -> U64
    chunks_for_len = |len| chunk_count(len)

    ## The 64-character lowercase hex digest of segmented byte chunks.
    hash_chunks : List(List(U8)) -> Str
    hash_chunks = |chunks| hash_bytes(List.fold(chunks, [], |acc, chunk| List.concat(acc, chunk)))

    ## Full-length XOR verification of a 64-char lowercase hex BLAKE3 digest.
    verify_hex : List(U8), Str -> Bool
    verify_hex = |bytes, expected_hex| constant_time_eq(Str.to_utf8(hash_bytes(bytes)), Str.to_utf8(expected_hex))

    ## Full-length XOR verification of a UTF-8 string against an expected hex BLAKE3 digest.
    verify_str_hex : Str, Str -> Bool
    verify_str_hex = |text, expected_hex| verify_hex(Str.to_utf8(text), expected_hex)
}

chunk_start : U32
chunk_start = 1

chunk_end : U32
chunk_end = 2

parent_flag : U32
parent_flag = 4

root_flag : U32
root_flag = 8

iv : List(U32)
iv = [1779033703, 3144134277, 1013904242, 2773480762, 1359893119, 2600822924, 528734635, 1541459225]

word_offsets : List(U64)
word_offsets = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]

chunk_count : U64 -> U64
chunk_count = |len| if len == 0 { 1 } else { (len + 1023) / 1024 }

## The root chaining value: one chunk is its own root; otherwise chunks
## merge pairwise as they arrive and the last merge carries the root flag.
root_words : U64, (U64 -> U8) -> List(U32)
root_words = |len, byte_at| {
    count = chunk_count(len)
    if count == 1 {
        chunk_cv(byte_at, len, 0, root_flag)
    } else {
        stack = build_stack(byte_at, len, 0, count - 1, [])
        fold_stack(stack, chunk_cv(byte_at, len, count - 1, 0))
    }
}

build_stack : (U64 -> U8), U64, U64, U64, List(List(U32)) -> List(List(U32))
build_stack = |byte_at, len, index, count, stack| {
    if index >= count {
        stack
    } else {
        cv = chunk_cv(byte_at, len, index, 0)
        build_stack(byte_at, len, index + 1, count, merge(stack, cv, index + 1))
    }
}

## A completed subtree merges with its left neighbour once for every
## trailing zero bit in the number of chunks seen so far.
merge : List(List(U32)), List(U32), U64 -> List(List(U32))
merge = |stack, cv, total| {
    if total % 2 == 0 {
        match List.last(stack) {
            Ok(left) => merge(List.drop_last(stack, 1), parent(left, cv, 0), total / 2)
            Err(_) => List.append(stack, cv)
        }
    } else {
        List.append(stack, cv)
    }
}

fold_stack : List(List(U32)), List(U32) -> List(U32)
fold_stack = |stack, cv| match List.last(stack) {
    Ok(left) => {
        rest = List.drop_last(stack, 1)
        if List.is_empty(rest) {
            parent(left, cv, root_flag)
        } else {
            fold_stack(rest, parent(left, cv, 0))
        }
    }
    Err(_) => cv
}

parent : List(U32), List(U32), U32 -> List(U32)
parent = |left, right, root| compress(iv, List.concat(left, right), 0, 64, U32.bitwise_or(parent_flag, root))

chunk_cv : (U64 -> U8), U64, U64, U32 -> List(U32)
chunk_cv = |byte_at, len, index, root| {
    start = index * 1024
    stop = if start + 1024 < len { start + 1024 } else { len }
    size = stop - start
    blocks = if size == 0 { 1 } else { (size + 63) / 64 }
    chunk_blocks({ byte_at, start, stop, index, blocks, root }, 0, iv)
}

Chunk : { byte_at : U64 -> U8, start : U64, stop : U64, index : U64, blocks : U64, root : U32 }

chunk_blocks : Chunk, U64, List(U32) -> List(U32)
chunk_blocks = |chunk, number, cv| {
    offset = chunk.start + number * 64
    end = if offset + 64 < chunk.stop { offset + 64 } else { chunk.stop }
    last = number + 1 == chunk.blocks
    first_flag = if number == 0 { chunk_start } else { 0 }
    last_flag = if last { U32.bitwise_or(chunk_end, chunk.root) } else { 0 }
    words = List.map(word_offsets, |w| block_word(chunk.byte_at, offset + 4 * w, end))
    next = compress(cv, words, chunk.index, (end - offset).to_u32_wrap(), U32.bitwise_or(first_flag, last_flag))
    if last { next } else { chunk_blocks(chunk, number + 1, next) }
}

## A little-endian word; bytes at or past `end` are zero padding.
block_word : (U64 -> U8), U64, U64 -> U32
block_word = |byte_at, pos, end| {
    b0 = byte_or_zero(byte_at, pos, end)
    b1 = U32.shl_wrap(byte_or_zero(byte_at, pos + 1, end), 8)
    b2 = U32.shl_wrap(byte_or_zero(byte_at, pos + 2, end), 16)
    b3 = U32.shl_wrap(byte_or_zero(byte_at, pos + 3, end), 24)
    U32.bitwise_or(U32.bitwise_or(b0, b1), U32.bitwise_or(b2, b3))
}

byte_or_zero : (U64 -> U8), U64, U64 -> U32
byte_or_zero = |byte_at, pos, end| if pos < end { U8.to_u32(byte_at(pos)) } else { 0 }

at : List(U32), U64 -> U32
at = |list, index| List.get(list, index) ?? 0

add3 : U32, U32, U32 -> U32
add3 = |a, b, m| U32.plus_wrap(U32.plus_wrap(a, b), m)

## Rotate `x xor y` right by `n` bits.
rotr : U32, U32, U8 -> U32
rotr = |x, y, n| {
    z = U32.bitwise_xor(x, y)
    U32.bitwise_or(U32.shr_zf_wrap(z, n), U32.shl_wrap(z, 32 - n))
}

hex : List(U32) -> Str
hex = |words| Str.from_utf8_lossy(List.fold(words, [], |acc, w| List.concat(acc, word_hex(w))))

word_hex : U32 -> List(U8)
word_hex = |w| List.fold([0, 8, 16, 24], [], |acc, shift| {
    byte = U32.to_u64(U32.shr_zf_wrap(w, shift)).to_u8_wrap()
    List.concat(acc, [nibble(U8.shr_zf_wrap(byte, 4)), nibble(U8.bitwise_and(byte, 15))])
})

nibble : U8 -> U8
nibble = |n| if n < 10 { 48 + n } else { 87 + n }

words_to_bytes_le : List(U32) -> List(U8)
words_to_bytes_le = |words| List.fold(words, [], |acc, w| List.fold([0, 8, 16, 24], acc, |out, shift|
    List.append(out, U32.to_u64(U32.shr_zf_wrap(w, shift)).to_u8_wrap())
))

constant_time_eq : List(U8), List(U8) -> Bool
constant_time_eq = |left, right| {
    if List.len(left) != List.len(right) {
        Bool.False
    } else {
        xors = List.map_with_index(left, |a, i| U32.bitwise_xor(U8.to_u32(a), U8.to_u32(List.get(right, i) ?? 0)))
        List.fold(xors, 0, |acc, x| U32.bitwise_or(acc, x)) == 0
    }
}

## The compression function, unrolled by a generator into seven rounds of
## eight quarter-rounds with the message schedule applied at each round.
## It returns the eight-word chaining value.
compress : List(U32), List(U32), U64, U32, U32 -> List(U32)
compress = |cv, m, counter, block_len, flags| {
    v0 = at(cv, 0)
    v1 = at(cv, 1)
    v2 = at(cv, 2)
    v3 = at(cv, 3)
    v4 = at(cv, 4)
    v5 = at(cv, 5)
    v6 = at(cv, 6)
    v7 = at(cv, 7)
    v8 = at(iv, 0)
    v9 = at(iv, 1)
    v10 = at(iv, 2)
    v11 = at(iv, 3)
    v12 = counter.to_u32_wrap()
    v13 = U64.shr_zf_wrap(counter, 32).to_u32_wrap()
    v14 = block_len
    v15 = flags
    m0 = at(m, 0)
    m1 = at(m, 1)
    m2 = at(m, 2)
    m3 = at(m, 3)
    m4 = at(m, 4)
    m5 = at(m, 5)
    m6 = at(m, 6)
    m7 = at(m, 7)
    m8 = at(m, 8)
    m9 = at(m, 9)
    m10 = at(m, 10)
    m11 = at(m, 11)
    m12 = at(m, 12)
    m13 = at(m, 13)
    m14 = at(m, 14)
    m15 = at(m, 15)
    # Round 1
    v0_1 = add3(v0, v4, m0)
    v12_1 = rotr(v12, v0_1, 16)
    v8_1 = U32.plus_wrap(v8, v12_1)
    v4_1 = rotr(v4, v8_1, 12)
    v0_2 = add3(v0_1, v4_1, m1)
    v12_2 = rotr(v12_1, v0_2, 8)
    v8_2 = U32.plus_wrap(v8_1, v12_2)
    v4_2 = rotr(v4_1, v8_2, 7)
    v1_1 = add3(v1, v5, m2)
    v13_1 = rotr(v13, v1_1, 16)
    v9_1 = U32.plus_wrap(v9, v13_1)
    v5_1 = rotr(v5, v9_1, 12)
    v1_2 = add3(v1_1, v5_1, m3)
    v13_2 = rotr(v13_1, v1_2, 8)
    v9_2 = U32.plus_wrap(v9_1, v13_2)
    v5_2 = rotr(v5_1, v9_2, 7)
    v2_1 = add3(v2, v6, m4)
    v14_1 = rotr(v14, v2_1, 16)
    v10_1 = U32.plus_wrap(v10, v14_1)
    v6_1 = rotr(v6, v10_1, 12)
    v2_2 = add3(v2_1, v6_1, m5)
    v14_2 = rotr(v14_1, v2_2, 8)
    v10_2 = U32.plus_wrap(v10_1, v14_2)
    v6_2 = rotr(v6_1, v10_2, 7)
    v3_1 = add3(v3, v7, m6)
    v15_1 = rotr(v15, v3_1, 16)
    v11_1 = U32.plus_wrap(v11, v15_1)
    v7_1 = rotr(v7, v11_1, 12)
    v3_2 = add3(v3_1, v7_1, m7)
    v15_2 = rotr(v15_1, v3_2, 8)
    v11_2 = U32.plus_wrap(v11_1, v15_2)
    v7_2 = rotr(v7_1, v11_2, 7)
    v0_3 = add3(v0_2, v5_2, m8)
    v15_3 = rotr(v15_2, v0_3, 16)
    v10_3 = U32.plus_wrap(v10_2, v15_3)
    v5_3 = rotr(v5_2, v10_3, 12)
    v0_4 = add3(v0_3, v5_3, m9)
    v15_4 = rotr(v15_3, v0_4, 8)
    v10_4 = U32.plus_wrap(v10_3, v15_4)
    v5_4 = rotr(v5_3, v10_4, 7)
    v1_3 = add3(v1_2, v6_2, m10)
    v12_3 = rotr(v12_2, v1_3, 16)
    v11_3 = U32.plus_wrap(v11_2, v12_3)
    v6_3 = rotr(v6_2, v11_3, 12)
    v1_4 = add3(v1_3, v6_3, m11)
    v12_4 = rotr(v12_3, v1_4, 8)
    v11_4 = U32.plus_wrap(v11_3, v12_4)
    v6_4 = rotr(v6_3, v11_4, 7)
    v2_3 = add3(v2_2, v7_2, m12)
    v13_3 = rotr(v13_2, v2_3, 16)
    v8_3 = U32.plus_wrap(v8_2, v13_3)
    v7_3 = rotr(v7_2, v8_3, 12)
    v2_4 = add3(v2_3, v7_3, m13)
    v13_4 = rotr(v13_3, v2_4, 8)
    v8_4 = U32.plus_wrap(v8_3, v13_4)
    v7_4 = rotr(v7_3, v8_4, 7)
    v3_3 = add3(v3_2, v4_2, m14)
    v14_3 = rotr(v14_2, v3_3, 16)
    v9_3 = U32.plus_wrap(v9_2, v14_3)
    v4_3 = rotr(v4_2, v9_3, 12)
    v3_4 = add3(v3_3, v4_3, m15)
    v14_4 = rotr(v14_3, v3_4, 8)
    v9_4 = U32.plus_wrap(v9_3, v14_4)
    v4_4 = rotr(v4_3, v9_4, 7)
    # Round 2
    v0_5 = add3(v0_4, v4_4, m2)
    v12_5 = rotr(v12_4, v0_5, 16)
    v8_5 = U32.plus_wrap(v8_4, v12_5)
    v4_5 = rotr(v4_4, v8_5, 12)
    v0_6 = add3(v0_5, v4_5, m6)
    v12_6 = rotr(v12_5, v0_6, 8)
    v8_6 = U32.plus_wrap(v8_5, v12_6)
    v4_6 = rotr(v4_5, v8_6, 7)
    v1_5 = add3(v1_4, v5_4, m3)
    v13_5 = rotr(v13_4, v1_5, 16)
    v9_5 = U32.plus_wrap(v9_4, v13_5)
    v5_5 = rotr(v5_4, v9_5, 12)
    v1_6 = add3(v1_5, v5_5, m10)
    v13_6 = rotr(v13_5, v1_6, 8)
    v9_6 = U32.plus_wrap(v9_5, v13_6)
    v5_6 = rotr(v5_5, v9_6, 7)
    v2_5 = add3(v2_4, v6_4, m7)
    v14_5 = rotr(v14_4, v2_5, 16)
    v10_5 = U32.plus_wrap(v10_4, v14_5)
    v6_5 = rotr(v6_4, v10_5, 12)
    v2_6 = add3(v2_5, v6_5, m0)
    v14_6 = rotr(v14_5, v2_6, 8)
    v10_6 = U32.plus_wrap(v10_5, v14_6)
    v6_6 = rotr(v6_5, v10_6, 7)
    v3_5 = add3(v3_4, v7_4, m4)
    v15_5 = rotr(v15_4, v3_5, 16)
    v11_5 = U32.plus_wrap(v11_4, v15_5)
    v7_5 = rotr(v7_4, v11_5, 12)
    v3_6 = add3(v3_5, v7_5, m13)
    v15_6 = rotr(v15_5, v3_6, 8)
    v11_6 = U32.plus_wrap(v11_5, v15_6)
    v7_6 = rotr(v7_5, v11_6, 7)
    v0_7 = add3(v0_6, v5_6, m1)
    v15_7 = rotr(v15_6, v0_7, 16)
    v10_7 = U32.plus_wrap(v10_6, v15_7)
    v5_7 = rotr(v5_6, v10_7, 12)
    v0_8 = add3(v0_7, v5_7, m11)
    v15_8 = rotr(v15_7, v0_8, 8)
    v10_8 = U32.plus_wrap(v10_7, v15_8)
    v5_8 = rotr(v5_7, v10_8, 7)
    v1_7 = add3(v1_6, v6_6, m12)
    v12_7 = rotr(v12_6, v1_7, 16)
    v11_7 = U32.plus_wrap(v11_6, v12_7)
    v6_7 = rotr(v6_6, v11_7, 12)
    v1_8 = add3(v1_7, v6_7, m5)
    v12_8 = rotr(v12_7, v1_8, 8)
    v11_8 = U32.plus_wrap(v11_7, v12_8)
    v6_8 = rotr(v6_7, v11_8, 7)
    v2_7 = add3(v2_6, v7_6, m9)
    v13_7 = rotr(v13_6, v2_7, 16)
    v8_7 = U32.plus_wrap(v8_6, v13_7)
    v7_7 = rotr(v7_6, v8_7, 12)
    v2_8 = add3(v2_7, v7_7, m14)
    v13_8 = rotr(v13_7, v2_8, 8)
    v8_8 = U32.plus_wrap(v8_7, v13_8)
    v7_8 = rotr(v7_7, v8_8, 7)
    v3_7 = add3(v3_6, v4_6, m15)
    v14_7 = rotr(v14_6, v3_7, 16)
    v9_7 = U32.plus_wrap(v9_6, v14_7)
    v4_7 = rotr(v4_6, v9_7, 12)
    v3_8 = add3(v3_7, v4_7, m8)
    v14_8 = rotr(v14_7, v3_8, 8)
    v9_8 = U32.plus_wrap(v9_7, v14_8)
    v4_8 = rotr(v4_7, v9_8, 7)
    # Round 3
    v0_9 = add3(v0_8, v4_8, m3)
    v12_9 = rotr(v12_8, v0_9, 16)
    v8_9 = U32.plus_wrap(v8_8, v12_9)
    v4_9 = rotr(v4_8, v8_9, 12)
    v0_10 = add3(v0_9, v4_9, m4)
    v12_10 = rotr(v12_9, v0_10, 8)
    v8_10 = U32.plus_wrap(v8_9, v12_10)
    v4_10 = rotr(v4_9, v8_10, 7)
    v1_9 = add3(v1_8, v5_8, m10)
    v13_9 = rotr(v13_8, v1_9, 16)
    v9_9 = U32.plus_wrap(v9_8, v13_9)
    v5_9 = rotr(v5_8, v9_9, 12)
    v1_10 = add3(v1_9, v5_9, m12)
    v13_10 = rotr(v13_9, v1_10, 8)
    v9_10 = U32.plus_wrap(v9_9, v13_10)
    v5_10 = rotr(v5_9, v9_10, 7)
    v2_9 = add3(v2_8, v6_8, m13)
    v14_9 = rotr(v14_8, v2_9, 16)
    v10_9 = U32.plus_wrap(v10_8, v14_9)
    v6_9 = rotr(v6_8, v10_9, 12)
    v2_10 = add3(v2_9, v6_9, m2)
    v14_10 = rotr(v14_9, v2_10, 8)
    v10_10 = U32.plus_wrap(v10_9, v14_10)
    v6_10 = rotr(v6_9, v10_10, 7)
    v3_9 = add3(v3_8, v7_8, m7)
    v15_9 = rotr(v15_8, v3_9, 16)
    v11_9 = U32.plus_wrap(v11_8, v15_9)
    v7_9 = rotr(v7_8, v11_9, 12)
    v3_10 = add3(v3_9, v7_9, m14)
    v15_10 = rotr(v15_9, v3_10, 8)
    v11_10 = U32.plus_wrap(v11_9, v15_10)
    v7_10 = rotr(v7_9, v11_10, 7)
    v0_11 = add3(v0_10, v5_10, m6)
    v15_11 = rotr(v15_10, v0_11, 16)
    v10_11 = U32.plus_wrap(v10_10, v15_11)
    v5_11 = rotr(v5_10, v10_11, 12)
    v0_12 = add3(v0_11, v5_11, m5)
    v15_12 = rotr(v15_11, v0_12, 8)
    v10_12 = U32.plus_wrap(v10_11, v15_12)
    v5_12 = rotr(v5_11, v10_12, 7)
    v1_11 = add3(v1_10, v6_10, m9)
    v12_11 = rotr(v12_10, v1_11, 16)
    v11_11 = U32.plus_wrap(v11_10, v12_11)
    v6_11 = rotr(v6_10, v11_11, 12)
    v1_12 = add3(v1_11, v6_11, m0)
    v12_12 = rotr(v12_11, v1_12, 8)
    v11_12 = U32.plus_wrap(v11_11, v12_12)
    v6_12 = rotr(v6_11, v11_12, 7)
    v2_11 = add3(v2_10, v7_10, m11)
    v13_11 = rotr(v13_10, v2_11, 16)
    v8_11 = U32.plus_wrap(v8_10, v13_11)
    v7_11 = rotr(v7_10, v8_11, 12)
    v2_12 = add3(v2_11, v7_11, m15)
    v13_12 = rotr(v13_11, v2_12, 8)
    v8_12 = U32.plus_wrap(v8_11, v13_12)
    v7_12 = rotr(v7_11, v8_12, 7)
    v3_11 = add3(v3_10, v4_10, m8)
    v14_11 = rotr(v14_10, v3_11, 16)
    v9_11 = U32.plus_wrap(v9_10, v14_11)
    v4_11 = rotr(v4_10, v9_11, 12)
    v3_12 = add3(v3_11, v4_11, m1)
    v14_12 = rotr(v14_11, v3_12, 8)
    v9_12 = U32.plus_wrap(v9_11, v14_12)
    v4_12 = rotr(v4_11, v9_12, 7)
    # Round 4
    v0_13 = add3(v0_12, v4_12, m10)
    v12_13 = rotr(v12_12, v0_13, 16)
    v8_13 = U32.plus_wrap(v8_12, v12_13)
    v4_13 = rotr(v4_12, v8_13, 12)
    v0_14 = add3(v0_13, v4_13, m7)
    v12_14 = rotr(v12_13, v0_14, 8)
    v8_14 = U32.plus_wrap(v8_13, v12_14)
    v4_14 = rotr(v4_13, v8_14, 7)
    v1_13 = add3(v1_12, v5_12, m12)
    v13_13 = rotr(v13_12, v1_13, 16)
    v9_13 = U32.plus_wrap(v9_12, v13_13)
    v5_13 = rotr(v5_12, v9_13, 12)
    v1_14 = add3(v1_13, v5_13, m9)
    v13_14 = rotr(v13_13, v1_14, 8)
    v9_14 = U32.plus_wrap(v9_13, v13_14)
    v5_14 = rotr(v5_13, v9_14, 7)
    v2_13 = add3(v2_12, v6_12, m14)
    v14_13 = rotr(v14_12, v2_13, 16)
    v10_13 = U32.plus_wrap(v10_12, v14_13)
    v6_13 = rotr(v6_12, v10_13, 12)
    v2_14 = add3(v2_13, v6_13, m3)
    v14_14 = rotr(v14_13, v2_14, 8)
    v10_14 = U32.plus_wrap(v10_13, v14_14)
    v6_14 = rotr(v6_13, v10_14, 7)
    v3_13 = add3(v3_12, v7_12, m13)
    v15_13 = rotr(v15_12, v3_13, 16)
    v11_13 = U32.plus_wrap(v11_12, v15_13)
    v7_13 = rotr(v7_12, v11_13, 12)
    v3_14 = add3(v3_13, v7_13, m15)
    v15_14 = rotr(v15_13, v3_14, 8)
    v11_14 = U32.plus_wrap(v11_13, v15_14)
    v7_14 = rotr(v7_13, v11_14, 7)
    v0_15 = add3(v0_14, v5_14, m4)
    v15_15 = rotr(v15_14, v0_15, 16)
    v10_15 = U32.plus_wrap(v10_14, v15_15)
    v5_15 = rotr(v5_14, v10_15, 12)
    v0_16 = add3(v0_15, v5_15, m0)
    v15_16 = rotr(v15_15, v0_16, 8)
    v10_16 = U32.plus_wrap(v10_15, v15_16)
    v5_16 = rotr(v5_15, v10_16, 7)
    v1_15 = add3(v1_14, v6_14, m11)
    v12_15 = rotr(v12_14, v1_15, 16)
    v11_15 = U32.plus_wrap(v11_14, v12_15)
    v6_15 = rotr(v6_14, v11_15, 12)
    v1_16 = add3(v1_15, v6_15, m2)
    v12_16 = rotr(v12_15, v1_16, 8)
    v11_16 = U32.plus_wrap(v11_15, v12_16)
    v6_16 = rotr(v6_15, v11_16, 7)
    v2_15 = add3(v2_14, v7_14, m5)
    v13_15 = rotr(v13_14, v2_15, 16)
    v8_15 = U32.plus_wrap(v8_14, v13_15)
    v7_15 = rotr(v7_14, v8_15, 12)
    v2_16 = add3(v2_15, v7_15, m8)
    v13_16 = rotr(v13_15, v2_16, 8)
    v8_16 = U32.plus_wrap(v8_15, v13_16)
    v7_16 = rotr(v7_15, v8_16, 7)
    v3_15 = add3(v3_14, v4_14, m1)
    v14_15 = rotr(v14_14, v3_15, 16)
    v9_15 = U32.plus_wrap(v9_14, v14_15)
    v4_15 = rotr(v4_14, v9_15, 12)
    v3_16 = add3(v3_15, v4_15, m6)
    v14_16 = rotr(v14_15, v3_16, 8)
    v9_16 = U32.plus_wrap(v9_15, v14_16)
    v4_16 = rotr(v4_15, v9_16, 7)
    # Round 5
    v0_17 = add3(v0_16, v4_16, m12)
    v12_17 = rotr(v12_16, v0_17, 16)
    v8_17 = U32.plus_wrap(v8_16, v12_17)
    v4_17 = rotr(v4_16, v8_17, 12)
    v0_18 = add3(v0_17, v4_17, m13)
    v12_18 = rotr(v12_17, v0_18, 8)
    v8_18 = U32.plus_wrap(v8_17, v12_18)
    v4_18 = rotr(v4_17, v8_18, 7)
    v1_17 = add3(v1_16, v5_16, m9)
    v13_17 = rotr(v13_16, v1_17, 16)
    v9_17 = U32.plus_wrap(v9_16, v13_17)
    v5_17 = rotr(v5_16, v9_17, 12)
    v1_18 = add3(v1_17, v5_17, m11)
    v13_18 = rotr(v13_17, v1_18, 8)
    v9_18 = U32.plus_wrap(v9_17, v13_18)
    v5_18 = rotr(v5_17, v9_18, 7)
    v2_17 = add3(v2_16, v6_16, m15)
    v14_17 = rotr(v14_16, v2_17, 16)
    v10_17 = U32.plus_wrap(v10_16, v14_17)
    v6_17 = rotr(v6_16, v10_17, 12)
    v2_18 = add3(v2_17, v6_17, m10)
    v14_18 = rotr(v14_17, v2_18, 8)
    v10_18 = U32.plus_wrap(v10_17, v14_18)
    v6_18 = rotr(v6_17, v10_18, 7)
    v3_17 = add3(v3_16, v7_16, m14)
    v15_17 = rotr(v15_16, v3_17, 16)
    v11_17 = U32.plus_wrap(v11_16, v15_17)
    v7_17 = rotr(v7_16, v11_17, 12)
    v3_18 = add3(v3_17, v7_17, m8)
    v15_18 = rotr(v15_17, v3_18, 8)
    v11_18 = U32.plus_wrap(v11_17, v15_18)
    v7_18 = rotr(v7_17, v11_18, 7)
    v0_19 = add3(v0_18, v5_18, m7)
    v15_19 = rotr(v15_18, v0_19, 16)
    v10_19 = U32.plus_wrap(v10_18, v15_19)
    v5_19 = rotr(v5_18, v10_19, 12)
    v0_20 = add3(v0_19, v5_19, m2)
    v15_20 = rotr(v15_19, v0_20, 8)
    v10_20 = U32.plus_wrap(v10_19, v15_20)
    v5_20 = rotr(v5_19, v10_20, 7)
    v1_19 = add3(v1_18, v6_18, m5)
    v12_19 = rotr(v12_18, v1_19, 16)
    v11_19 = U32.plus_wrap(v11_18, v12_19)
    v6_19 = rotr(v6_18, v11_19, 12)
    v1_20 = add3(v1_19, v6_19, m3)
    v12_20 = rotr(v12_19, v1_20, 8)
    v11_20 = U32.plus_wrap(v11_19, v12_20)
    v6_20 = rotr(v6_19, v11_20, 7)
    v2_19 = add3(v2_18, v7_18, m0)
    v13_19 = rotr(v13_18, v2_19, 16)
    v8_19 = U32.plus_wrap(v8_18, v13_19)
    v7_19 = rotr(v7_18, v8_19, 12)
    v2_20 = add3(v2_19, v7_19, m1)
    v13_20 = rotr(v13_19, v2_20, 8)
    v8_20 = U32.plus_wrap(v8_19, v13_20)
    v7_20 = rotr(v7_19, v8_20, 7)
    v3_19 = add3(v3_18, v4_18, m6)
    v14_19 = rotr(v14_18, v3_19, 16)
    v9_19 = U32.plus_wrap(v9_18, v14_19)
    v4_19 = rotr(v4_18, v9_19, 12)
    v3_20 = add3(v3_19, v4_19, m4)
    v14_20 = rotr(v14_19, v3_20, 8)
    v9_20 = U32.plus_wrap(v9_19, v14_20)
    v4_20 = rotr(v4_19, v9_20, 7)
    # Round 6
    v0_21 = add3(v0_20, v4_20, m9)
    v12_21 = rotr(v12_20, v0_21, 16)
    v8_21 = U32.plus_wrap(v8_20, v12_21)
    v4_21 = rotr(v4_20, v8_21, 12)
    v0_22 = add3(v0_21, v4_21, m14)
    v12_22 = rotr(v12_21, v0_22, 8)
    v8_22 = U32.plus_wrap(v8_21, v12_22)
    v4_22 = rotr(v4_21, v8_22, 7)
    v1_21 = add3(v1_20, v5_20, m11)
    v13_21 = rotr(v13_20, v1_21, 16)
    v9_21 = U32.plus_wrap(v9_20, v13_21)
    v5_21 = rotr(v5_20, v9_21, 12)
    v1_22 = add3(v1_21, v5_21, m5)
    v13_22 = rotr(v13_21, v1_22, 8)
    v9_22 = U32.plus_wrap(v9_21, v13_22)
    v5_22 = rotr(v5_21, v9_22, 7)
    v2_21 = add3(v2_20, v6_20, m8)
    v14_21 = rotr(v14_20, v2_21, 16)
    v10_21 = U32.plus_wrap(v10_20, v14_21)
    v6_21 = rotr(v6_20, v10_21, 12)
    v2_22 = add3(v2_21, v6_21, m12)
    v14_22 = rotr(v14_21, v2_22, 8)
    v10_22 = U32.plus_wrap(v10_21, v14_22)
    v6_22 = rotr(v6_21, v10_22, 7)
    v3_21 = add3(v3_20, v7_20, m15)
    v15_21 = rotr(v15_20, v3_21, 16)
    v11_21 = U32.plus_wrap(v11_20, v15_21)
    v7_21 = rotr(v7_20, v11_21, 12)
    v3_22 = add3(v3_21, v7_21, m1)
    v15_22 = rotr(v15_21, v3_22, 8)
    v11_22 = U32.plus_wrap(v11_21, v15_22)
    v7_22 = rotr(v7_21, v11_22, 7)
    v0_23 = add3(v0_22, v5_22, m13)
    v15_23 = rotr(v15_22, v0_23, 16)
    v10_23 = U32.plus_wrap(v10_22, v15_23)
    v5_23 = rotr(v5_22, v10_23, 12)
    v0_24 = add3(v0_23, v5_23, m3)
    v15_24 = rotr(v15_23, v0_24, 8)
    v10_24 = U32.plus_wrap(v10_23, v15_24)
    v5_24 = rotr(v5_23, v10_24, 7)
    v1_23 = add3(v1_22, v6_22, m0)
    v12_23 = rotr(v12_22, v1_23, 16)
    v11_23 = U32.plus_wrap(v11_22, v12_23)
    v6_23 = rotr(v6_22, v11_23, 12)
    v1_24 = add3(v1_23, v6_23, m10)
    v12_24 = rotr(v12_23, v1_24, 8)
    v11_24 = U32.plus_wrap(v11_23, v12_24)
    v6_24 = rotr(v6_23, v11_24, 7)
    v2_23 = add3(v2_22, v7_22, m2)
    v13_23 = rotr(v13_22, v2_23, 16)
    v8_23 = U32.plus_wrap(v8_22, v13_23)
    v7_23 = rotr(v7_22, v8_23, 12)
    v2_24 = add3(v2_23, v7_23, m6)
    v13_24 = rotr(v13_23, v2_24, 8)
    v8_24 = U32.plus_wrap(v8_23, v13_24)
    v7_24 = rotr(v7_23, v8_24, 7)
    v3_23 = add3(v3_22, v4_22, m4)
    v14_23 = rotr(v14_22, v3_23, 16)
    v9_23 = U32.plus_wrap(v9_22, v14_23)
    v4_23 = rotr(v4_22, v9_23, 12)
    v3_24 = add3(v3_23, v4_23, m7)
    v14_24 = rotr(v14_23, v3_24, 8)
    v9_24 = U32.plus_wrap(v9_23, v14_24)
    v4_24 = rotr(v4_23, v9_24, 7)
    # Round 7
    v0_25 = add3(v0_24, v4_24, m11)
    v12_25 = rotr(v12_24, v0_25, 16)
    v8_25 = U32.plus_wrap(v8_24, v12_25)
    v4_25 = rotr(v4_24, v8_25, 12)
    v0_26 = add3(v0_25, v4_25, m15)
    v12_26 = rotr(v12_25, v0_26, 8)
    v8_26 = U32.plus_wrap(v8_25, v12_26)
    v4_26 = rotr(v4_25, v8_26, 7)
    v1_25 = add3(v1_24, v5_24, m5)
    v13_25 = rotr(v13_24, v1_25, 16)
    v9_25 = U32.plus_wrap(v9_24, v13_25)
    v5_25 = rotr(v5_24, v9_25, 12)
    v1_26 = add3(v1_25, v5_25, m0)
    v13_26 = rotr(v13_25, v1_26, 8)
    v9_26 = U32.plus_wrap(v9_25, v13_26)
    v5_26 = rotr(v5_25, v9_26, 7)
    v2_25 = add3(v2_24, v6_24, m1)
    v14_25 = rotr(v14_24, v2_25, 16)
    v10_25 = U32.plus_wrap(v10_24, v14_25)
    v6_25 = rotr(v6_24, v10_25, 12)
    v2_26 = add3(v2_25, v6_25, m9)
    v14_26 = rotr(v14_25, v2_26, 8)
    v10_26 = U32.plus_wrap(v10_25, v14_26)
    v6_26 = rotr(v6_25, v10_26, 7)
    v3_25 = add3(v3_24, v7_24, m8)
    v15_25 = rotr(v15_24, v3_25, 16)
    v11_25 = U32.plus_wrap(v11_24, v15_25)
    v7_25 = rotr(v7_24, v11_25, 12)
    v3_26 = add3(v3_25, v7_25, m6)
    v15_26 = rotr(v15_25, v3_26, 8)
    v11_26 = U32.plus_wrap(v11_25, v15_26)
    v7_26 = rotr(v7_25, v11_26, 7)
    v0_27 = add3(v0_26, v5_26, m14)
    v15_27 = rotr(v15_26, v0_27, 16)
    v10_27 = U32.plus_wrap(v10_26, v15_27)
    v5_27 = rotr(v5_26, v10_27, 12)
    v0_28 = add3(v0_27, v5_27, m10)
    v15_28 = rotr(v15_27, v0_28, 8)
    v10_28 = U32.plus_wrap(v10_27, v15_28)
    v5_28 = rotr(v5_27, v10_28, 7)
    v1_27 = add3(v1_26, v6_26, m2)
    v12_27 = rotr(v12_26, v1_27, 16)
    v11_27 = U32.plus_wrap(v11_26, v12_27)
    v6_27 = rotr(v6_26, v11_27, 12)
    v1_28 = add3(v1_27, v6_27, m12)
    v12_28 = rotr(v12_27, v1_28, 8)
    v11_28 = U32.plus_wrap(v11_27, v12_28)
    v6_28 = rotr(v6_27, v11_28, 7)
    v2_27 = add3(v2_26, v7_26, m3)
    v13_27 = rotr(v13_26, v2_27, 16)
    v8_27 = U32.plus_wrap(v8_26, v13_27)
    v7_27 = rotr(v7_26, v8_27, 12)
    v2_28 = add3(v2_27, v7_27, m4)
    v13_28 = rotr(v13_27, v2_28, 8)
    v8_28 = U32.plus_wrap(v8_27, v13_28)
    v7_28 = rotr(v7_27, v8_28, 7)
    v3_27 = add3(v3_26, v4_26, m7)
    v14_27 = rotr(v14_26, v3_27, 16)
    v9_27 = U32.plus_wrap(v9_26, v14_27)
    v4_27 = rotr(v4_26, v9_27, 12)
    v3_28 = add3(v3_27, v4_27, m13)
    v14_28 = rotr(v14_27, v3_28, 8)
    v9_28 = U32.plus_wrap(v9_27, v14_28)
    v4_28 = rotr(v4_27, v9_28, 7)
    [U32.bitwise_xor(v0_28, v8_28), U32.bitwise_xor(v1_28, v9_28), U32.bitwise_xor(v2_28, v10_28), U32.bitwise_xor(v3_28, v11_28), U32.bitwise_xor(v4_28, v12_28), U32.bitwise_xor(v5_28, v13_28), U32.bitwise_xor(v6_28, v14_28), U32.bitwise_xor(v7_28, v15_28)]
}

## The published BLAKE3 test vectors (BLAKE3-team/BLAKE3,
## test_vectors/test_vectors.json): input byte i is i mod 251.
pattern : U64 -> U8
pattern = |i| (i % 251).to_u8_wrap()

expect Blake3.hash(0, pattern) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect Blake3.hash(1, pattern) == "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213"
expect Blake3.hash(63, pattern) == "e9bc37a594daad83be9470df7f7b3798297c3d834ce80ba85d6e207627b7db7b"
expect Blake3.hash(64, pattern) == "4eed7141ea4a5cd4b788606bd23f46e212af9cacebacdc7d1f4c6dc7f2511b98"
expect Blake3.hash(65, pattern) == "de1e5fa0be70df6d2be8fffd0e99ceaa8eb6e8c93a63f2d8d1c30ecb6b263dee"
expect Blake3.hash(1023, pattern) == "10108970eeda3eb932baac1428c7a2163b0e924c9a9e25b35bba72b28f70bd11"
expect Blake3.hash(1024, pattern) == "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7"
expect Blake3.hash(1025, pattern) == "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444"
expect Blake3.hash(2048, pattern) == "e776b6028c7cd22a4d0ba182a8bf62205d2ef576467e838ed6f2529b85fba24a"
expect Blake3.hash(2049, pattern) == "5f4d72f40d7a5f82b15ca2b2e44b1de3c2ef86c426c95c1af0b6879522563030"
expect Blake3.hash(3072, pattern) == "b98cb0ff3623be03326b373de6b9095218513e64f1ee2edd2525c7ad1e5cffd2"
expect Blake3.hash(3073, pattern) == "7124b49501012f81cc7f11ca069ec9226cecb8a2c850cfe644e327d22d3e1cd3"
expect Blake3.hash(4096, pattern) == "015094013f57a5277b59d8475c0501042c0b642e531b0a1c8f58d2163229e969"
expect Blake3.hash(4097, pattern) == "9b4052b38f1c5fc8b1f9ff7ac7b27cd242487b3d890d15c96a1c25b8aa0fb995"
expect Blake3.hash(5120, pattern) == "9cadc15fed8b5d854562b26a9536d9707cadeda9b143978f319ab34230535833"
expect Blake3.hash(8192, pattern) == "aae792484c8efe4f19e2ca7d371d8c467ffb10748d8a5a1ae579948f718a2a63"
expect Blake3.hash(8193, pattern) == "bab6c09cb8ce8cf459261398d2e7aef35700bf488116ceb94a36d0f5f1b7bc3b"
expect Blake3.hash(31744, pattern) == "62b6960e1a44bcc1eb1a611a8d6235b6b4b78f32e7abc4fb4c6cdcce94895c47"
expect Blake3.hash(102400, pattern) == "bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085"
# The digest of "abc" that BLAKE3 implementations publish as a smoke test.
expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.digest_len == 32
expect Blake3.hash_str("") == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect Blake3.hash_str("abc") == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect List.len(Blake3.digest_str("")) == 32
expect List.take_first(Blake3.digest_str(""), 4) == [175, 19, 73, 185]
expect List.last(Blake3.digest_str("")) == Ok(98)
expect List.len(Blake3.digest_str("abc")) == 32
expect List.take_first(Blake3.digest_str("abc"), 4) == [100, 55, 179, 172]
expect List.last(Blake3.digest_str("abc")) == Ok(133)
expect Blake3.block_len == 64 and Blake3.chunk_len == 1024
expect Blake3.chunks_for_len(0) == 1 and Blake3.chunks_for_len(1024) == 1 and Blake3.chunks_for_len(1025) == 2
expect Blake3.hash_chunks([Str.to_utf8("a"), Str.to_utf8("bc")]) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_chunks([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect Blake3.verify_str_hex("abc", "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85")
expect !Blake3.verify_str_hex("abc", "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d86")
expect !Blake3.verify_hex(Str.to_utf8("abc"), "")
