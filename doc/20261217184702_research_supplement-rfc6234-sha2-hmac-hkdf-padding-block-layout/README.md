# RFC 6234: US Secure Hash Algorithms (SHA-224/256/384/512, HMAC-SHA, and HKDF)

- **Batch**: `21513-b311` (`Track B`, cells `B412`-`B414`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc6234.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Algorithm Family

RFC 6234 (May 2011, D. Eastlake and T. Hansen) specifies the US Secure Hash Algorithm family -- SHA-224, SHA-256, SHA-384, and SHA-512 -- alongside SHA-based HMAC and HMAC-based Extract-and-Expand Key Derivation Function (HKDF, aligned with RFC 5869), including reference C implementations (`sha.h`, `usha.c`, `sha384-512.c`).

## 2. Word Sizes, Endianness, and Block Geometry

All multi-word values and message blocks follow **big-endian** convention (most significant word in the leftmost position):

- **SHA-224 and SHA-256**: Operate on **32-bit words** (8 hex digits) and **512-bit blocks** parsed as sixteen 32-bit words (`M(i)0` through `M(i)15`). Internal state consists of eight 32-bit words (`H(i)0` through `H(i)7`) with modular addition performed modulo 2^32.
- **SHA-384 and SHA-512**: Operate on **64-bit words** (16 hex digits) and **1024-bit blocks**. Final SHA-512 output concatenates all eight 64-bit state words (`H(N)0` through `H(N)7`), whereas SHA-384 truncates the output to the first six 64-bit words (`H(N)0` through `H(N)5`) using distinct initialization vectors.

## 3. Message Padding and Parsing Rules

Input data is treated as an arbitrary bit string of length `L` and padded to an exact multiple of the algorithm's block size before compression:

- **SHA-224 / SHA-256 (`L < 2^64`)**:
  1. Append a single `1` bit to the right of the message.
  2. Append `K` zero bits, where `K` is the smallest non-negative integer satisfying `(L + 1 + K) mod 512 = 448`.
  3. Append the 64-bit big-endian binary encoding of the original bit length `L`, yielding a total length that is a multiple of 512 bits.
- **SHA-384 / SHA-512 (`L < 2^128`)**: Follow the analogous construction over 1024-bit blocks with a 128-bit big-endian length trailer (`(L + 1 + K) mod 1024 = 896`).

## 4. HMAC-SHA and HKDF Integration

RFC 6234 pairs the hash primitives with HMAC and HKDF (RFC 5869) extract-and-expand derivation from initial keying material:

- **Extract**: Produces a fixed-length pseudorandom key (`prk`) from salt and input keying material using HMAC-SHA.
- **Expand**: Derives one or more cryptographically strong output keys from the `prk` and optional context info. RFC 6234 also provides combined single-call interfaces for fixed-length inputs alongside streaming update/final APIs.

## 5. Operational Invariants for Spec-Gen Tooling

- Enforce explicit big-endian serialization for length trailers and digest word output; host-endian casts break interoperability on little-endian architectures.
- Never conflate SHA-224/SHA-384 with naive truncations of SHA-256/SHA-512; each uses distinct initial hash values (`H(0)`) defined in RFC 6234 Section 6.
