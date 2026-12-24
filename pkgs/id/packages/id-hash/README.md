# id-hash

Pure Roc hashes and checksums with no imports: MD5 (RFC 1321), SHA-1 and SHA-256 (FIPS 180-4, plus RFC 2104 / RFC 4231 HMAC-SHA256), BLAKE3 with its default 32-byte output, CRC-32 as zlib computes it, and shared `Bytes` helpers. Each module carries its published test vectors as `expect`s; run them with `roc test packages/id-hash/package.roc`.

| Module | Exports | Notes |
| --- | --- | --- |
| `Md5` | `digest_bytes` (`16`), `block_bytes` (`64`), `hash_bytes : List(U8) -> Str`, `hash_str : Str -> Str`, `digest_raw : List(U8) -> List(U8)` | 32 lowercase hex digits or raw 16-byte little-endian digest |
| `Sha1` | `digest_bytes` (`20`), `block_bytes` (`64`), `hash_bytes : List(U8) -> Str`, `hash_str : Str -> Str`, `digest_raw : List(U8) -> List(U8)` | 40 lowercase hex digits or raw 20-byte big-endian digest |
| `Sha256` | `digest_len` (`32`), `block_len` (`64`), `hash_bytes`, `hash_str`, `digest_bytes`, `digest_str`, `hmac_bytes`, `hmac_hex`, `hmac_str`, `hmac_str_bytes`, `verify_hmac_bytes`, `verify_hmac_hex` | 64 lowercase hex digits, raw 32-byte big-endian digests, and RFC 2104 / RFC 4231 HMAC-SHA256 with full-length XOR verification |
| `Blake3` | `digest_len` (`32`), `block_len` (`64`), `chunk_len` (`1024`), `chunks_for_len`, `hash : U64, (U64 -> U8) -> Str`, `hash_bytes`, `hash_str`, `hash_chunks`, `digest : U64, (U64 -> U8) -> List(U8)`, `digest_bytes`, `digest_str`, `verify_hex`, `verify_str_hex` | 64 lowercase hex digits or raw 32-byte little-endian digests, segmented chunk hashing, and full-length XOR hex verification |
| `Crc32` | `init : U32`, `update : U32, List(U8) -> U32`, `finalize : U32 -> U32`, `of_bytes : List(U8) -> U32`, `of_str : Str -> U32`, `hex_upper : List(U8) -> Str`, `hex_upper_str : Str -> Str` | Reflected CRC-32 (polynomial `0xEDB88320`) with streaming `init`/`update`/`finalize` and 8-digit uppercase hex helpers |
| `Bytes` | `pad`, `word_le`, `word_be`, `rotl`, `rotr`, `complement`, `hex_le`, `hex_be`, `hex_upper`, `hex_bytes`, `hex_bytes_upper`, `words_to_bytes_le`, `words_to_bytes_be`, `word_to_bytes_le`, `word_to_bytes_be`, `xor_bytes`, `is_all_zero`, `constant_time_eq`, `constant_time_eq_str` | Shared padding, word packing/unpacking, hex formatting, prefix XOR, and constant-time equality / zero checks |

`Blake3.hash` and `Blake3.digest` read each byte through a function, so a large generated input never has to exist as one list. MD5 and SHA-1 are broken for collisions and CRC-32 is a checksum for accidental damage: use SHA-256 or BLAKE3 where tampering matters. The BLAKE3 compression rounds are unrolled by a generator; the hashes run on 32-bit words with wrapping arithmetic and no floating point.
