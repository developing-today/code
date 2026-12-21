# id-hash

Pure Roc hashes and checksums with no imports: MD5 (RFC 1321), SHA-1 and SHA-256 (FIPS 180-4), BLAKE3 with its default 32-byte output, and CRC-32 as zlib computes it. Each module carries its published test vectors as `expect`s; run them with `roc test packages/id-hash/package.roc`.

| Module | Function | Returns |
| --- | --- | --- |
| `Md5` | `hash_bytes : List(U8) -> Str` | 32 lowercase hex digits |
| `Sha1` | `hash_bytes : List(U8) -> Str` | 40 lowercase hex digits |
| `Sha256` | `hash_bytes : List(U8) -> Str` | 64 lowercase hex digits |
| `Blake3` | `hash_bytes : List(U8) -> Str`, `hash : U64, (U64 -> U8) -> Str` | 64 lowercase hex digits |
| `Crc32` | `of_bytes : List(U8) -> U32`, `of_str : Str -> U32`, `hex_upper : List(U8) -> Str` | check value or 8 uppercase hex digits |

`Blake3.hash` reads each byte through a function, so a large generated input never has to exist as one list. MD5 and SHA-1 are broken for collisions and CRC-32 is a checksum for accidental damage: use SHA-256 or BLAKE3 where tampering matters. The BLAKE3 compression rounds are unrolled by a generator; the hashes run on 32-bit words with wrapping arithmetic and no floating point.
