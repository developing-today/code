# RFC 9858: Additional Parameter Sets for HSS/LMS Hash-Based Signatures

- **RFC**: [RFC 9858](https://www.rfc-editor.org/info/rfc9858/)
- **Status**: Informational (IRTF / CFRG Consensus; compatible with NIST SP 800-208)
- **Published**: October 2025
- **Research Group / Stream**: CFRG (Crypto Forum Research Group) / IRTF
- **Authors**: S. Fluhrer, Q. Dang
- **Extends**: RFC 8554
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track G, G940-G942)

## 1. Overview and Hash Function Definitions (Sections 1-2)

RFC 9858 extends the Hierarchical Signature System / Leighton-Micali Signature
(HSS/LMS, RFC 8554) stateful hash-based signature scheme with three additional
hash functions to reduce signature size by 35-40% (via 192-bit outputs) and
provide cryptographic diversity (via SHAKE256):

- **`SHA-256/192`** (Section 2.1): Standard SHA-256 (FIPS 180-4) using the same
  IV, truncated by omitting the final 64 bits (24-byte output).
  - Test vector: `SHA-256/192("abc") = ba7816bf 8f01cfea 414140de 5dae2223 b00361a3 96177a9c`.
- **`SHAKE256/256`** (Section 2.2): First 256 bits (32 bytes) of SHAKE256 XOF
  (FIPS 202).
- **`SHAKE256/192`** (Section 2.3): First 192 bits (24 bytes) of SHAKE256 XOF
  (FIPS 202).
- **Why SHAKE256 (not SHAKE128, Section 8.1)**: SHAKE128 has a lower preimage
  resistance upper bound due to internal permutation invertibility; SHAKE256
  preserves strong preimage resistance.
- **Fixed vs. Shrunk Fields**: The per-message randomizer `C` shrinks from 32
  bytes to 24 bytes for `N24`/`M24` parameter sets, while the Merkle tree
  identifier `I` remains **16 bytes** across all parameter sets.

## 2. Additional LM-OTS Parameter Sets (Section 3, IANA LM-OTS Signatures)

| Parameter Set Name    | Hash `H`     | `n` | `w` | `p` | `ls` | IANA `id`    |
| --------------------- | ------------ | --- | --- | --- | ---- | ------------ |
| `LMOTS_SHA256_N24_W1` | SHA-256/192  | 24  | 1   | 200 | 8    | `0x00000005` |
| `LMOTS_SHA256_N24_W2` | SHA-256/192  | 24  | 2   | 101 | 6    | `0x00000006` |
| `LMOTS_SHA256_N24_W4` | SHA-256/192  | 24  | 4   | 51  | 4    | `0x00000007` |
| `LMOTS_SHA256_N24_W8` | SHA-256/192  | 24  | 8   | 26  | 0    | `0x00000008` |
| `LMOTS_SHAKE_N32_W1`  | SHAKE256/256 | 32  | 1   | 265 | 7    | `0x00000009` |
| `LMOTS_SHAKE_N32_W2`  | SHAKE256/256 | 32  | 2   | 133 | 6    | `0x0000000A` |
| `LMOTS_SHAKE_N32_W4`  | SHAKE256/256 | 32  | 4   | 67  | 4    | `0x0000000B` |
| `LMOTS_SHAKE_N32_W8`  | SHAKE256/256 | 32  | 8   | 34  | 0    | `0x0000000C` |
| `LMOTS_SHAKE_N24_W1`  | SHAKE256/192 | 24  | 1   | 200 | 8    | `0x0000000D` |
| `LMOTS_SHAKE_N24_W2`  | SHAKE256/192 | 24  | 2   | 101 | 6    | `0x0000000E` |
| `LMOTS_SHAKE_N24_W4`  | SHAKE256/192 | 24  | 4   | 51  | 4    | `0x0000000F` |
| `LMOTS_SHAKE_N24_W8`  | SHAKE256/192 | 24  | 8   | 26  | 0    | `0x00000010` |

## 3. Additional LMS Parameter Sets (Section 4, IANA LMS Registry)

- **`SHA-256/192` (`m=24`)**: `LMS_SHA256_M24_H5` (`0x0000000A`), `H10`
  (`0x0000000B`), `H15` (`0x0000000C`), `H20` (`0x0000000D`), `H25`
  (`0x0000000E`).
- **`SHAKE256/256` (`m=32`)**: `LMS_SHAKE_M32_H5` (`0x0000000F`), `H10`
  (`0x00000010`), `H15` (`0x00000011`), `H20` (`0x00000012`), `H25`
  (`0x00000013`).
- **`SHAKE256/192` (`m=24`)**: `LMS_SHAKE_M24_H5` (`0x00000014`), `H10`
  (`0x00000015`), `H15` (`0x00000016`), `H20` (`0x00000017`), `H25`
  (`0x00000018`).

## 4. Size, Performance, and Security Analysis (Sections 6-8)

- **Signature Size Savings (Table 3)**: 192-bit parameter sets consistently
  reduce signature size by **35-40%** (e.g., `h=15, w=8`: 1,616 B -> 1,024 B;
  `h=20, w=4`: 2,832 B -> 1,744 B; two-level `h=20/15, w=8`: 3,444 B -> 2,212 B).
- **Computation Speed**: For `w=8`, Winternitz chains drop from 34 (256-bit) to
  26 (192-bit), yielding ~20% faster SHA-256/192 signing/verification.
- **Security Strength**: In the random oracle model (`8N-1` bits),
  `SHAKE256/256` provides **255-bit** security (AES-256 equivalent) and
  `SHA-256/192` / `SHAKE256/192` provide **191-bit** security (AES-192
  equivalent). Under time-bounded parallel Grover search (`2^t` sequential
  steps, `t <= 96`), breaking 192-bit preimage resistance requires `2^(192-t)`
  total evaluations across `2^(192-2t)` quantum computers.
- **Length Extension & Multi-Target Notes**: SHA-256 length extension is
  inapplicable because initial message hashing is public and internal tree
  hashes are fixed-length. With `2^K` public keys, multi-target security loss
  is bounded by at most `K` bits.
- **Verification Test Vectors (Appendix A)**: Four complete hex test vectors
  are provided (`SHA-256/192` with `H5/W8`, `SHAKE256/192` with `H5/W8`,
  `SHAKE256/256` with `H5/W8`, and `SHA-256/192` with `H20/W4`).
