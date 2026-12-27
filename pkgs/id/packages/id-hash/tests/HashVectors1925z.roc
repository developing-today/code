import hashes.Blake3
import hashes.Bytes
import hashes.Crc32
import hashes.Md5
import hashes.Sha1
import hashes.Sha256

HashVectors1925z := {}.{}

# MD5 and SHA-1 digest metadata, RFC/FIPS vectors, and raw-byte hex parity.
expect Md5.digest_bytes == 16
    and Md5.block_bytes == 64
    and Sha1.digest_bytes == 20
    and Sha1.block_bytes == 64

expect {
    msg = Str.to_utf8("The quick brown fox jumps over the lazy dog")
    md5_hex = Md5.hash_bytes(msg)
    sha1_hex = Sha1.hash_bytes(msg)
    md5_raw = Md5.digest_raw(msg)
    sha1_raw = Sha1.digest_raw(msg)
    md5_hex == "9e107d9d372bb6826bd81d3542a419d6"
        and Md5.hash_str("The quick brown fox jumps over the lazy dog") == md5_hex
        and List.len(md5_raw) == 16
        and Bytes.hex_bytes(md5_raw) == md5_hex
        and sha1_hex == "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
        and Sha1.hash_str("The quick brown fox jumps over the lazy dog") == sha1_hex
        and List.len(sha1_raw) == 20
        and Bytes.hex_bytes(sha1_raw) == sha1_hex
}

# Bytes: endian word packing/unpacking, 32-bit and 64-bit rotations, XOR cancellation, and hex errors.
expect {
    w32 = 305_419_896.U32
    le32 = Bytes.word_to_bytes_le(w32)
    be32 = Bytes.word_to_bytes_be(w32)
    w64 = 81_985_529_216_486_895.U64
    le64 = Bytes.u64_to_bytes_le(w64)
    be64 = Bytes.u64_to_bytes_be(w64)
    le32 == [120, 86, 52, 18]
        and be32 == [18, 52, 86, 120]
        and Bytes.word_le(le32, 0) == w32
        and Bytes.word_be(be32, 0) == w32
        and Bytes.word64_le(le64, 0) == w64
        and Bytes.word64_be(be64, 0) == w64
        and Bytes.rotr(Bytes.rotl(w32, 13), 13) == w32
        and Bytes.rotr64(Bytes.rotl64(w64, 29), 29) == w64
}

expect {
    a : List(U8)
    a = [0, 17, 170, 255]
    b : List(U8)
    b = [255, 85, 170, 0]
    Bytes.is_all_zero(Bytes.xor_bytes(a, a))
        and !Bytes.is_all_zero(Bytes.xor_bytes(a, b))
        and Bytes.constant_time_eq_str("deadbeef", "deadbeef")
        and !Bytes.constant_time_eq_str("deadbeef", "deadbeee")
        and !Bytes.constant_time_eq_str("deadbeef", "deadbee")
}

expect match (
    Bytes.from_hex("0"),
    Bytes.from_hex("zz"),
    Bytes.from_hex("0g"),
    Bytes.from_hex("a/"),
    Bytes.from_hex("0A1bFf"),
) {
    (Err(InvalidHex), Err(InvalidHex), Err(InvalidHex), Err(InvalidHex), Ok([10, 27, 255])) => Bool.True
    _ => Bool.False
}

# Padding boundary lengths (55, 56, 64, 128 bytes) for SHA-256 and BLAKE3, plus CRC-32 sensitivity.
expect {
    b55 = List.repeat(97.U8, 55)
    b56 = List.repeat(97.U8, 56)
    b64 = List.repeat(97.U8, 64)
    b128 = List.repeat(97.U8, 128)
    s55 = Sha256.hash_bytes(b55)
    s56 = Sha256.hash_bytes(b56)
    s64 = Sha256.hash_bytes(b64)
    s128 = Sha256.hash_bytes(b128)
    k55 = Blake3.hash_bytes(b55)
    k56 = Blake3.hash_bytes(b56)
    k64 = Blake3.hash_bytes(b64)
    k128 = Blake3.hash_bytes(b128)
    List.len(Str.to_utf8(s55)) == 64
        and List.len(Str.to_utf8(s56)) == 64
        and List.len(Str.to_utf8(s64)) == 64
        and List.len(Str.to_utf8(s128)) == 64
        and s55 != s56
        and s56 != s64
        and s64 != s128
        and k55 != k56
        and k56 != k64
        and k64 != k128
        and Crc32.of_bytes(b55) != Crc32.of_bytes(b56)
        and List.len(Str.to_utf8(Crc32.hex_upper(b64))) == 8
}
