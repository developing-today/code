import hashes.Crc32

## Public package regression tests for `hashes.Crc32` streaming, wire-order bytes, and GF(2) combine.
Crc32Combine0526z := {}.{}

# Standard ISO-HDLC check values, uppercase/lowercase hex, and matches_hex predicates.
expect Crc32.of_str("") == 0
    and Crc32.of_str("123456789") == 3421780262
    and Crc32.hex_upper_str("123456789") == "CBF43926"
    and Crc32.hex_lower_str("123456789") == "cbf43926"
    and Crc32.matches_str("123456789", 3421780262)
    and !Crc32.matches_str("123456789", 3421780261)
    and Crc32.matches_hex(Str.to_utf8("123456789"), "CBF43926")
    and Crc32.matches_hex(Str.to_utf8("123456789"), "cbf43926")
    and !Crc32.matches_hex(Str.to_utf8("123456789"), "DEADBEEF")

# Big-endian (PNG/zlib) and little-endian (gzip/ZIP) byte serialization symmetry.
expect {
    crc = Crc32.of_str("123456789")
    be = Crc32.to_be_bytes(crc)
    le = Crc32.to_le_bytes(crc)
    be == [203, 244, 57, 38] and le == [38, 57, 244, 203]
}

# Incremental byte-by-byte, chunked, and multi-string updates match one-shot CRC-32.
expect {
    whole = Crc32.of_str("developing-today/code")
    by_chunks = Crc32.of_chunks([
        Str.to_utf8("developing-"),
        Str.to_utf8("today/"),
        Str.to_utf8("code"),
    ])
    by_strs = Crc32.of_strs(["developing-", "today/", "code"])
    step1 = Crc32.update_str(Crc32.init, "developing-today/cod")
    by_byte = Crc32.finalize(Crc32.update_byte(step1, 101))
    whole == by_chunks and whole == by_strs and whole == by_byte
}

# GF(2) matrix-squaring combine matches concatenated CRC-32 across empty and multi-part splits.
expect {
    a = "roc-core-"
    b = "framework-"
    c = "id-hash"
    ca = Crc32.of_str(a)
    cb = Crc32.of_str(b)
    cc = Crc32.of_str(c)
    cab = Crc32.combine(ca, cb, List.len(Str.to_utf8(b)))
    cabc = Crc32.combine(cab, cc, List.len(Str.to_utf8(c)))
    direct = Crc32.of_str("roc-core-framework-id-hash")
    cabc == direct
        and Crc32.combine(direct, 0, 0) == direct
        and Crc32.combine(0, direct, List.len(Str.to_utf8("roc-core-framework-id-hash"))) == direct
}
