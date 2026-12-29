# Track B Supplement (B109-B111): RFC 9162 Certificate Transparency v2.0 -- Merkle Logs, TransItem & Proofs

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Cryptography, PKI, Signatures & Protocols) -- `B109`, `B110`, `B111`
- **Created**: 2026-12-12T23:56:00Z

## 1. Scope & Motivation

Certificate Transparency (CT) makes TLS certificate issuance publicly
auditable by recording certificates and precertificates in append-only,
cryptographically verifiable Merkle Tree logs. RFC 9162 (December 2021,
Experimental) specifies CT Version 2.0, addressing algorithm agility,
precertificate encoding, and unified typed serialization limitations in RFC 6962
(CT v1, June 2013).

## 2. `TransItem` Unified Framing & `TimestampedCertificateEntryDataV2` (`B109`)

RFC 9162 encapsulates all core CT v2 protocol objects inside a versioned,
explicitly typed `TransItem` wrapper so verifiers never confuse structure types:

| `TransItem` Type                              | Code Point          | Role                                                                              |
| --------------------------------------------- | ------------------- | --------------------------------------------------------------------------------- |
| `x509_entry_v2` / `precert_entry_v2`          | `0x0100` / `0x0101` | Merkle tree leaf entry signed by the log over `TimestampedCertificateEntryDataV2` |
| `x509_sct_v2` / `precert_sct_v2`              | `0x0102` / `0x0103` | Signed Certificate Timestamp (SCT) returned synchronously upon submission         |
| `signed_tree_head_v2`                         | `0x0104`            | Signed root hash committing to a tree size and timestamp                          |
| `consistency_proof_v2` / `inclusion_proof_v2` | `0x0105` / `0x0106` | Compact logarithmic Merkle proofs for append-only and membership auditing         |

- **Signature Input Reconstruction**: To verify a v2 SCT, a client reconstructs
  a `TransItem` (`x509_entry_v2` or `precert_entry_v2`) containing
  `TimestampedCertificateEntryDataV2` (`timestamp` from SCT, reconstructed
  `tbs_certificate`, `issuer_key_hash`, and `sct_extensions`).

## 3. Inclusion Proofs, Consistency Proofs & Split-View Defense (`B110`)

- **Inclusion Proof (`O(log N)`)**: Proves that a specific certificate leaf
  exists at an index within a published `signed_tree_head_v2`.
- **Consistency Proof (`O(log N)`)**: Proves that a newer tree head is a strict
  append-only extension of an older tree head without altering or removing any
  previously logged leaf.
- **Gossip & Split-View Detection**: A malicious log could serve one tree head
  to a targeted victim and a different tree head to public monitors. Consistency
  checking across independent observers (auditors and monitors) is required to
  detect split-view equivocation.

## 4. RFC 6962 (v1) vs RFC 9162 (v2) Deployment Reality (`B111`)

- **Algorithm Agility**: RFC 9162 removes v1's hardcoded SHA-256 assumptions
  and supports cleaner cryptographic agility and CMS-based precertificate
  structures.
- **Ecosystem Note**: Public WebPKI browser CT policies remain predominantly
  deployed on RFC 6962 (v1) plus static CT API profiles, while RFC 9162
  provides the clean `TransItem` wire grammar and proof verification model for
  new private or domain-specific transparency logs.

## 5. Primary References

- IETF RFC 9162 -- Certificate Transparency Version 2.0 (December 2021):
  https://www.rfc-editor.org/info/rfc9162/
- IETF RFC 6962 -- Certificate Transparency (June 2013):
  https://www.rfc-editor.org/rfc/rfc6962
- IETF Datatracker (`draft-ietf-trans-rfc6962-bis-42`):
  https://datatracker.ietf.org/doc/draft-ietf-trans-rfc6962-bis/42/
