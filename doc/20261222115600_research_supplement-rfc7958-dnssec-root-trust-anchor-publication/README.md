# Research Supplement: RFC 7958 -- DNSSEC Trust Anchor Publication for the Root Zone

- **Track / Cells**: Track E (`E712-E714`)
- **Batch**: `21513-b537` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: J. Abley, J. Schlyter, G. Bailey, and P. Hoffman, "DNSSEC Trust Anchor Publication for the Root Zone", IETF RFC 7958, August 2016 (`https://www.rfc-editor.org/rfc/rfc7958`, `https://datatracker.ietf.org/doc/html/rfc7958`)

## 1. Executive Summary

RFC 7958 specifies the authoritative out-of-band publication format and verification mechanisms that IANA uses to distribute DNSSEC trust anchors for the DNS root zone (`root-anchors.xml`). While RFC 5011 governs automated in-band trust anchor rollover once a validating resolver already holds a valid root key, RFC 7958 solves the bootstrap problem: how resolvers, OS distributions, and DNS software obtain and cryptographically authenticate the initial root zone Key Signing Key (KSK) hashes over HTTPS without relying on DNS itself.

## 2. XML Schema (`root-anchors.xml`) and Element Semantics

The published XML document (`https://data.iana.org/root-anchors/root-anchors.xml`) has a `<TrustAnchor>` root element containing one `<Zone>` element (`.`) and one or more `<KeyDigest>` child elements:

- **`<TrustAnchor id="..." source="http://data.iana.org/root-anchors/root-anchors.xml">`**: Identifies the trust anchor set and canonical publication source.
- **`<KeyDigest id="..." validFrom="..." [validUntil="..."]>`**: Encapsulates the Delegation Signer (DS) representation of a root KSK:
  - **`<KeyTag>`**: 16-bit key tag matching the root DNSKEY RR.
  - **`<Algorithm>`**: DNSSEC algorithm number (e.g., `8` for RSASHA256).
  - **`<DigestType>`**: Digest algorithm identifier (e.g., `2` for SHA-256).
  - **`<Digest>`**: Hexadecimal hash of the owner name and DNSKEY RDATA.
- **Validity window attributes**: `validFrom` (mandatory RFC 3339 timestamp) marks when the key becomes valid as a trust anchor; `validUntil` (optional) marks when a retired or revoked key is no longer valid and MUST NOT be newly trusted after that instant.

## 3. Detached Cryptographic Signatures and Verification

RFC 7958 requires out-of-band authentication of `root-anchors.xml` via detached signatures anchored to the ICANN Certificate Authority (replacing the older PGP-only guidance of earlier drafts with dual-format support):

1. **CMS / S/MIME (`root-anchors.p7s`)**: Detached Cryptographic Message Syntax (PKCS #7) signature verifiable against the ICANN Root CA certificate (`icann.pem`), which is distributed separately and embedded in resolver bootstrap tools (such as Unbound's `unbound-anchor`).
2. **PGP (`root-anchors.asc`)**: Detached OpenPGP signature signed by the DNSSEC Root Zone Manager PGP key (documented for backward compatibility alongside CMS).
3. **Bootstrap workflow**: A freshly installed resolver fetches `root-anchors.xml` and `root-anchors.p7s` over HTTPS, verifies the CMS signature against its pinned ICANN Root CA certificate, validates `validFrom`/`validUntil` against local wall-clock time, and installs active `<KeyDigest>` records as initial RFC 5011 trust anchors.

## 4. Relevance to Resolver Provisioning and Supply-Chain Integrity

- **Zero-trust DNS bootstrap**: Mirrors software supply-chain TUF/root-of-trust patterns by separating initial out-of-band signed metadata (`RFC 7958`) from steady-state in-band key rotation (`RFC 5011`).
- **Clock skew sensitivity**: Because `validFrom` and `validUntil` enforce time-bounded trust, embedded devices or newly booted VMs without synced NTP clocks must handle clock-skew failure modes gracefully when bootstrapping DNSSEC validation.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 7958 URLs resolve and XML/signature details match the IETF specification.
