# Research Supplement: RFC 2104 -- HMAC: Keyed-Hashing for Message Authentication

- **Track / Cells**: Track B (`B433`-`B435`)
- **Batch**: `21513-b327`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 2104 -- HMAC: Keyed-Hashing for Message Authentication (H. Krawczyk, M. Bellare, R. Canetti, February 1997)](https://www.rfc-editor.org/info/rfc2104/)

## 1. Construction Over Iterative Hash Functions (Section 2)

RFC 2104 defines **HMAC** as a Message Authentication Code (MAC) built on top of any iterative cryptographic hash function `H` (which processes input in blocks of byte-length `B`, producing outputs of byte-length `L`) and a shared MAC key `K`.

The construction uses two fixed padding constants of length `B` bytes (64 bytes for 512-bit-block hashes like SHA-256 and MD5):

- `ipad`: the byte `0x36` repeated `B` times (64 times for 64-byte block hashes).
- `opad`: the byte `0x5c` repeated `B` times (64 times for 64-byte block hashes).

HMAC computes a two-pass nested hash:

```text
HMAC(K, text) = H((K' XOR opad) || H((K' XOR ipad) || text))
```

where `K'` is the key normalized to `B` bytes.

## 2. Key Length Rules (Section 3)

- **Arbitrary Key Lengths**: HMAC accepts keys of any length.
- **Keys Longer Than `B` Bytes**: Keys longer than the hash block size `B` are **first hashed using `H`**, and the resulting `L`-byte digest is zero-padded to `B` bytes to form `K'`.
- **Keys Shorter Than `L` Bytes**: Keys shorter than the hash output length `L` are **strongly discouraged**, because shorter keys directly reduce the security strength of the MAC.

## 3. Output Truncation (Section 5)

RFC 2104 permits truncating the HMAC output to `t` leftmost bits (denoted `HMAC-H-t`), subject to minimum security bounds:

- Truncation must not go below **80 bits** (and at least half the hash output length `L/2`).
- When no `t` parameter is specified (e.g., `HMAC-SHA256`), the full `L`-byte output is used.

## 4. Engineering Takeaways

1. **Constant-Time Verification**: Always compare computed and received HMAC tags in constant time to prevent timing side-channel leaks.
2. **Precompute Inner/Outer States**: Because `K' XOR ipad` and `K' XOR opad` are fixed for a given key, high-throughput implementations can precompute the initial hash compression states for both pads.
3. **Key Hygiene**: Provision keys of at least `L` bytes generated from a cryptographically strong random source (per RFC 4086), and never reuse raw MAC keys across unrelated protocol domains without explicit domain separation.
