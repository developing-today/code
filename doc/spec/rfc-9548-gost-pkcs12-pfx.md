# RFC 9548: Generating Transport Key Containers (PFX) Using the GOST Algorithms

## Document Metadata

| Field               | Value                                                               |
| ------------------- | ------------------------------------------------------------------- |
| RFC                 | RFC 9548                                                            |
| Title               | Generating Transport Key Containers (PFX) Using the GOST Algorithms |
| Published           | May 2024                                                            |
| Category            | Informational                                                       |
| Stream              | Independent Submission (Not an IETF Standard)                       |
| Author              | E. Karelina, Ed.                                                    |
| DOI                 | 10.17487/RFC9548                                                    |
| Canonical URL       | https://www.rfc-editor.org/info/rfc9548/                            |
| Updates / Obsoletes | None                                                                |
| Tracking            | Refs #21513, Refs #18437, Refs #20785                               |

## 1. Scope and Stream Disclaimer

RFC 9548 specifies how to generate Personal Information Exchange (PFX) transport key containers compatible with PKCS #12 v1.1 (RFC 7292) for storing and transporting private keys and X.509 certificates using Russian national cryptographic standards (GOST algorithms).

Stream disclaimer:

- RFC 9548 is an Independent Submission published for informational interoperability.
- It is **not** an IETF standard, does not represent IETF consensus, and has not undergone IETF cryptographic endorsement or formal security analysis.

## 2. Cryptographic Primitives and Algorithm Identifiers

RFC 9548 profiles the following algorithms for PFX container protection:

| Function                  | Algorithm                               | Reference / OID                          |
| ------------------------- | --------------------------------------- | ---------------------------------------- |
| Signature / Key Pair      | GOST R 34.10-2012 (256-bit and 512-bit) | RFC 9215                                 |
| Integrity (MAC)           | HMAC_GOSTR3411_2012_512                 | RFC 6986, RFC 7836, RFC 2104             |
| Digest OID in `macData`   | `id-tc26-gost3411-12-512`               | `1.2.643.7.1.1.2.3` (parameters omitted) |
| Password KDF              | PBKDF2 (with GOST PRF per RFC 9337)     | RFC 9337                                 |
| Password-Based Encryption | PBES2                                   | `1.2.840.113549.1.5.13` (RFC 9337)       |
| ASN.1 Module              | `PKCS-12RU`                             | `1.2.643.7.1.0.5`                        |

## 3. PFX Container Structure (Section 4)

The top-level PFX PDU follows RFC 7292 with GOST-specific constraints:

1. **Version**: `version` MUST be `3` only.
2. **`authSafe`**: A CMS `ContentInfo` whose content is a BER-encoded `AuthenticatedSafe` sequence of `ContentInfo` values of type `Data` or `EncryptedData`.
3. **`macData` Integrity Protection**:
   - Digest algorithm identifier is `id-tc26-gost3411-12-512` (`1.2.643.7.1.1.2.3`) with algorithm parameters omitted.
   - MAC computation covers `authSafe.content` using `HMAC_GOSTR3411_2012_512`.
   - **MAC Key Derivation**: Derive a 96-byte key via PBKDF2 (`dkLen = 96`) from the UTF-8 encoded password `P` and random salt `S` (8 to 32 bytes; RECOMMENDED at least 32 octets). Extract the **last 32 bytes** of the 96-byte derived key material as the HMAC key.
4. **Supported `SafeBag` Types**:
   - `pkcs8ShroudedKeyBag` (`bagtypes 2`): carries `EncryptedPrivateKeyInfo` encrypted under PBES2 (`1.2.840.113549.1.5.13`).
   - `certBag` (`bagtypes 3`): carries X.509 certificates associated with the transported key material.

## 4. GOST R 34.10-2012 Key Representation and Side-Channel Masking (Section 5)

RFC 9548 defines a masked private-key encoding for GOST R 34.10-2012 keys inside `OneAsymmetricKey` (RFC 5958):

### 4.1 `OneAsymmetricKey` Container

- `version = 2` when the optional `publicKey` field is present; otherwise `version = 1`.
- Public keys are DER-encoded as:
  - `OCTET STRING (SIZE (64))` for 256-bit GOST R 34.10-2012 keys (per RFC 9215).
  - `OCTET STRING (SIZE (128))` for 512-bit GOST R 34.10-2012 keys (per RFC 9215).

### 4.2 Multiplicative Key Masking in `F_q`

To support side-channel-resistant key storage, the private key `K` may be stored as a concatenation of a masked key component `KM` and `k` random mask components `M1 || ... || Mk` in little-endian byte order:

```text
I = KM || M1 || ... || Mk
```

Where `M` is the product of masks modulo the subgroup order `Q` (with `k = 0` permitted for an unmasked key `I = K`):

- **Masking**: `INT(KM) = INT(K) * INT(M)^(-1) mod Q`
- **Unmasking**: `INT(K) = INT(KM) * INT(M) mod Q`

All integer conversions (`INT(...)`) use little-endian octet representation consistent with GOST R 34.10-2012 conventions.

## 5. ASN.1 Module Reference

RFC 9548 defines ASN.1 module `PKCS-12RU` under OID `1.2.643.7.1.0.5`, formalizing the GOST-profiled structures aligned with RFC 7292 and RFC 5958.

## 6. Security Considerations

- **Password Entropy and Salt Length**: Security of both `EncryptedPrivateKeyInfo` (PBES2) and `macData` (HMAC_GOSTR3411_2012_512) depends directly on password strength, iteration count, and random salt length (RECOMMENDED >= 32 octets).
- **Masked Key Integrity**: Implementations supporting `k > 0` multiplicative masks MUST validate that every mask `Mi` is non-zero modulo `Q` and clear intermediate unmasked key buffers from memory immediately after use.
- **BER vs. DER Handling**: While `AuthenticatedSafe` is BER-encoded per PKCS #12, public key `OCTET STRING` values follow DER sizing constraints (64 or 128 octets).

## 7. IANA Considerations

RFC 9548 has no IANA actions. All GOST OIDs reside under the TC 26 / Russian national OID arc (`1.2.643.7.1.*`).

## 8. Verification and Implementation Checklist

- [ ] Enforce `PFX.version == 3`.
- [ ] Verify `macData` uses `1.2.643.7.1.1.2.3` with omitted parameters and derives `dkLen = 96` via PBKDF2, taking bytes `[64:96]` as the HMAC key.
- [ ] Verify `OneAsymmetricKey.version` is `2` iff `publicKey` is present, else `1`.
- [ ] Verify public key DER `OCTET STRING` lengths (64 bytes for 256-bit, 128 bytes for 512-bit).
- [ ] Verify little-endian `F_q` masking/unmasking for both `k = 0` (unmasked) and `k >= 1` (masked) keys.

## 9. References

- RFC 9548: https://www.rfc-editor.org/info/rfc9548/
- RFC 5958 (Asymmetric Key Packages): https://www.rfc-editor.org/info/rfc5958/
- RFC 6986 (GOST R 34.11-2012): https://www.rfc-editor.org/info/rfc6986/
- RFC 7292 (PKCS #12 v1.1): https://www.rfc-editor.org/info/rfc7292/
- RFC 7836 (GOST R 34.10-2012 / 34.11-2012 Guidelines): https://www.rfc-editor.org/info/rfc7836/
- RFC 9215 (GOST R 34.10-2012 Public Key Algorithms): https://www.rfc-editor.org/info/rfc9215/
- RFC 9337 (PBKDF2/PBES2 with GOST): https://www.rfc-editor.org/info/rfc9337/
