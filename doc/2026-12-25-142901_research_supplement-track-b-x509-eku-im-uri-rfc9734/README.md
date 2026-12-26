# Research Supplement: Track B (B904-B906) -- RFC 9734 X.509 EKU for Instant Messaging URIs

- **Batch**: `21513-b683` (`primary-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9734: X.509 Certificate Extended Key Usage (EKU) for Instant Messaging URIs](https://www.rfc-editor.org/info/rfc9734/) (Proposed Standard, February 2025; R. Mahy; LAMPS WG)
- **Related Standards**: RFC 5280 (X.509 PKIX Profile), RFC 9420 (MLS), RFC 3860 (CPIM IM URI), RFC 6121 (XMPP), ITU-T X.680/X.690

## 1. Executive Summary

RFC 9734 defines a dedicated X.509 v3 Extended Key Usage (EKU) `KeyPurposeId`, `id-kp-imUri` (`1.3.6.1.5.5.7.3.40`), to scope per-client identity certificates used in Instant Messaging (IM) protocols such as Messaging Layer Security (MLS, RFC 9420) and MIMI interoperability deployments. By isolating IM URI credentials from general-purpose TLS EKUs (`id-kp-clientAuth` and `id-kp-serverAuth`), RFC 9734 eliminates cross-protocol certificate abuse risks that previously deterred enterprise CAs from issuing per-client messaging certificates.

## 2. Normative OID & ASN.1 Specification (B904)

### 2.1 KeyPurposeId Definition (Section 3)

RFC 9734 assigns `id-kp-imUri` under the standard PKIX Extended Key Purpose arc (`id-kp`, `1.3.6.1.5.5.7.3`):

- `id-kp-imUri OBJECT IDENTIFIER ::= { id-kp 40 }` (`1.3.6.1.5.5.7.3.40`).
- Certificates carrying `id-kp-imUri` typically bind an IM URI (RFC 3860) or XMPP URI (RFC 6121) in `subjectAltName`.
- Certificate issuers MAY mark the EKU extension either critical or non-critical depending on deployment policy.

### 2.2 IANA Registrations & ASN.1 Module (Section 5 & Appendix A)

IANA recorded two permanent assignments for RFC 9734:

- **SMI Security for PKIX Extended Key Purpose (`1.3.6.1.5.5.7.3`)**: Decimal `40` -> `id-kp-imUri` (RFC 9734).
- **SMI Security for PKIX Module Identifier (`1.3.6.1.5.5.7.0`)**: Decimal `113` -> `id-mod-im-eku` (RFC 9734), defining the `IM-EKU` ASN.1 module with `IMPLICIT TAGS` conforming to ITU-T X.680 (2021) and X.690 (2021).

## 3. Cross-Protocol Isolation & Security Guidance (B905)

Section 4 highlights the core operational invariant of RFC 9734:

- **No EKU Mixing**: Issuers SHOULD NOT combine `id-kp-imUri` with `id-kp-clientAuth` or `id-kp-serverAuth` in the same certificate. Combining them defeats the cross-protocol isolation guarantee, allowing a compromised messaging client key to authenticate against unrelated TLS servers or impersonate web endpoints.
- **Risk Reduction**: Rather than introducing new attack surface, strict EKU scoping lets CAs issue short-lived or per-device MLS identity certificates with clear relying-party validation rules under RFC 5280.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (B906)

1. **Domain-Scoped Capability & Credential Hygiene**: `pkgs/id` certificates and capability tokens benefit from the exact same anti-confusion principle -- credentials issued for messaging, federation, or MLS group identity should carry explicit, non-overlapping usage constraints so they cannot be replayed as transport or admin authentication credentials.
2. **URI-Bound Peer Verification**: When validating `subjectAltName` URI identities (such as `id:` or `im:` schemes) in peer-to-peer or federated chat flows, enforcing a dedicated EKU check prevents accidental acceptance of generic web/TLS client certificates.
3. **Minimalist Standards Alignment**: RFC 9734 demonstrates how a compact, single-purpose OID registration plus explicit non-combination guidance cleanly unlocks enterprise CA adoption without complicating the core messaging protocol.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, OID decimals (`40` and `113`) match RFC 9734 Tables 1-2, and the file introduces no broken links or non-ASCII characters.
