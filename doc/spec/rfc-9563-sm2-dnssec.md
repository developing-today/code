# RFC 9563: SM2 Digital Signature Algorithm for DNSSEC

## Metadata

- **RFC**: 9563
- **Title**: SM2 Digital Signature Algorithm for DNSSEC
- **Published**: December 2024
- **Status**: Informational (Independent Submission Stream -- not an IETF standard; no IETF community consensus or IETF/IRTF cryptographic analysis)
- **Authors**: C. Zhang, Y. Liu, F. Leng, Q. Zhao, Z. He
- **DOI**: `10.17487/RFC9563`
- **Source**: https://www.rfc-editor.org/info/rfc9563/

## 1. Scope and Cryptographic Primitives (Sections 1, 3)

RFC 9563 specifies the use of the **SM2** elliptic curve digital signature algorithm (256-bit prime field, GM/T 0003.2-2012 / ISO/IEC 14888-3:2018) paired with the **SM3** 256-bit cryptographic hash algorithm (GM/T 0004-2012 / ISO/IEC 10118-3:2018) for DNSSEC (RFC 4033, RFC 4034, RFC 4035). Both the elliptic curve key size and the SM3 digest size are 256 bits.

### 1.1 SM2 Curve Parameters (Section 3)

Signers and verifiers use the standard 256-bit SM2 prime curve parameters (`p`, `a`, `b`, generator `(xG, yG)`, and order `n`):

- `p  = FFFFFFFE FFFFFFFF FFFFFFFF FFFFFFFF FFFFFFFF 00000000 FFFFFFFF FFFFFFFF`
- `a  = FFFFFFFE FFFFFFFF FFFFFFFF FFFFFFFF FFFFFFFF 00000000 FFFFFFFF FFFFFFFC`
- `b  = 28E9FA9E 9D9F5E34 4D5A9E4B CF6509A7 F39789F5 15AB8F92 DDBCBD41 4D940E93`
- `xG = 32C4AE2C 1F198119 5F990446 6A39C994 8FE30BBF F2660BE1 715A4589 334C74C7`
- `yG = BC3736A2 F4F6779C 59BDCEE3 6B692153 D0A9877C C62A4740 02DF32E5 2139F0A0`
- `n  = FFFFFFFE FFFFFFFF FFFFFFFF FFFFFFFF 7203DF6B 21C6052B 53BBF409 39D54123`

## 2. Resource Record Wire Formats (Sections 2, 4)

- **DS RR (Section 2)**: Follows SHA-256 DS handling (RFC 4509) using SM3 (256-bit / 32-octet hash) with **Digest Type `6`** (`SM3`, status `OPTIONAL`).
- **DNSKEY RR (Section 4.1)**: Uses **Algorithm Number `17`** (mnemonic `SM2SM3`, Zone Signing `Y`). The public key `P` is encoded as **64 octets** representing the uncompressed curve point `x | y` (per GM/T 0003.1 Section 4.2.8).
- **RRSIG RR (Section 4.2)**: The SM2 signature `(r, s)` is encoded as **64 octets** formed by concatenating `r | s`, where each non-negative integer MUST be encoded as exactly **32 octets** (per GM/T 0003.1 Section 4.2.1 and GM/T 0003.2 Section 6).
- **Implementation Status**: Both signing and verification are `MAY` (optional); validators that do not support SM2/SM3 handle unknown algorithms per RFC 6840 Section 5.2.

## 3. NSEC3 Denial of Existence (Section 5)

- RFC 9563 does not define RFC 5155 algorithm aliases.
- Validators implementing `SM2SM3` MUST validate negative answers in both **NSEC** and **NSEC3** (using SHA-1 hash per RFC 5155).
- Authoritative servers without NSEC3 support MAY serve `SM2SM3` zones using NSEC.
- When NSEC3 is used, `iterations` MUST be `0` and `salt` MUST be empty, following RFC 9276 Section 3.1.

## 4. IANA and Security Considerations (Sections 7, 8)

### 4.1 IANA Registrations (Section 7)

| Registry                            | Value | Name / Mnemonic                         | Status / Flags                                     |
| :---------------------------------- | :---- | :-------------------------------------- | :------------------------------------------------- |
| DNSSEC DS RR Type Digest Algorithms | `6`   | `SM3`                                   | `OPTIONAL`                                         |
| DNS Security Algorithm Numbers      | `17`  | `SM2SM3` (SM2 signing with SM3 hashing) | Zone Signing: `Y`, Trans. Sec.: `*` (undetermined) |

### 4.2 Security Considerations (Section 8)

- Neither the IETF nor the IRTF has evaluated SM2 or SM3 for suitability.
- Remediation for any future weakness in SM2 or SM3 relies on DNSSEC crypto-agility and careful algorithm rollover timing per RFC 7583, alongside the DS security considerations of RFC 4509.
