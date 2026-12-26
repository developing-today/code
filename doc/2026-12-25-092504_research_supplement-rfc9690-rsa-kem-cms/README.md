# Research Supplement: IETF RFC 9690 - Use of the RSA-KEM Algorithm in the Cryptographic Message Syntax (CMS)

- **Batch / Track / Cells**: `21513-b673` | Track I | `I889-I891`
- **Primary Source**: [IETF RFC 9690](https://www.rfc-editor.org/info/rfc9690/) (Proposed Standard, February 2025, DOI `10.17487/RFC9690`)
- **Authors / WG**: R. Housley (Vigil Security), S. Turner (sn3rd); LAMPS Working Group, Security Area
- **Obsoletes**: RFC 5990 | **Related Specifications**: RFC 9629 (CMS KEMRecipientInfo), RFC 5652 (CMS), RFC 3394 (AES Key Wrap), ISO/IEC 18033-2 Clause 11.5
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Why RSA-KEM Replaces PKCS #1 v1.5 Key Transport

IETF RFC 9690 obsoletes RFC 5990 and defines conventions for using the RSA Key Encapsulation Mechanism (RSA-KEM, ISO/IEC 18033-2) both as a standalone KEM (`KeyGen`, `Encapsulate`, `Decapsulate`) and inside CMS `EnvelopedData`, `AuthenticatedData`, and `AuthEnvelopedData` via `KEMRecipientInfo` (RFC 9629).

Unlike RSA PKCS #1 v1.5 key transport, RSA-KEM uses no structured padding:

1. `Encapsulate(pk)` draws a uniform random integer `z` in `[0, n-1]`, computes `c = z^e mod n` (`ct = IntegerToString(c, nLen)`), and derives `SS = KDF(Z, ssLen)`.
2. In CMS `KEMRecipientInfo`, a key-encryption key `KEK = KDF(SS, kekLength, CMSORIforKEMOtherInfo)` wraps the content key `WK = WRAP(KEK, CEK)`.
3. Because `z` is unstructured and independent of the content key, RSA-KEM avoids Bleichenbacher chosen-ciphertext padding oracles and achieves a tight security proof in the random oracle model while decoupling key length from RSA modulus size.

## 2. Key Changes from RFC 5990 and MTI Baseline

- **Separate Fields via `KEMRecipientInfo`**: Replaces RFC 5990's concatenated `KeyTransRecipientInfo` encrypted key `EK = (C || WK)` with separate `kemct` (`ct`) and `encryptedKey` (`WK`) fields, using `version = 0` and `kem = id-kem-rsa` (`1.0.18033.2.2.4`).
- **Mandatory-to-Implement (MTI)**: Implementations MUST support `KDF3` (ANS X9.44: `Hash(D || Z || otherInfo)`) with `SHA-256` and `AES-Wrap-128` (RFC 3394). `SHA-1`, `3DES`, and `Camellia` remain in the ASN.1 module only for backward compatibility; `SHA-1` MUST NOT be used.
- **Certificate & Key Separation**: Public keys restricted to RSA-KEM use `id-rsa-kem-spki` (alias for `id-alg-rsa-kem`, `1.2.840.113549.1.9.16.3.14`) with `parameters` preferably absent (implying `KDF3` + `SHA-256`) and `keyUsage` containing **only** `keyEncipherment`. An RSA key pair used for RSA-KEM SHOULD NOT be reused for digital signatures or other encryption schemes.
- **IANA Allocations**: Module OID `id-mod-cms-rsa-kem-2023` (`1.2.840.113549.1.9.16.0.79`) and updated `id-alg-rsa-kem` (`14`) registry note referencing `id-rsa-kem-spki`.

## 3. Side-Channel and Validation Invariants

- **Strict Range & Length Checks**: Recipients MUST verify `len(ct) == nLen` and `0 <= c < n` before private-key exponentiation, returning `"decryption error"` on failure.
- **Constant-Time Hygiene**: `IntegerToString(z, nLen)` and `Decapsulate()` MUST NOT leak timing or side-channel information about `z` or `Z`, MUST NEVER use `z` directly as a key, and MUST securely zeroize intermediate buffers.
- **Test Vectors**: Appendix D provides a complete 3072-bit RSA-KEM + `KDF3(SHA-256)` + `AES-128-KEYWRAP` + `AES-128-CBC` CMS `EnvelopedData` test vector (`"Hello, world!"`).

### Relevance to `developing-today/code`

- Provides a clean, post-padding-oracle hybrid encryption contract (`KEMRecipientInfo` separating `kemct` from `encryptedKey`, mandatory domain-separated `otherInfo` binding KEK algorithm and length, strict key-usage isolation, and full hex test vectors in Appendix D).
