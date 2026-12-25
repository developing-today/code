import hashes.Blake3
import hashes.Bytes
import hashes.Crc32
import hashes.Sha256

Consumer := {}.{}

# Binary rather than text: the two zero bytes must reach the public API.
binary : List(U8)
binary = [0, 0, 255, 16, 128]

expect Sha256.hash_bytes(binary) == "eb45ce349943598fb16d83842468f7f0fca66a6493e6b7f6964f24f24c3f245b"
expect Crc32.of_bytes(binary) == 3753923201.U32
expect Crc32.hex_upper(binary) == "DFC05281"
expect Crc32.of_str("123456789") == 3421780262.U32

# Published BLAKE3 test input: byte i modulo 251.
pattern : U64 -> U8
pattern = |i| (i % 251).to_u8_wrap()

agrees : U64, Str -> Bool
agrees = |len, expected| {
    collected = List.map_with_index(List.repeat(0.U8, len), |_, i| pattern(i))
    Blake3.hash_bytes(collected) == expected and Blake3.hash(len, pattern) == expected
}

expect agrees(1023, "10108970eeda3eb932baac1428c7a2163b0e924c9a9e25b35bba72b28f70bd11")
expect agrees(1024, "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7")
expect agrees(1025, "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444")

expect Bytes.hex_bytes(binary) == "0000ff1080"
    and Bytes.hex_bytes_upper(binary) == "0000FF1080"
    and Bytes.from_hex("0000ff1080") == Ok(binary)
    and Bytes.constant_time_eq(binary, [0, 0, 255, 16, 128])
    and !Bytes.constant_time_eq(binary, [0, 0, 255, 16, 129])
    and !Bytes.constant_time_eq(binary, [0, 0, 255, 16])
