# RFC 8619: Algorithm Identifiers for HKDF with SHA-256, SHA-384, and SHA-512

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track B (`B379`-`B381`), Batch `21513-b286`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8619/
- **Secondary Source**: https://www.iana.org/assignments/smi-numbers

## 1. Scope & Standards Context

RFC 8619 (Standards Track, June 2019, R. Housley) assigns ASN.1 `AlgorithmIdentifier` Object Identifiers (OIDs) for the HMAC-based Extract-and-Expand Key Derivation Function (**HKDF**, `RFC 5869`) paired with the three standard SHA-2 one-way hash functions specified in NIST FIPS PUB 180-4 (`SHS`): **SHA-256**, **SHA-384**, and **SHA-512**.

## 2. Assigned Object Identifiers & ASN.1 Module

All three algorithm OIDs are registered under the IANA _SMI Security for S/MIME Algorithms_ arc (`1.2.840.113549.1.9.16.3`):

| Identifier                | Underlying Hash | OID                          |
| ------------------------- | --------------- | ---------------------------- |
| `id-alg-hkdf-with-sha256` | SHA-256         | `1.2.840.113549.1.9.16.3.28` |
| `id-alg-hkdf-with-sha384` | SHA-384         | `1.2.840.113549.1.9.16.3.29` |
| `id-alg-hkdf-with-sha512` | SHA-512         | `1.2.840.113549.1.9.16.3.30` |

Additionally, Section 5 assigns the ASN.1 module OID under `1.2.840.113549.1.9.16.0`:

- `id-mod-hkdf-oid-2019`: `1.2.840.113549.1.9.16.0.68`

### Normative Parameter Constraint

Because the digest algorithm is fixed by the OID itself (as reflected in fixed-digest APIs such as OpenSSL `HKDF-SHA256` / `HKDF-SHA384` / `HKDF-SHA512`), the `parameters` field of the ASN.1 `AlgorithmIdentifier` **MUST be absent** (never encoded as ASN.1 `NULL`).

## 3. Downstream Protocol Usage (CMS & Post-Quantum KEMs)

RFC 8619 OIDs are widely referenced as the standard KDF identifiers in modern ASN.1 cryptographic protocols, notably:

- **CMS `KEMRecipientInfo` (`RFC 9629`)**: Identifies the HKDF-SHA2 instantiation used to derive a key-encryption key (KEK) from a KEM shared keying value and DER-encoded `CMSORIforKEMOtherInfo`.
- **Security-level pairing**: Post-quantum CMS profiles (such as ML-KEM / Kyber with AES Key Wrap) match `id-alg-hkdf-with-sha256` to 128-bit security levels (`aes128-Wrap`), `id-alg-hkdf-with-sha384` to 192-bit levels (`aes192-Wrap`), and `id-alg-hkdf-with-sha512` to 256-bit levels (`aes256-Wrap`).

## 4. Operational & Spec-Gen Takeaways

- **Reject explicit `NULL` parameters**: ASN.1 encoders and parsers for `1.2.840.113549.1.9.16.3.28`-`30` must enforce absent `AlgorithmIdentifier.parameters` to maintain strict DER interoperability.
- **Fixed-digest binding**: Libraries wrapping these OIDs should prevent callers from overriding the digest parameter on a fixed-digest HKDF context.
