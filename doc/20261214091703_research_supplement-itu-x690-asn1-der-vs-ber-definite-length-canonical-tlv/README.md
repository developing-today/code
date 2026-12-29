# Research Supplement: ITU-T X.690 -- ASN.1 DER vs. BER/CER Canonical Encoding Rules

- **Batch**: `21513-b151` (`code-producer-seat`)
- **Track / Cells**: Track C (`C199`-`C201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement documents [ITU-T Recommendation X.690 (ISO/IEC 8825-1)](https://www.itu.int/rec/T-REC-X.690) ([ITU-T X.690 Summary](https://www.itu.int/itu-t/recommendations/rec.aspx?rec=4447&lang=en)), which defines Basic Encoding Rules (BER), Canonical Encoding Rules (CER), and Distinguished Encoding Rules (DER) for ASN.1 transfer syntax -- focusing on the strict canonicalization constraints that make DER mandatory for X.509 certificates, PKCS, and cryptographic signatures.

## 2. BER vs. CER vs. DER (`C199`)

All three X.690 rules serialize ASN.1 values as nested **Tag-Length-Value (TLV)** octets, but differ in whether a logical value has a unique byte representation:

| Rule Set | Length Encoding                                                                                   | Constructed Strings                                           | Canonical / Unique Bytes            | Primary Use                                                  |
| -------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ----------------------------------- | ------------------------------------------------------------ |
| **BER**  | Short definite, long definite (not required to be minimal), or indefinite (`0x80` .. `0x00 0x00`) | Allowed (chunked)                                             | No (many valid encodings per value) | Legacy protocols (LDAP, SNMP)                                |
| **CER**  | Indefinite length for constructed types; definite for primitive                                   | Required for strings > 1000 octets                            | Yes (streaming-friendly)            | Large streaming signed payloads                              |
| **DER**  | **Minimal definite length only** (indefinite length forbidden)                                    | Forbidden for bit/octet/character strings (must be primitive) | Yes (unique byte string per value)  | X.509 certificates, CRLs, OCSP, PKCS#7/CMS, ECDSA signatures |

## 3. Core DER Canonicalization Rules (`C200`)

To guarantee a single canonical byte sequence per ASN.1 value, DER enforces strict constraints on top of BER:

1. **Minimal definite length**: Lengths 0-127 MUST use the 1-byte short form (`0x00`-`0x7F`); lengths >= 128 MUST use the long form with the minimum number of length octets (no leading `0x00` length bytes). Indefinite length (`0x80`) is strictly forbidden.
2. **`BOOLEAN`**: `FALSE` MUST be `0x00`; `TRUE` MUST be `0xFF` (unlike BER, which accepts any non-zero byte for `TRUE`).
3. **`INTEGER`**: Two's-complement big-endian using the **minimum number of octets** -- the first 9 bits MUST NOT be all zeros or all ones (e.g., positive `128` is `0x00 0x80`, never `0x80`; `0` is `0x00`, never `0x00 0x00`).
4. **`BIT STRING` / `OCTET STRING`**: MUST use primitive encoding; any unused trailing bits in a `BIT STRING` MUST be zero.
5. **`SET OF` / `SET` ordering**: `SET OF` elements MUST be sorted in ascending lexicographical order of their DER-encoded octet strings; `SET` components are ordered by tag.
6. **`DEFAULT` values**: Components equal to their schema `DEFAULT` value MUST be omitted on the wire.

## 4. Security & Signature Malleability Hazards (`C201`)

Accepting permissive BER where strict DER is required causes well-known cryptographic bugs:

- **ECDSA / X.509 signature malleability**: Accepting non-minimal `INTEGER` padding, non-minimal lengths, or trailing garbage lets an attacker mutate the byte representation of a valid signature (breaking transaction-ID or signature-deduplication hashes) or confuse parser differentials between a verifying proxy and a backend library.
- **Parser differentials**: If one validator parses BER (allowing indefinite length or duplicate `SET` tags) while another parses strict DER, attackers can smuggle spoofed X.509 extensions or CN/SAN attributes.

## 5. Actionable Engineering & Lint Takeaways

1. **Use strict DER parsers (never BER fallback) for X.509, PKI, and signature verification**: Reject non-minimal lengths, non-minimal `INTEGER` encodings, non-`0xFF` `BOOLEAN` true bytes, and trailing bytes after the root TLV.
2. **Verify `SET OF` ordering and zeroed unused `BIT STRING` bits**: Reject non-canonical encodings at security boundaries instead of silently normalizing them before signature checks.
3. **Pin exact signed-bytes (`TBSCertificate` raw slice)**: Verify signatures over the exact received DER slice rather than re-encoding decoded structs (which can mask non-canonical inputs).

## 6. References

- [ITU-T Recommendation X.690: ASN.1 Encoding Rules (BER, CER, DER)](https://www.itu.int/rec/T-REC-X.690)
- [ITU-T X.690 Recommendation Summary (ISO/IEC 8825-1)](https://www.itu.int/itu-t/recommendations/rec.aspx?rec=4447&lang=en)
  | Rule Set | Length Encoding | Constructed Strings | Canonical / Unique Bytes | Primary Use |
  | --- | --- | --- | --- | --- |
  | **BER** | Short definite, long definite (not required to be minimal), or indefinite (`0x80` .. `0x00 0x00`) | Allowed (chunked) | No (many valid encodings per value) | Legacy protocols (LDAP, SNMP) |
  | **CER** | Indefinite length for constructed types; definite for primitive | Required for strings > 1000 octets | Yes (streaming-friendly) | Large streaming signed payloads |
  | **DER** | **Minimal definite length only** (indefinite length forbidden) | Forbidden for bit/octet/character strings (must be primitive) | Yes (unique byte string per value) | X.509 certificates, CRLs, OCSP, PKCS#7/CMS, ECDSA signatures |
