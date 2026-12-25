# RFC 3394: Advanced Encryption Standard (AES) Key Wrap Algorithm

- **Track / Cells**: Track B (`B418`-`B420`)
- **Batch**: `21513-b315` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc3394/>
- **Companion Reference**: <https://www.rfc-editor.org/info/rfc5649/>

## 1. Scope and Block Structure

RFC 3394 (J. Schaad and R. Housley, September 2002) specifies the NIST AES Key Wrap algorithm for protecting cryptographic key material (or other fixed-multiple-of-64-bit values such as RNG seeds) using an AES Key-Encryption Key (KEK):

- **Supported KEK sizes**: Any standard AES key size -- 128-bit, 192-bit, or 256-bit.
- **Plaintext granularity**: Input key data is parsed into `n` 64-bit blocks `{P[1], P[2], ..., P[n]}` (with `n >= 2` for standard 128/192/256-bit keys; no upper bound on `n`). Output ciphertext consists of `n + 1` 64-bit blocks `{C[0], C[1], ..., C[n]}`, adding exactly 64 bits (8 octets) of integrity overhead.
- **Arbitrary-length inputs**: RFC 3394 requires plaintext lengths to be a multiple of 64 bits; unaligned key material requires AES Key Wrap with Padding (RFC 5649).

## 2. Key Wrap and Key Unwrap Algorithms

Using index notation (in-place register updates over `6 * n` AES invocations):

1. **Key Wrap (Section 2.2.1)**:
   - Initialize 64-bit integrity register `A = IV` (default `0xA6A6A6A6A6A6A6A6`) and `R[i] = P[i]` for `i = 1..n`.
   - For `j = 0..5` and `i = 1..n`: compute `B = AES(K, A | R[i])`, set `t = (n * j) + i`, update `A = MSB(64, B) ^ t`, and `R[i] = LSB(64, B)`.
   - Output `C[0] = A` and `C[i] = R[i]` for `i = 1..n`.
2. **Key Unwrap (Section 2.2.2)**:
   - Initialize `A = C[0]` and `R[i] = C[i]` for `i = 1..n`.
   - For `j = 5..0` and `i = n..1`: set `t = (n * j) + i`, compute `B = AES^-1(K, (A ^ t) | R[i])`, update `A = MSB(64, B)` and `R[i] = LSB(64, B)`.
   - Verify `A` against the expected IV (`0xA6A6A6A6A6A6A6A6` by default).

## 3. Integrity Verification and Error-Handling Invariants

- **Default IV (`0xA6A6A6A6A6A6A6A6`)**: Provides a 64-bit integrity check (a `2^-64` false-acceptance probability for corrupted ciphertext).
- **Mandatory fail-closed unwrap**: If unwrapping yields any value of `A` other than the expected IV, the implementation **MUST** return an error and **MUST NOT** release any recovered plaintext blocks `R[1..n]`.
- **Constant-time IV comparison**: Implementations should compare the recovered 64-bit `A` register in constant time and zeroize intermediate buffers `R[1..n]` on integrity failure.

## 4. Relevance to Spec-Gen and Cryptographic Conformance

RFC 3394 Section 4 provides six canonical test vectors covering 128/192/256-bit KEKs wrapping 128/192/256-bit key data:

- Protocol and KMS specs should verify exact 64-bit block-multiple preconditions, 6-round counter indexing (`t = n * j + i`, big-endian 64-bit XOR into `A`), and fail-closed zeroization on single-bit ciphertext tampering.
- Implementations supporting non-64-bit-aligned inputs should explicitly distinguish RFC 3394 (`0xA6A6A6A6A6A6A6A6`) from RFC 5649 (`0xA65959A6 || MLI`) to prevent cross-mode confusion.
