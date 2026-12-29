# RFC 8017 -- PKCS #1: RSA Cryptography Specifications Version 2.2

- **Track / Cells**: Track B (`B442`, `B443`, `B444`)
- **Batch**: `21513-b333` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8017/
- **Authors**: K. Moriarty, B. Kaliski, J. Jonsson, and A. Rusch (Informational, November 2016; obsoletes RFC 3447)

## 1. Key Representations

RFC 8017 defines two mathematical representations for an RSA private key (Section 3.2):

1. **Modulus-exponent pair `(n, d)`**: Positive modulus `n` and private exponent `d`.
2. **Chinese Remainder Theorem (CRT) quintuple `(p, q, dP, dQ, qInv)` with optional multi-prime triplets `(r_i, d_i, t_i)`**: For `u > 2` prime factors, each additional CRT exponent satisfies `e * d_i == 1 (mod (r_i - 1))` and each CRT coefficient satisfies `R_i * t_i == 1 (mod r_i)` where `R_i = r_1 * ... * r_(i-1)`. CRT computation accelerates both decryption (`RSADP`) and signing (`RSASP1`) by recombining modular results across prime factors.

## 2. Conversion and Cryptographic Primitives

- **`I2OSP(x, xLen)` / `OS2IP(X)` (Section 4)**: Big-endian conversions between nonnegative integers and fixed-length octet strings (`I2OSP` rejects `x >= 256^xLen`).
- **`RSAEP` / `RSADP` (Section 5.1)** and **`RSASP1` / `RSAVP1` (Section 5.2)**: Raw modular exponentiation primitives over `0 <= m < n` and `0 <= c, s < n`, which must never be exposed directly without a padding/encoding scheme.

## 3. Recommended Encryption and Signature Schemes

- **`RSAES-OAEP` (Section 7.1)**: Parameterized by a hash function and mask generation function (typically MGF1). Encodes `DB = lHash || PS || 0x01 || M` (where `lHash = Hash(L)` and `L` defaults to the empty octet string), masks `DB` with a random `hLen`-byte seed, and converts via `OS2IP` before `RSAEP`. Preferred over legacy `RSAES-PKCS1-v1_5` because it resists chosen-ciphertext padding-oracle attacks.
- **`RSASSA-PSS` (Section 8.1)**: Probabilistic signature scheme using `EMSA-PSS-ENCODE` / `EMSA-PSS-VERIFY` with configurable hash, MGF, and salt length. Preferred over `RSASSA-PKCS1-v1_5` for new applications due to stronger provable security reductions.

## 4. Implementation Security Invariants

1. Fix the hash function and mask generation function per RSA key; do not reuse the same key across unrelated encryption and signature schemes.
2. Perform constant-time padding validation in `RSAES-OAEP` decryption and return a single indistinguishable decryption error regardless of which structural check failed.
3. Validate CRT parameters and apply blinding during `RSADP` and `RSASP1` to defend against fault-injection and timing side channels.
