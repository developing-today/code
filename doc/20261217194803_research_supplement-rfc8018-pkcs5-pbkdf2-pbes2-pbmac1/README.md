# RFC 8018 (PKCS #5 v2.1): PBKDF2, PBES2, and PBMAC1 Specification

- **Batch**: `21513-b313` (`Track B`, cells `B415`-`B417`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc8018.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Core Parameters

RFC 8018 (January 2017, PKCS #5 v2.1) standardizes password-based key derivation, encryption, and message authentication schemes. Every scheme relies on two hardening parameters:

- **Salt (`S`)**: A random octet string (at least 64 bits / 8 octets) combined with the password to defeat precomputed lookup tables and ensure the same password yields distinct derived keys (`2^64` possible keys per password for an 8-octet salt).
- **Iteration Count (`c`)**: Positive integer specifying the number of repeated pseudorandom iterations, linearly increasing offline brute-force cost (minimum 1,000 in legacy guidance; modern deployments select substantially higher counts tuned to hardware latency budgets).

## 2. Key Derivation Functions (PBKDF1 vs. PBKDF2)

- **PBKDF1 (Legacy)**: Applies an underlying hash function `c` times (`T_1 = Hash(P || S)`, ..., `T_c = Hash(T_{c-1})`) and truncates to `dkLen` octets (capped by the hash digest length). Retained only for backward compatibility.
- **PBKDF2 (Recommended)**: Uses a keyed pseudorandom function (`PRF`, typically `HMAC-SHA-256` or `HMAC-SHA-512`) to derive keys of effectively arbitrary length `dkLen` (`DK = PBKDF2(P, S, c, dkLen)`), independent of a single hash block output size.

## 3. Password-Based Encryption (PBES2) and MAC (PBMAC1)

- **PBES2**: Separates key derivation from symmetric encryption. Encryption selects salt `S`, iteration count `c`, and key length `dkLen`, runs `DK = KDF(P, S, c, dkLen)` (typically PBKDF2), and encrypts message `M` with the configured underlying cipher (such as AES-CBC or AES-GCM) using `DK`. Decryption reconstructs `DK` from the serialized algorithm parameters and decrypts `C`.
- **PBMAC1**: Analogously derives `DK = KDF(P, S, c, dkLen)` and applies an underlying message authentication scheme (such as HMAC) to `M` to emit tag `T`, conveying `S`, `c`, `dkLen`, and algorithm identifiers in an ASN.1 `AlgorithmIdentifier`.

## 4. ASN.1 `PBKDF2-params` Structure

`PBKDF2-params` encodes:

- `salt`: Either an explicit `OCTET STRING` or an `AlgorithmIdentifier` (`PBKDF2-SaltSources`).
- `iterationCount`: Positive integer `c` (implementations should enforce sensible lower and upper bounds to prevent DoS from maliciously huge counts).
- `keyLength`: Optional octet length `dkLen` (often omitted when implied by a fixed-key-size cipher in PBES2, but required for variable-key-size schemes like PBMAC1).
- `prf`: `AlgorithmIdentifier` naming the underlying PRF.

## 5. Operational Invariants for Spec-Gen Tooling

- Reject PBKDF1 and PBES1 in newly generated key-wrapping or storage formats; require PBKDF2 with HMAC-SHA-256/512 (or memory-hard KDFs like Argon2id where not bound to PKCS #5).
- Always enforce both a minimum iteration floor on encoders and a maximum iteration ceiling on decoders parsing untrusted `PBKDF2-params`.
