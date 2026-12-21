# Research Supplement: RFC 9852 (BCP 195) -- New Protocols Using TLS Must Require TLS 1.3

- **Batch**: `21513-b248` (`code-producer-seat`)
- **Track / Cells**: Track B (`B328`-`B330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

Published in July 2026 as part of BCP 195 (alongside RFC 8996 and RFC 9325), RFC 9852 (Salz and Aviram) updates Section 3.1.1 of RFC 9325 to mandate that all new protocols using TLS MUST require TLS 1.3 as their default. Because DTLS 1.3 is not yet as widely deployed, RFC 9852 explicitly scopes this mandate to TLS only and does not apply to DTLS.

## Normative Updates to RFC 9325

- **TLS 1.3 Mandatory by Default**: Replaces RFC 9325's "TLS 1.3 SHOULD be supported" with "TLS 1.3 MUST be supported" for new TLS-using protocols (for example, QUIC requires TLS 1.3 and terminates connections negotiating older versions).
- **TLS 1.2 Downgraded to Optional Non-Default**: Replaces RFC 9325's "TLS 1.2 MUST be supported" with "TLS 1.2 MAY be supported" only as an additional, non-default fallback where deployment considerations demand it (reversing older profiles such as DNS-over-TLS that defaulted to TLS 1.2).
- **Version Negotiation Expectations**: Clients advertise supported versions in `ClientHello` and servers select the highest mutually supported version; modern TLS libraries expose version-range bounds so protocols can enforce a TLS 1.3 floor cleanly.

## Security, Privacy & Post-Quantum Rationale

- **Default-Safe Cryptography**: TLS 1.3 removes legacy weak primitives, encrypts more handshake metadata (improving privacy), and benefits from formal security proofs without requiring bespoke cipher-suite tuning that TLS 1.2 deployments often get wrong.
- **Post-Quantum Cryptography (PQC) Readiness**: The IETF TLS Working Group is standardizing hybrid and post-quantum key exchange exclusively for TLS 1.3 and later (TLS 1.2 is effectively frozen). Requiring TLS 1.3 ensures new protocols retain a clean migration path to PQC against future Cryptographically Relevant Quantum Computers (CRQCs).

## Primary Sources

- [RFC 9852 -- New Protocols Using TLS Must Require TLS 1.3](https://www.rfc-editor.org/info/rfc9852/)
- [BCP 195 Subseries -- RFC Editor](https://www.rfc-editor.org/info/bcp195/)
- [RFC 9325 -- Recommendations for Secure Use of TLS and DTLS](https://www.rfc-editor.org/info/rfc9325/)
