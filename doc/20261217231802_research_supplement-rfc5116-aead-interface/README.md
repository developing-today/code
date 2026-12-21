# RFC 5116: An Interface and Algorithms for Authenticated Encryption (AEAD)

- **Batch**: `21513-b320` (`code-producer-seat`)
- **Track / Cells**: Track B (`B424`-`B426`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc5116 (D. McGrew, Standards Track, January 2008)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Unified AEAD Interface

RFC 5116 defines a uniform application interface for Authenticated Encryption with Associated Data (AEAD), decoupling protocol logic from algorithm-specific formatting details and promoting reuse of cryptographic implementations.

### Authenticated Encryption Inputs

The encryption operation takes four octet-string inputs:

1. **Key `K`**: A uniformly random or pseudorandom symmetric cryptographic key.
2. **Nonce `N`**: A distinct per-invocation value under key `K`.
3. **Plaintext `P`**: Data to be encrypted and integrity-protected (length MAY be zero octets).
4. **Associated Data `A`**: Additional data to be authenticated but not encrypted (length MAY be zero octets).

The output is a single ciphertext octet string `C` (which includes the authentication tag; length MAY be zero octets for certain schemes). Authenticated decryption takes `(K, N, C, A)` and returns either the verified plaintext `P` or a distinct `FAIL` indication if integrity verification fails.

## 2. Nonce Length and Partially Implicit Nonce Formation

- **Recommended length**: Applications SHOULD use **12-octet (96-bit)** nonces to maximize interoperability across AEAD algorithms.
- **Partially implicit nonces (Section 3.2.1)**: When part of the nonce is inferred rather than transmitted on the wire, RFC 5116 recommends splitting the Fixed field into a **Fixed-Common** sub-field and a **Fixed-Distinct** sub-field alongside a **Counter** field:
  - `Fixed-Common` is shared across nonces and MAY be implicit.
  - `Fixed-Distinct` MUST be distinct for each device encrypting under a shared key `K`, and MUST appear in the explicit part of the nonce.
  - `Counter` MUST appear in the explicit part of the nonce so receivers can unambiguously reconstruct the full nonce.

## 3. Standardized AEAD Algorithms (Section 5)

RFC 5116 defines four concrete AEAD algorithms (two AES-GCM, two AES-CCM):

| Algorithm          | Key Length (`K_LEN`) | Underlying Mode |
| ------------------ | -------------------- | --------------- |
| `AEAD_AES_128_GCM` | 16 octets (128 bits) | AES-128 GCM     |
| `AEAD_AES_256_GCM` | 32 octets (256 bits) | AES-256 GCM     |
| `AEAD_AES_128_CCM` | 16 octets (128 bits) | AES-128 CCM     |
| `AEAD_AES_256_CCM` | 32 octets (256 bits) | AES-256 CCM     |

### Nonce Reuse Hazard

Under AES-GCM and AES-CCM, reusing a `(K, N)` pair breaks confidentiality and, in AES-GCM, exposes the GHASH authentication subkey -- making subsequent ciphertext forgeries trivial.

## 4. Verification Checklist (Static Audit)

- Confirm the four AEAD encryption inputs (`K`, `N`, `P`, `A`) and allowance for zero-length `P` and `A`.
- Confirm 12-octet recommended nonce length and `Fixed-Common` / `Fixed-Distinct` / `Counter` rules for partially implicit nonces.
- Confirm all four Section 5 algorithms (`AEAD_AES_128_GCM`, `AEAD_AES_256_GCM`, `AEAD_AES_128_CCM`, `AEAD_AES_256_CCM`) and nonce-reuse forgery risk.
