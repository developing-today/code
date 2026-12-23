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
