import hashes.Blake3
import hashes.Bytes
import hashes.Crc32
import hashes.Sha256

HashBoundary1629z := {}.{}

empty_bytes : List(U8)
empty_bytes = []

# Canonical empty-input vectors for SHA-256, CRC32, and BLAKE3.
expect Sha256.hash_bytes(empty_bytes) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect Crc32.of_bytes(empty_bytes) == 0.U32
expect Crc32.hex_upper(empty_bytes) == "00000000"
expect Blake3.hash_bytes(empty_bytes) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"

# Standard IEEE CRC32 check vector and Bytes hex round-trip with leading/trailing zero bytes.
sample : List(U8)
sample = [0, 1, 127, 128, 254, 255, 0]

expect Crc32.of_str("123456789") == 3421780262.U32
expect Bytes.hex_bytes(sample) == "00017f80feff00"
    and Bytes.hex_bytes_upper(sample) == "00017F80FEFF00"
    and Bytes.from_hex("00017f80feff00") == Ok(sample)
    and Bytes.from_hex("") == Ok(empty_bytes)

# Constant-time equality across identical, single-bit differing, and mismatched-length slices.
expect Bytes.constant_time_eq(empty_bytes, empty_bytes)
    and Bytes.constant_time_eq(sample, [0, 1, 127, 128, 254, 255, 0])
    and !Bytes.constant_time_eq(sample, [1, 1, 127, 128, 254, 255, 0])
    and !Bytes.constant_time_eq(sample, [0, 1, 127, 128, 254, 255, 1])
    and !Bytes.constant_time_eq(sample, [0, 1, 127, 128, 254, 255])

# BLAKE3 streaming generator parity with hash_bytes at block boundary lengths.
seq_byte : U64 -> U8
seq_byte = |i| (i % 251).to_u8_wrap()

expect {
    len = 64.U64
    buf = List.map_with_index(List.repeat(0.U8, len), |_, i| seq_byte(i))
    Blake3.hash_bytes(buf) == Blake3.hash(len, seq_byte)
}
