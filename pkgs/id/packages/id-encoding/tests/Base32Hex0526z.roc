import encoding.Base32

## Public package regression tests for `encoding.Base32` standard and extended-hex codecs.
Base32Hex0526z := {}.{}

# Standard Base32 padded and unpadded round-trips plus canonicalization.
expect Base32.encode_str("developing-today") == "MRSXMZLMN5YGS3THFV2G6ZDBPE======"
    and Base32.decode_str("MRSXMZLMN5YGS3THFV2G6ZDBPE======") == Ok("developing-today")
    and Base32.decode_str("mrsxmzlmn5ygs3thfv2g6zdbpe") == Ok("developing-today")
    and Base32.canonicalize("mrsxmzlmn5ygs3thfv2g6zdbpe") == Ok("MRSXMZLMN5YGS3THFV2G6ZDBPE======")
    and Base32.is_valid_str("mrsxmzlmn5ygs3thfv2g6zdbpe")

# Extended-hex Base32 round-trip, case-insensitivity, and unpadded parity.
expect {
    sample = "id-roc-core"
    padded = Base32.encode_hex_str(sample)
    unpadded = Base32.encode_hex_unpadded_str(sample)
    Base32.is_valid_hex(padded)
        and Base32.is_valid_hex(unpadded)
        and Base32.is_valid_hex_str(padded)
        and Base32.decode_hex_str(padded) == Ok(sample)
        and Base32.decode_hex_str(unpadded) == Ok(sample)
        and Base32.canonicalize_hex(unpadded) == Ok(padded)
}

# Length formulas across 0..=10 byte boundaries.
expect List.all(
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    |n| {
        bytes = List.repeat(65.U8, n)
        p_len = List.len(Str.to_utf8(Base32.encode(bytes)))
        u_len = List.len(Str.to_utf8(Base32.encode_unpadded(bytes)))
        p_len == Base32.encoded_len(n)
            and u_len == Base32.encoded_len_unpadded(n)
            and Base32.decoded_max_len(u_len) == n
    },
)

# Error reporting for invalid chars, bad length, bad padding, trailing bits, and invalid UTF-8.
expect Base32.decode("MZX") == Err(BadLength)
    and Base32.decode("MZXW6==") == Err(BadPadding)
    and Base32.decode("MZXW1===") == Err(InvalidChar(4))
    and Base32.decode("MZ======") == Err(TrailingBits)
    and Base32.decode_str("74======") == Err(BadUtf8)
    and !Base32.is_valid_str("74======")
    and Base32.decode_hex("CPNMW===") == Err(InvalidChar(4))
    and Base32.decode_hex_str("VS======") == Err(BadUtf8)
    and !Base32.is_valid_hex_str("VS======")
