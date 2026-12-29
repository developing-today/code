# Strictly additive RFC/FIPS vector, HMAC-SHA256, and padding boundary tests for id-hash (Refs #5199).
import hashes.Bytes
import hashes.Md5
import hashes.Sha1
import hashes.Sha256

ShaMd5Edge0716z := {}.{}

# RFC 1321 MD5 empty and "abc" vectors with raw-byte hex parity.
expect {
    empty_hex = Md5.hash_str("")
    abc_hex = Md5.hash_str("abc")
    abc_raw = Md5.digest_raw(Str.to_utf8("abc"))
    empty_hex == "d41d8cd98f00b204e9800998ecf8427e"
        and abc_hex == "900150983cd24fb0d6963f7d28e17f72"
        and List.len(abc_raw) == 16
        and Bytes.hex_bytes(abc_raw) == abc_hex
}

# FIPS 180-4 SHA-1 empty and "abc" vectors with raw-byte hex parity.
expect {
    empty_hex = Sha1.hash_str("")
    abc_hex = Sha1.hash_str("abc")
    abc_raw = Sha1.digest_raw(Str.to_utf8("abc"))
    empty_hex == "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        and abc_hex == "a9993e364706816aba3e25717850c26c9cd0d89d"
        and List.len(abc_raw) == 20
        and Bytes.hex_bytes(abc_raw) == abc_hex
}

# FIPS 180-4 SHA-256 constants, empty/"abc" vectors, and RFC 4231 Test Case 2 HMAC-SHA256.
expect {
    expected_mac = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    key = Str.to_utf8("Jefe")
    msg = Str.to_utf8("what do ya want for nothing?")
    mac_raw = Sha256.hmac_str_bytes("Jefe", "what do ya want for nothing?")
    Sha256.digest_len == 32
        and Sha256.block_len == 64
        and Sha256.hash_str("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        and Sha256.hash_str("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        and Bytes.hex_bytes(Sha256.digest_str("abc")) == Sha256.hash_str("abc")
        and Sha256.hmac_str("Jefe", "what do ya want for nothing?") == expected_mac
        and List.len(mac_raw) == 32
        and Sha256.verify_hmac_hex(key, msg, expected_mac)
        and Sha256.verify_hmac_bytes(key, msg, mac_raw)
        and !Sha256.verify_hmac_hex(key, msg, "0000000000000000000000000000000000000000000000000000000000000000")
}

# Merkle-Damgard padding boundary lengths (0, 55, 56, 63, 64 bytes) in Big and Little endianness.
expect {
    p0 = List.len(Bytes.pad([], Big))
    p55 = List.len(Bytes.pad(List.repeat(97.U8, 55), Big))
    p56 = List.len(Bytes.pad(List.repeat(97.U8, 56), Big))
    p63 = List.len(Bytes.pad(List.repeat(97.U8, 63), Little))
    p64 = List.len(Bytes.pad(List.repeat(97.U8, 64), Little))
    p0 == 64 and p55 == 64 and p56 == 128 and p63 == 128 and p64 == 128
}
