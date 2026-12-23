# Research Supplement: RFC 9102 -- TLS DNSSEC Chain Extension (E547-E549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track E (`E547-E549`)
- **Primary Source**: [RFC 9102: TLS DNSSEC Chain Extension](https://www.rfc-editor.org/info/rfc9102/) (August 2021, Experimental, Independent Submissions Editor; V. Dukhovni, S. Huque, W. Toorop, P. Wouters, M. Shore)

## Overview

RFC 9102 defines the `dnssec_chain` TLS extension, enabling a TLS server to deliver a complete, self-contained DNSSEC authentication chain in-band during the TLS handshake. This allows a TLS client to perform DANE authentication (RFC 6698 and RFC 7671) of the TLS server without issuing out-of-band DNS lookups.

## Protocol Mechanics and Operational Invariants

1. **In-Band TLSA Delivery and Denial of Existence**:
   - A TLS client may include the `dnssec_chain` extension in `ClientHello` to request a stapled DNSSEC chain for the server's TLSA records.
   - When the requisite TLSA DNS records do not exist, the extension conveys a verifiable DNSSEC denial-of-existence proof rather than failing silently, allowing clients to distinguish unsigned or non-TLSA hosts from active downgrade attacks.
2. **Server-Side Caching and Reuse**:
   - Servers may dedicate a background process or single thread to assembling and refreshing the DNSSEC authentication chain, reusing the cached chain across multiple waiting TLS clients before rebuilding.
   - If TLSA records are removed, the server replaces its cached TLSA chain with the corresponding denial-of-existence chain upon refresh while maintaining support for the extension.
3. **Expiration, Pinning, and Session Resumption**:
   - Clients SHOULD handle expired `RRSIG` signatures similarly to expired PKIX certificates, optionally supporting a staleness grace period or surfacing a detailed validation error.
   - If a client already holds a valid TLSA record, it MAY omit the extension; if it sends the extension, it MUST use the server reply to update its extension-lifetime pinning state.
   - During TLS session resumption, the server sends no `dnssec_chain` (especially in TLS 1.3, where the `Certificate` message carrying the chain is omitted on resumption).

## Relevance to `developing-today/code`

- **Self-Contained Proof Stapling (`pkgs/id`)**: Stapling complete, cryptographically verifiable chains alongside handshake payloads removes latency and resolver-availability dependencies on constrained or partitioned peers.
- **Explicit Negative Proofs**: Carrying verifiable denial-of-existence proofs alongside positive assertions maps cleanly to capability/identity verification paths where absence of a record must be provable rather than ambiguous.
- **Resumption Boundary Hygiene**: Distinguishing full-handshake proof delivery from resumed-session fast paths avoids redundant wire overhead while preserving cached trust state.

## References

- RFC 9102, "TLS DNSSEC Chain Extension": https://www.rfc-editor.org/info/rfc9102/
