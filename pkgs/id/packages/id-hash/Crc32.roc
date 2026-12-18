## CRC-32 as in zlib, PNG and Ethernet (reflected, polynomial 0xEDB88320).
## A checksum for accidental damage, not a defence against tampering.
Crc32 := {}.{
    ## The check value; Bytes.hex_upper prints it as CBF43926 does.
    of_bytes : List(U8) -> U32
    of_bytes = |bytes| U32.bitwise_xor(List.fold(bytes, 4294967295, |crc, b| bits(U32.bitwise_xor(crc, U8.to_u32(b)), 0)), 4294967295)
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
expect Crc32.of_bytes([]) == 0
expect Crc32.of_bytes(Str.to_utf8("The quick brown fox jumps over the lazy dog")) == 1095738169
