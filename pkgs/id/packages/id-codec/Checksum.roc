## Zero-dependency Fletcher-16 and Adler-32 framing checksums for binary payloads.
Checksum := {}.{
    FLETCHER16_MOD : U64
    FLETCHER16_MOD = 255

    ADLER32_MOD : U64
    ADLER32_MOD = 65521

    ## Compute the RFC-style Fletcher-16 checksum of `bytes` as `(sum2 * 256) + sum1`.
    fletcher16 : List(U8) -> U64
    fletcher16 = |bytes| {
        state = List.fold(bytes, { s1: 0.U64, s2: 0.U64 }, |acc, byte| {
            next_s1 = (acc.s1 + U8.to_u64(byte)) % FLETCHER16_MOD
            next_s2 = (acc.s2 + next_s1) % FLETCHER16_MOD
            { s1: next_s1, s2: next_s2 }
        })
        state.s2 * 256 + state.s1
    }

    ## Verify that `bytes` matches an expected Fletcher-16 checksum.
    verify_fletcher16 : List(U8), U64 -> Bool
    verify_fletcher16 = |bytes, expected| fletcher16(bytes) == expected

    ## Compute the RFC 1950 Adler-32 checksum of `bytes` as `(b * 65536) + a`.
    adler32 : List(U8) -> U64
    adler32 = |bytes| {
        state = List.fold(bytes, { a: 1.U64, b: 0.U64 }, |acc, byte| {
            next_a = (acc.a + U8.to_u64(byte)) % ADLER32_MOD
            next_b = (acc.b + next_a) % ADLER32_MOD
            { a: next_a, b: next_b }
        })
        state.b * 65536 + state.a
    }

    ## Verify that `bytes` matches an expected Adler-32 checksum.
    verify_adler32 : List(U8), U64 -> Bool
    verify_adler32 = |bytes, expected| adler32(bytes) == expected
}

expect Checksum.fletcher16([]) == 0
expect Checksum.fletcher16([1, 2, 3]) == 2566
expect Checksum.fletcher16([97, 98, 99, 100, 101]) == 51440
expect Checksum.verify_fletcher16([97, 98, 99, 100, 101], 51440)
expect !Checksum.verify_fletcher16([97, 98, 99, 100, 101], 51441)
expect Checksum.adler32([]) == 1
expect Checksum.adler32([87, 105, 107, 105, 112, 101, 100, 105, 97]) == 300286872
expect Checksum.verify_adler32([87, 105, 107, 105, 112, 101, 100, 105, 97], 300286872)
expect !Checksum.verify_adler32([87, 105, 107, 105, 112, 101, 100, 105, 97], 1)
