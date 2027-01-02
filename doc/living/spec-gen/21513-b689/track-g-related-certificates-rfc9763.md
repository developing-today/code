# RFC 9763: Related Certificates for Use in Multiple Authentications within a Protocol (Track G, G910-G912)

- **Batch:** `21513-b689` (Track G: `G910`, `G911`, `G912`)
- **Primary Source:** RFC 9763, _Related Certificates for Use in Multiple Authentications within a Protocol_ (A. Becker, R. Guthrie, M. Jenkins, IETF LAMPS WG, June 2025, Proposed Standard) - https://www.rfc-editor.org/info/rfc9763/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. CSR Attribute: `relatedCertRequest` (G910)

RFC 9763 defines a mechanism to assert that two distinct X.509 end-entity certificates (e.g., an extant traditional certificate `Cert A` and a newly requested post-quantum certificate `Cert B`) belong to the same end entity for non-composite hybrid authentication in protocols such as CMS, S/MIME, TLS, and IKEv2.

### 1.1 ASN.1 Syntax and Fields (Section 3.1)

- **OID:** `id-aa-relatedCertRequest OBJECT IDENTIFIER ::= { id-aa 60 }` (`1.2.840.113549.1.9.16.2.60`)
- **Structure:**
  - `certID`: `IssuerAndSerialNumber` (RFC 5652) identifying the previously issued end-entity certificate (`Cert A`).
  - `requestTime`: `BinaryTime` (`INTEGER (0..MAX)`, RFC 6019) ensuring freshness at initial CSR time.
  - `locationInfo`: `UniformResourceIdentifier` (`IA5String`; `SEQUENCE SIZE (1..MAX) OF URI` in Appendix A module) pointing to `Cert A`:
    - **Same CA organization:** SHOULD be an HTTP(S) URL returning a DER-encoded CMS `certs-only` file containing the end-entity certificate or full chain.
    - **Different CA organization:** SHOULD be a `data:` URL (RFC 2397) embedding an inline degenerate PKCS#7 (RFC 8551 Sections 3.2.1 & 3.8) with all certificates and CRLs needed to validate `Cert A`.
  - `signature`: `BIT STRING` containing a digital signature over the concatenation of DER-encoded `IssuerAndSerialNumber` and `BinaryTime`, produced using the private key of `Cert A`. (For key-establishment certificates, the private key signs once for proof of possession per NIST SP 800-57.)

### 1.2 RA and CA CSR Processing Rules (Section 3.2)

- The RA MUST only permit a **previously issued** certificate to be named in `relatedCertRequest` (MAY reference a certificate issued by a different CA).
- A supporting CA receiving `relatedCertRequest`:
  1. MUST retrieve `Cert A` via `locationInfo`, validate its path per RFC 5280, and verify its `IssuerAndSerialNumber` matches `certID`.
  2. MUST verify `requestTime` (`BinaryTime`) is sufficiently fresh per local policy.
  3. MUST verify `signature` using `Cert A`'s public key.
  4. SHOULD issue `Cert B` containing the `RelatedCertificate` extension referencing `Cert A`, matching comparable certification policies across CAs (Section 6).

## 2. X.509 Extension: `RelatedCertificate` (G911)

### 2.1 Syntax and Issuance Constraints (Section 4.1)

- **OID:** `id-pe-relatedCert OBJECT IDENTIFIER ::= { id-pe 36 }` (`1.3.6.1.5.5.7.1.36`)
- **Structure:** `RelatedCertificate ::= SEQUENCE { hashAlgorithm DigestAlgorithmIdentifier, hashValue OCTET STRING }`
- `hashValue` is the digest over the entire DER-encoded `Cert A`. If `Cert A`'s signature OID explicitly names a hash algorithm (e.g., `ecdsa-with-SHA512`), that hash algorithm SHOULD be used.
- **Criticality:** SHOULD NOT be marked critical (marking critical severely harms interoperability).
- **Chain placement:** MUST only appear in end-entity certificates (never in CA certificates).
- **Issuing CA constraints:**
  - MUST only reference a certificate listed in the CSR's `relatedCertRequest`.
  - MUST ensure `Cert A` contains all Key Usage (KU) bits and Extended Key Usage (EKU) OIDs asserted in `Cert B`.
  - SHOULD verify `Cert A` is valid at issuance time.

### 2.2 Endpoint Verification (Section 4.2)

When an endpoint supports non-composite hybrid authentication and receives both `Cert A` and `Cert B` where `Cert B` carries `RelatedCertificate`, the verifier computes `hashAlgorithm(Cert A)` and confirms it equals `hashValue`. Whether both or at least one authentication must succeed is governed by peer/protocol authorization policy; neither certificate is mandated to be used only with the other.

## 3. IANA OIDs, Security Considerations, and Verification Assertions (G912)

### 3.1 IANA Registrations (Section 8)

| Registry                                                        | Arc / Value | Symbol                     |
| :-------------------------------------------------------------- | :---------- | :------------------------- |
| SMI Security for PKIX Certificate Extension (`1.3.6.1.5.5.7.1`) | `36`        | `id-pe-relatedCert`        |
| SMI Security for S/MIME Attributes (`1.2.840.113549.1.9.16.2`)  | `60`        | `id-aa-relatedCertRequest` |
| SMI Security for PKIX Module Identifier (`1.3.6.1.5.5.7.0`)     | `115`       | `id-mod-related-cert-2023` |

### 3.2 Security Considerations and Conformance Assertions (Section 7)

- **No standalone enforcement:** The CSR attribute and extension only express co-ownership; they do not perform authentication or prevent hybrid downgrade attacks where a malicious peer omits support for the stronger algorithm.
- **URI retrieval risk:** Fetching `locationInfo` URLs risks malicious payloads and traffic observation; CAs MUST validate retrieved data strictly and MAY prefer inline `data:` URLs to avoid observable outbound fetches.
- **Verification assertions:**
  - CSR verifier rejects stale `BinaryTime`, mismatched `IssuerAndSerialNumber`, or invalid POP signature over `DER(certID) || DER(requestTime)`.
  - Issuance gate rejects `RelatedCertificate` on CA certs, rejects critical flag by default, and enforces `KU(Cert B) subset_of KU(Cert A)` and `EKU(Cert B) subset_of EKU(Cert A)`.
  - Endpoint verifier recomputes `Digest(DER(Cert A))` using `hashAlgorithm` and rejects hash mismatch.

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `9198632c1d2f`: `Surface 9` OpenClaw gateway fleet trials L1029–L1045 and `Surface 4` GitHub Actions schedules L768–L887, 105/106 top-level `on.schedule` workflows matched across 201 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`)
