# RFC 9925: Unsigned X.509 Certificates

- **RFC:** [RFC 9925](https://www.rfc-editor.org/info/rfc9925/)
- **DOI:** `10.17487/RFC9925`
- **Status:** Proposed Standard (IETF Standards Track, LAMPS WG / Security Area)
- **Published:** February 2026
- **Author:** D. Benjamin (Google LLC)
- **Updates:** RFC 5280
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Motivation

X.509 certificates are frequently used as standalone containers for a subject's public key and attributes in contexts where the certificate's own cryptographic signature is never verified -- for example:

- Root trust anchors distributed out-of-band.
- TLS server certificates authenticated strictly via out-of-band certificate fingerprints.
- Certificates carrying Key Encapsulation Mechanism (KEM)-only public keys that cannot produce signatures.
- Post-quantum trust anchors where self-signatures add substantial byte overhead or risk cross-protocol key reuse.

RFC 9925 defines an explicit placeholder signature algorithm (`id-alg-unsigned`) and placeholder issuer attribute (`id-rdna-unsigned`) so producers can construct syntactically valid X.509 certificates without fabricating a dummy or self-signed signature, while guaranteeing that standard signature verifiers reject them.

## 2. Construction Requirements (Section 3)

### 2.1 Signature Algorithm and Value

- **OID:** `id-alg-unsigned` (`1.3.6.1.5.5.7.6.36`).
- Both `Certificate.signatureAlgorithm` and `TBSCertificate.signature` MUST carry `id-alg-unsigned`.
- Algorithm parameters MUST be omitted (`PARAMS ARE absent` -- NOT ASN.1 `NULL`).
- `Certificate.signatureValue` MUST be a zero-length `BIT STRING` (zero unused bits, zero octets).

### 2.2 Issuer Field (Section 3.2)

- `TBSCertificate.issuerUniqueID` MUST be omitted.
- Producers MAY populate `TBSCertificate.issuer` in either of two ways:
  1. Copy `TBSCertificate.subject` verbatim when `subject` is non-empty.
  2. Use a single-RDN distinguished name containing `id-rdna-unsigned` (`1.3.6.1.5.5.7.25.1`) with a zero-length `UTF8String` value (RFC 4514 string encoding: `1.3.6.1.5.5.7.25.1=#0C00`).

### 2.3 Extensions and RFC 5280 Update (Section 3.3)

- **Update to RFC 5280 Section 4.2.1.1:** Permits omitting the Authority Key Identifier (AKI) extension in unsigned certificates.
- Unsigned certificates SHOULD omit both Authority Key Identifier (AKI) and Issuer Alternative Name (IAN).
- **CA subjects:** SHOULD assert `keyCertSign` in `keyUsage` and include `basicConstraints` with `cA=TRUE`.
- **End-entity subjects:** SHOULD NOT assert `keyCertSign` and SHOULD either omit `basicConstraints` or set `cA=FALSE`.

## 3. Consumption and Validation Rules (Section 4)

- A signature carrying `id-alg-unsigned` is **always invalid**.
- Any X.509 validator performing cryptographic signature verification MUST reject certificates with `id-alg-unsigned`.
- **Implementation guidance:** Validators that do not explicitly accept unsigned certificates in an out-of-band context SHOULD treat `id-alg-unsigned` as an unrecognized signature algorithm rather than adding a special-case branch, eliminating the risk of JWT `alg:none`-style verification bypasses.
- Consumers using unsigned certificates as trust anchors or pinned end-entity containers MUST rely on out-of-band authentication (e.g., pinned SHA-256 fingerprint or curated trust store) and still enforce all non-signature constraints (validity window, key usage, basic constraints, name constraints).

## 4. Security Considerations (Section 5)

- **No integrity check:** Unlike even a weak self-signature, `id-alg-unsigned` provides zero protection against accidental bit flips or corruption during storage or transit. Deployments MUST protect unsigned certificates with out-of-band cryptographic hashes or authenticated transport.
- **Downgrade / bypass defense:** Never allow `id-alg-unsigned` to pass any path-building or chain-verification signature check.

## 5. IANA Registrations and ASN.1 Module (Section 6, Appendix A)

| Registry                                   | Value | Symbol / Description                                                                 |
| ------------------------------------------ | ----- | ------------------------------------------------------------------------------------ |
| SMI Security for PKIX Module Identifier    | `122` | `id-mod-algUnsigned-2025`                                                            |
| SMI Security for PKIX Algorithms           | `36`  | `id-alg-unsigned` (`1.3.6.1.5.5.7.6.36`)                                             |
| SMI Security for PKIX (new arc)            | `25`  | `Relative Distinguished Name Attribute` (`1.3.6.1.5.5.7.25`, Specification Required) |
| PKIX Relative Distinguished Name Attribute | `1`   | `id-rdna-unsigned` (`1.3.6.1.5.5.7.25.1`)                                            |

Appendix A defines the normative ASN.1 module `SignatureAlgorithmNone` specifying `sa-unsigned` (`PARAMS ARE absent`) and `at-unsigned` (`UTF8String (SIZE (0))`).
