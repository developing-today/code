# Track B Supplement (B76-B78): HKDF (RFC 5869) -- Extract-and-Expand Key Derivation & Domain Separation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI, Auth Protocols & Key Management) -- `B76`, `B77`, `B78`
- **Created**: 2026-12-12T11:15:00Z

## 1. Scope & Motivation

Cryptographic protocols (TLS 1.3, HPKE, MLS, WireGuard, Noise) rarely use raw
Diffie-Hellman shared values or master keys directly for encryption and MACs.
Instead, they derive independent, uniformly random subkeys for each direction,
purpose, and epoch. RFC 5869 defines HKDF -- a two-stage HMAC-based
extract-and-expand Key Derivation Function that cleanly separates entropy
concentration from key expansion and context binding.

## 2. Two-Stage Structure & Parameter Roles (`B76`)

| Stage / Parameter                      | Definition (RFC 5869)                                                                                | Security Rule                                                                                                                                  |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| **`HKDF-Extract(salt, IKM) -> PRK`**   | `PRK = HMAC-Hash(salt, IKM)` (outputs `HashLen` octets)                                              | Note argument order: **`salt` is the HMAC key** and `IKM` is the HMAC message! If `salt` is omitted, RFC 5869 sets it to `HashLen` zero octets |
| **`HKDF-Expand(PRK, info, L) -> OKM`** | Iteratively computes `T(i) = HMAC-Hash(PRK, T(i-1) \|\| info \|\| 0x0i)` up to `255 * HashLen` bytes | Expands a uniform `PRK` into one or more cryptographically independent keys of length `L`                                                      |
| **`salt` (Extract input)**             | Optional non-secret random or protocol-specific value                                                | Strengthens extraction of non-uniform `IKM` (e.g., DH outputs) and ensures independent `PRK`s across sessions                                  |
| **`info` (Expand input)**              | Application- and context-specific label (e.g., protocol version, key role, transcript hash)          | Provides strict **domain separation** so deriving an AEAD key vs. a MAC key from the same `PRK` produces independent outputs                   |

Primary references:

- IETF RFC 5869 -- HMAC-based Extract-and-Expand Key Derivation Function (HKDF): https://www.rfc-editor.org/info/rfc5869/

## 3. Common Cryptographic Pitfalls (`B77`)

- **Using HKDF Directly on User Passwords**: HKDF is a fast, single-pass
  HMAC construction designed for high-entropy `IKM` (such as ECDH shared keys
  or CSPRNG master keys), NOT low-entropy human passwords. Password hashing
  requires a memory-hard KDF such as Argon2id or scrypt.
- **Swapping `salt` and `IKM` in `HKDF-Extract`**: Passing `IKM` as the HMAC
  key and `salt` as the message violates RFC 5869 Section 2.1 and breaks
  interoperability with RFC 5869 test vectors.
- **Omitting `info` Labels When Deriving Multiple Subkeys**: Reusing the same
  `PRK` with empty `info` (or colliding prefixes without length delimiting)
  causes key reuse across different algorithms or directions.

## 4. Key-Derivation Guidelines for ID (`B78`)

1. **Always Supply Structured `info` Labels in `HKDF-Expand`**: Include
   protocol name, version, key purpose, and any relevant transcript/entity IDs
   so every derived key is cryptographically domain-separated.
2. **Validate Against RFC 5869 Appendix A Test Vectors**: Test any custom
   wrapper against the official SHA-256 test vectors (including omitted salt
   and multi-block expansion).
3. **Keep Password KDFs Strictly Separate From HKDF**: Use Argon2id for
   passwords; use HKDF-SHA256 only on high-entropy key material.
   | Stage / Parameter | Definition (RFC 5869) | Security Rule |
   | --- | --- | --- |
   | **`HKDF-Extract(salt, IKM) -> PRK`** | `PRK = HMAC-Hash(salt, IKM)` (outputs `HashLen` octets) | Note argument order: **`salt` is the HMAC key** and `IKM` is the HMAC message! If `salt` is omitted, RFC 5869 sets it to `HashLen` zero octets |
   | **`HKDF-Expand(PRK, info, L) -> OKM`** | Iteratively computes `T(i) = HMAC-Hash(PRK, T(i-1) \|\| info \|\| 0x0i)` up to `255 * HashLen` bytes | Expands a uniform `PRK` into one or more cryptographically independent keys of length `L` |
   | **`salt` (Extract input)** | Optional non-secret random or protocol-specific value | Strengthens extraction of non-uniform `IKM` (e.g., DH outputs) and ensures independent `PRK`s across sessions |
   | **`info` (Expand input)** | Application- and context-specific label (e.g., protocol version, key role, transcript hash) | Provides strict **domain separation** so deriving an AEAD key vs. a MAC key from the same `PRK` produces independent outputs |
