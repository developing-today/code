# RFC 9802: HSS and XMSS Hash-Based Signatures in Internet X.509 PKI (I922-I924)

- **Primary Source**: [RFC 9802 -- Use of the HSS and XMSS Hash-Based Signature Algorithms in Internet X.509 Public Key Infrastructure](https://www.rfc-editor.org/info/rfc9802/) (D. Van Geest, K. Bashiri, S. Fluhrer, S. Gazdag, S. Kousidis; LAMPS WG; June 2025; Proposed Standard; DOI `https://doi.org/10.17487/RFC9802`)
- **Batch / Track**: `21513-b698` / Track I (`I922-I924`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Operational Suitability

RFC 9802 specifies Object Identifiers (OIDs) and ASN.1/DER encodings for stateful Hash-Based Signature (HBS) algorithms -- **HSS** (RFC 8554 / RFC 9708, where single-tree LMS is represented as HSS with `levels = 1`), **XMSS**, and **XMSSMT** (RFC 8391) -- in X.509 certificates and Certificate Revocation Lists (CRLs, RFC 5280).

Because stateful HBS keys have a bounded signature budget and strict one-time-signature (OTS) state requirements, RFC 9802 targets tightly controlled, low-volume use cases such as firmware signing, software signing, and root or code-signing CA certificates. It is generally unsuitable for general-purpose end-entity certificates or interactive online protocols.

## 2. Algorithm Identifiers and ASN.1 Module

For all three algorithms, the `AlgorithmIdentifier.parameters` field MUST be **absent** (encoded as a DER `SEQUENCE` containing only the OID, never `NULL`) in both `SubjectPublicKeyInfo` and signature `AlgorithmIdentifier` fields.

| Identifier                                  | OID                          | IANA / Reference                         |
| ------------------------------------------- | ---------------------------- | ---------------------------------------- |
| `id-alg-hss-lms-hashsig`                    | `1.2.840.113549.1.9.16.3.17` | RFC 9708 (synonym: `id-alg-mts-hashsig`) |
| `id-alg-xmss-hashsig`                       | `1.3.6.1.5.5.7.6.34`         | IANA SMI PKIX Algorithms `34`            |
| `id-alg-xmssmt-hashsig`                     | `1.3.6.1.5.5.7.6.35`         | IANA SMI PKIX Algorithms `35`            |
| `id-mod-pkix1-shbs-2024` (`X509-SHBS-2024`) | `1.3.6.1.5.5.7.0.114`        | ASN.1 module OID                         |

## 3. DER Encoding Rules

- **SubjectPublicKeyInfo (`subjectPublicKey`)**: Raw public key octet string placed directly inside the `BIT STRING` with **no extra ASN.1 wrapper** (no nested `OCTET STRING`).
- **Signature Value (`signatureValue`)**: Raw signature octet string placed directly inside the `BIT STRING` with **no extra ASN.1 wrapper**.
- **Signing Input**: The full DER-encoded `tbsCertificate` or `tbsCertList` message is signed directly by the HBS algorithm with no external pre-hashing step.

## 4. X.509 `keyUsage` Constraints

| Certificate Role       | Permitted `keyUsage` Bits                                      | Requirement                                                |
| ---------------------- | -------------------------------------------------------------- | ---------------------------------------------------------- |
| CA certificate         | `digitalSignature`, `nonRepudiation`, `keyCertSign`, `cRLSign` | MUST include at least one; MUST NOT include any other bits |
| End-entity certificate | `digitalSignature`, `nonRepudiation`, `cRLSign`                | MUST include at least one; MUST NOT include any other bits |

## 5. Key Generation and Stateful Security Requirements

- **NIST Compliance**: XMSS and XMSSMT key generation and signature generation MUST conform to NIST SP 800-208 Section 7.2.
- **OTS State Integrity**: Reusing a single one-time signature (OTS) index across two distinct messages breaks security and enables forgery.
- **Backup and Cloning Prohibition**: Standard stateless HSM/key-backup or VM-snapshot cloning causes catastrophic OTS index reuse. Operators MUST enforce durable external OTS index logging, state reservation prior to signing, and immediate key freeze plus forensic audit on any suspected OTS reuse.

## 6. Verification Checklist (Producer Static Audit)

- Reject any `AlgorithmIdentifier` for `id-alg-hss-lms-hashsig`, `id-alg-xmss-hashsig`, or `id-alg-xmssmt-hashsig` that includes `NULL` or non-empty `parameters`.
- Verify raw `BIT STRING` payload decoding with no nested `OCTET STRING` envelope.
- Enforce exact `keyUsage` bitmasks separately for CA and end-entity certificates.
- Confirm XMSS/XMSSMT signing pipelines implement NIST SP 800-208 Section 7.2 state reservation.

## 7. Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `93ace7aee638`; Surface 4 covers all 98 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): triggered on `push` to `main`, scheduled at `17 7 * * *` (UTC), with `workflow_dispatch`.
- [`id-docs.yml`](../../../../.github/workflows/id-docs.yml) (`name: id docs`): triggered on `workflow_call`, `push` to `main`, scheduled at `17 7 * * *` (UTC), and `workflow_dispatch`.
