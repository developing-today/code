# RFC 9810 and RFC 9811: Certificate Management Protocol (CMP) v3 (`cmp2021`) and Well-Known HTTP Transfer

- **Track / Cells**: Track B (`B358`-`B360`)
- **Batch**: `21513-b270`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

Published in **July 2025**, **RFC 9810** (Certificate Management Protocol, CMP) and **RFC 9811** (HTTP Transfer for CMP; H. Brockhaus, D. von Oheimb, et al.) consolidate and modernize the IETF CMP suite -- jointly **obsoleting RFC 4210, RFC 6712, and RFC 9480** (CMP Updates, November 2023) while aligning with the Lightweight CMP Profile (RFC 9483) for industrial and IoT PKI automation.

## Core Protocol Updates (`cmp2021` / CMP Version 3)

Incorporating the updates first introduced in RFC 9480 Section 2 into the unified RFC 9810 base specification:

1. **CMP Version 3 (`cmp2021(3)`) Signaling**:
   - Retains `cmp2000(2)` as the default `pvno` for backwards compatibility and to avoid extra version-negotiation round trips.
   - Switches `pvno` to **`cmp2021(3)`** specifically when a transaction uses CMS **`EnvelopedData`** (replacing legacy CRMF `EncryptedValue` via the parent `EncryptedKey` choice for centrally generated private keys, encrypted certificates, and revocation passphrases) or specifies an explicit **`hashAlg`** `AlgorithmIdentifier` inside `CertStatus` (`certConf` messages).
2. **Central Key Generation Authorization (`id-kp-cmKGA`)**:
   - Introduces the `id-kp-cmKGA` Extended Key Usage (EKU) so a CA can explicitly delegate and authenticate CMP Key Generation Authorities authorized to generate key pairs centrally on behalf of end entities.
3. **Generalized Polling and Batch Transport**:
   - Extends `pollReq` / `pollRep` polling (fixing earlier `pReq`/`pRep` naming inconsistencies) to cover **any** PKI management request type when asynchronous delays occur.
   - Clarifies upstream batch request transfer (towards a CA) and downstream batch response/announcement transfer (towards an RA, not directly to end entities) for bridging offline PKI links.
4. **Key Separation Guidance**:
   - CAs should not reuse their certificate-signing private key for CMP message protection or TLS transport authentication, limiting exposure of the signing key.

## Modernized HTTP Transfer (RFC 9811)

RFC 9811 replaces RFC 6712 and Section 3 of RFC 9480 with clean HTTP transport rules:

- **Well-Known URI Prefix**: Standardizes the HTTP path prefix **`/.well-known/cmp`**, with extensible URI path segments (such as `/p/<profile>`) backed by the IANA _CMP Well-Known URI Path Segments_ registry.
- **HTTP/1.0 Removal**: Drops the legacy requirement to support HTTP/1.0 (RFC 1945) in alignment with BCP 56 (RFC 9205).

## Primary Sources

- [RFC 9811: Internet X.509 Public Key Infrastructure -- HTTP Transfer for CMP](https://www.rfc-editor.org/info/rfc9811/)
- [RFC 9480: Certificate Management Protocol (CMP) Updates (Obsoleted by RFC 9810 and RFC 9811)](https://www.rfc-editor.org/info/rfc9480/)
- [RFC Editor CMP Subject Index (RFC 9810 / RFC 9811)](https://www.rfc-editor.org/subjects/cmp/)
- **Well-Known URI Prefix**: Standardizes the HTTP path prefix **`/.well-known/cmp`**, with extensible URI path segments (such as `/p/<profile>`) backed by the IANA *CMP Well-Known URI Path Segments* registry.
