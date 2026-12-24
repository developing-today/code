# Research Supplement: RFC 9053 COSE Initial Algorithms

- **Batch**: `21513-b390` (Track B, cells `B517-B519`)
- **Primary Sources**:
  - J. Schaad, "CBOR Object Signing and Encryption (COSE): Initial Algorithms," RFC 9053, August 2022 (<https://www.rfc-editor.org/info/rfc9053/>)
  - IANA COSE Registry: <https://www.iana.org/assignments/cose>

## 1. Scope and Relationship to RFC 9052

RFC 9053 defines the initial cryptographic algorithm suite for CBOR Object Signing and Encryption (COSE, RFC 9052); together, RFC 9052 and RFC 9053 obsolete RFC 8152. Integer algorithm identifiers keep CBOR wire headers compact for constrained environments.

## 2. Core Algorithm Tables

- **ECDSA Signatures (Section 2.1)**: `ES256` (`-7`, SHA-256), `ES384` (`-35`, SHA-384), `ES512` (`-36`, SHA-512), alongside `EdDSA` (Ed25519/Ed448).
- **HMAC (Section 3.1)**: `HMAC 256/64` (`4`, 64-bit tag), `HMAC 256/256` (`5`), `HMAC 384/384` (`6`), `HMAC 512/512` (`7`).
- **AES-CBC-MAC (Section 3.2)**: `AES-MAC 128/64` (`14`), `AES-MAC 256/64` (`15`), `AES-MAC 128/128` (`25`), `AES-MAC 256/128` (`26`).
- **AES-GCM AEAD (Section 4.1)**: `A128GCM` (`1`), `A192GCM` (`2`), `A256GCM` (`3`), each fixing a 96-bit nonce and a 128-bit authentication tag.
- **AES-CCM AEAD (Section 4.2)**: Eight variants (`10`-`13` and `30`-`33`) covering 128/256-bit keys, 64/128-bit tags, and 7-byte (`L=64`) or 13-byte (`L=16`) nonces.

## 3. Mandatory AES-GCM Nonce and Key-Wear Bounds

RFC 9053 specifies strict AES-GCM safety invariants:

1. Every `(key, nonce)` pair MUST be unique per encrypted message.
2. Total encryptions per key MUST NOT exceed `2^32` (NIST SP 800-38D), with TLS 1.3 (RFC 8446) recommending `2^24.5` messages per key.
3. Failed decryptions per key should be bounded at `2^36` (following DTLS 1.3, RFC 9147 Section 4.5.3) to trigger key rollover.
4. Implementations MUST validate that key type, key length, and algorithm match the intended context before encrypting or decrypting.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9053 and IANA COSE URLs resolve.
