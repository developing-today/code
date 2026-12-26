## Fixed-width little-endian and big-endian unsigned integer framing for binary headers.
ByteHeader := {}.{
    ## Maximum value representable in an unsigned 16-bit header field.
    max_u16 : U64
    max_u16 = 65535

    ## Maximum value representable in an unsigned 32-bit header field.
    max_u32 : U64
    max_u32 = 4294967295

    ## Encode an unsigned 16-bit integer in little-endian byte order.
    encode_u16_le : U64 -> Try(List(U8), [OutOfRange])
    encode_u16_le = |value| {
        if value > max_u16 {
            Err(OutOfRange)
        } else {
            b0 = U64.to_u8_wrap(value % 256)
            b1 = U64.to_u8_wrap((value / 256) % 256)
            Ok([b0, b1])
        }
    }

    ## Encode an unsigned 16-bit integer in big-endian (network) byte order.
    encode_u16_be : U64 -> Try(List(U8), [OutOfRange])
    encode_u16_be = |value| {
        if value > max_u16 {
            Err(OutOfRange)
        } else {
            b0 = U64.to_u8_wrap((value / 256) % 256)
            b1 = U64.to_u8_wrap(value % 256)
            Ok([b0, b1])
        }
    }

    ## Decode an unsigned 16-bit little-endian integer starting at `offset`.
    decode_u16_le : List(U8), U64 -> Try(U64, [Truncated])
    decode_u16_le = |bytes, offset| {
        match List.get(bytes, offset) {
            Err(_) => Err(Truncated)
            Ok(b0) => match List.get(bytes, offset + 1) {
                Err(_) => Err(Truncated)
                Ok(b1) => Ok(U8.to_u64(b0) + U8.to_u64(b1) * 256)
            }
        }
    }

    ## Decode an unsigned 16-bit big-endian integer starting at `offset`.
    decode_u16_be : List(U8), U64 -> Try(U64, [Truncated])
    decode_u16_be = |bytes, offset| {
        match List.get(bytes, offset) {
            Err(_) => Err(Truncated)
            Ok(b0) => match List.get(bytes, offset + 1) {
                Err(_) => Err(Truncated)
                Ok(b1) => Ok(U8.to_u64(b0) * 256 + U8.to_u64(b1))
            }
        }
    }

    ## Encode an unsigned 32-bit integer in little-endian byte order.
    encode_u32_le : U64 -> Try(List(U8), [OutOfRange])
    encode_u32_le = |value| {
        if value > max_u32 {
            Err(OutOfRange)
        } else {
            b0 = U64.to_u8_wrap(value % 256)
            b1 = U64.to_u8_wrap((value / 256) % 256)
            b2 = U64.to_u8_wrap((value / 65536) % 256)
            b3 = U64.to_u8_wrap((value / 16777216) % 256)
            Ok([b0, b1, b2, b3])
        }
    }

    ## Encode an unsigned 32-bit integer in big-endian (network) byte order.
    encode_u32_be : U64 -> Try(List(U8), [OutOfRange])
    encode_u32_be = |value| {
        if value > max_u32 {
            Err(OutOfRange)
        } else {
            b0 = U64.to_u8_wrap((value / 16777216) % 256)
            b1 = U64.to_u8_wrap((value / 65536) % 256)
            b2 = U64.to_u8_wrap((value / 256) % 256)
            b3 = U64.to_u8_wrap(value % 256)
            Ok([b0, b1, b2, b3])
        }
    }

    ## Decode an unsigned 32-bit little-endian integer starting at `offset`.
    decode_u32_le : List(U8), U64 -> Try(U64, [Truncated])
    decode_u32_le = |bytes, offset| {
        match List.get(bytes, offset) {
            Err(_) => Err(Truncated)
            Ok(b0) => match List.get(bytes, offset + 1) {
                Err(_) => Err(Truncated)
                Ok(b1) => match List.get(bytes, offset + 2) {
                    Err(_) => Err(Truncated)
                    Ok(b2) => match List.get(bytes, offset + 3) {
                        Err(_) => Err(Truncated)
                        Ok(b3) => Ok(
                            U8.to_u64(b0)
                                + U8.to_u64(b1) * 256
                                + U8.to_u64(b2) * 65536
                                + U8.to_u64(b3) * 16777216
                        )
                    }
                }
            }
        }
    }

    ## Decode an unsigned 32-bit big-endian integer starting at `offset`.
    decode_u32_be : List(U8), U64 -> Try(U64, [Truncated])
    decode_u32_be = |bytes, offset| {
        match List.get(bytes, offset) {
            Err(_) => Err(Truncated)
            Ok(b0) => match List.get(bytes, offset + 1) {
                Err(_) => Err(Truncated)
                Ok(b1) => match List.get(bytes, offset + 2) {
                    Err(_) => Err(Truncated)
                    Ok(b2) => match List.get(bytes, offset + 3) {
                        Err(_) => Err(Truncated)
                        Ok(b3) => Ok(
                            U8.to_u64(b0) * 16777216
                                + U8.to_u64(b1) * 65536
                                + U8.to_u64(b2) * 256
                                + U8.to_u64(b3)
                        )
                    }
                }
            }
        }
    }
}

expect ByteHeader.encode_u16_le(0x1234) == Ok([0x34, 0x12])
expect ByteHeader.encode_u16_be(0x1234) == Ok([0x12, 0x34])
expect ByteHeader.encode_u16_le(65536) == Err(OutOfRange)
expect ByteHeader.decode_u16_le([0x34, 0x12], 0) == Ok(0x1234)
expect ByteHeader.decode_u16_be([0x12, 0x34], 0) == Ok(0x1234)
expect ByteHeader.decode_u16_le([0x34], 0) == Err(Truncated)
expect ByteHeader.encode_u32_le(0x01020304) == Ok([0x04, 0x03, 0x02, 0x01])
expect ByteHeader.encode_u32_be(0x01020304) == Ok([0x01, 0x02, 0x03, 0x04])
expect ByteHeader.encode_u32_be(4294967296) == Err(OutOfRange)
expect ByteHeader.decode_u32_le([0x00, 0x04, 0x03, 0x02, 0x01], 1) == Ok(0x01020304)
expect ByteHeader.decode_u32_be([0x01, 0x02, 0x03, 0x04], 0) == Ok(0x01020304)
expect ByteHeader.decode_u32_be([0x01, 0x02, 0x03], 0) == Err(Truncated)
