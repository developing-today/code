import Bytes

## CRC-32 as in zlib, PNG and Ethernet (reflected, polynomial 0xEDB88320).
## A checksum for accidental damage, not a defence against tampering.
Crc32 := {}.{
    ## Initial running CRC-32 state for incremental `update` / `finalize` calls.
    init : U32
    init = 4294967295

    ## Feed a chunk of bytes into an existing running CRC-32 state without
    ## allocating a concatenated buffer.
    update : U32, List(U8) -> U32
    update = |state, bytes| List.fold(bytes, state, |crc, b| bits(U32.bitwise_xor(crc, U8.to_u32(b)), 0))

    ## Feed a UTF-8 string into an existing running CRC-32 state.
    update_str : U32, Str -> U32
    update_str = |state, text| update(state, Str.to_utf8(text))

    ## Finalize a running CRC-32 state into the standard reflected check value.
    finalize : U32 -> U32
    finalize = |state| U32.bitwise_xor(state, 4294967295)

    ## The check value; hex_upper prints it as CBF43926 does.
    of_bytes : List(U8) -> U32
    of_bytes = |bytes| finalize(update(init, bytes))

    ## Convenience helper for UTF-8 strings.
    of_str : Str -> U32
    of_str = |text| of_bytes(Str.to_utf8(text))

    ## Uppercase 8-digit hex check value (e.g. "CBF43926").
    hex_upper : List(U8) -> Str
    hex_upper = |bytes| Bytes.hex_upper(of_bytes(bytes))

    ## Uppercase 8-digit hex check value for a UTF-8 string.
    hex_upper_str : Str -> Str
    hex_upper_str = |text| hex_upper(Str.to_utf8(text))

    ## Lowercase 8-digit hex check value (e.g. "cbf43926").
    hex_lower : List(U8) -> Str
    hex_lower = |bytes| Bytes.hex_be([of_bytes(bytes)])

    ## Lowercase 8-digit hex check value for a UTF-8 string.
    hex_lower_str : Str -> Str
    hex_lower_str = |text| hex_lower(Str.to_utf8(text))

    ## Encode a 32-bit CRC check value as 4 big-endian bytes (PNG / zlib wire order).
    to_be_bytes : U32 -> List(U8)
    to_be_bytes = |checksum| Bytes.word_to_bytes_be(checksum)

    ## Encode a 32-bit CRC check value as 4 little-endian bytes (gzip / ZIP wire order).
    to_le_bytes : U32 -> List(U8)
    to_le_bytes = |checksum| Bytes.word_to_bytes_le(checksum)

    ## True when the CRC-32 check value of `bytes` matches `expected`.
    matches : List(U8), U32 -> Bool
    matches = |bytes, expected| of_bytes(bytes) == expected

    ## True when the CRC-32 check value of `text` matches `expected`.
    matches_str : Str, U32 -> Bool
    matches_str = |text, expected| of_str(text) == expected
}

bits : U32, U8 -> U32
bits = |crc, n| {
    if n >= 8 {
        crc
    } else if U32.bitwise_and(crc, 1) == 1 {
        bits(U32.bitwise_xor(U32.shr_zf_wrap(crc, 1), 3988292384), n + 1)
    } else {
        bits(U32.shr_zf_wrap(crc, 1), n + 1)
    }
}

## The CRC catalogue check value for CRC-32/ISO-HDLC.
expect Crc32.of_bytes(Str.to_utf8("123456789")) == 3421780262
expect Crc32.of_str("123456789") == 3421780262
expect Crc32.hex_upper(Str.to_utf8("123456789")) == "CBF43926"
expect Crc32.of_bytes([]) == 0
expect Crc32.hex_upper([]) == "00000000"
expect Crc32.of_bytes(Str.to_utf8("The quick brown fox jumps over the lazy dog")) == 1095738169
expect Crc32.hex_upper(Str.to_utf8("The quick brown fox jumps over the lazy dog")) == "414FA339"
expect Crc32.finalize(Crc32.init) == 0
expect Crc32.finalize(Crc32.update(Crc32.update(Crc32.init, Str.to_utf8("1234")), Str.to_utf8("56789"))) == 3421780262
expect Crc32.hex_upper_str("123456789") == "CBF43926"
expect Crc32.hex_upper_str("") == "00000000"
expect Crc32.finalize(Crc32.update_str(Crc32.update_str(Crc32.init, "1234"), "56789")) == 3421780262
expect Crc32.hex_lower(Str.to_utf8("123456789")) == "cbf43926"
expect Crc32.hex_lower([]) == "00000000"
expect Crc32.hex_lower_str("123456789") == "cbf43926"
expect Crc32.hex_lower_str("") == "00000000"
expect Crc32.to_be_bytes(3421780262) == [203, 244, 57, 38]
expect Crc32.to_le_bytes(3421780262) == [38, 57, 244, 203]
expect Crc32.matches(Str.to_utf8("123456789"), 3421780262) == Bool.True
expect Crc32.matches(Str.to_utf8("123456789"), 0) == Bool.False
expect Crc32.matches_str("123456789", 3421780262) == Bool.True
expect Crc32.matches_str("123456789", 1) == Bool.False
