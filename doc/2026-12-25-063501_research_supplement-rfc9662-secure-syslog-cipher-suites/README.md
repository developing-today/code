# Research Supplement: IETF RFC 9662 - Updates to the Cipher Suites in Secure Syslog

- **Track / Cells**: Track I (`I880-I882`)
- **Batch**: `21513-b667` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9662, _Updates to the Cipher Suites in Secure Syslog_ (October 2024, Standards Track), https://www.rfc-editor.org/info/rfc9662/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9662 updates the cryptographic transport requirements for TLS-mapped syslog (RFC 5425) and DTLS-mapped syslog (RFC 6012) to align with modern TLS/DTLS security guidance (BCP 195: RFC 8996 and RFC 9325). It deprecates legacy DTLS 1.0, requires DTLS 1.2 for datagram syslog transport, and elevates forward-secret AEAD cipher suites (`TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`) while explicitly bounding legacy CBC fallback (`TLS_RSA_WITH_AES_128_CBC_SHA`) as a temporary, operator-evaluated migration bridge.

## 2. Core Protocol & Security Updates

1. **Mandatory Deprecation of DTLS 1.0**:
   - Aligning with BCP 195 (RFC 8996, RFC 9325), implementations of RFC 6012 `MUST NOT` use DTLS 1.0 (RFC 4347) and `MUST` use DTLS 1.2 (RFC 6347) or newer.
2. **Forward-Secret AEAD Cipher Elevation**:
   - Implementations `SHOULD` offer `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256` to ensure ephemeral key exchange (forward secrecy) and authenticated encryption (AES-GCM), mitigating CBC padding-oracle and key-compromise replay risks.
3. **Explicit Legacy Migration Boundary**:
   - Offering `TLS_RSA_WITH_AES_128_CBC_SHA` is downgraded to `MAY` and scoped strictly to administrator-reviewed migration windows for legacy syslog emitters until those devices can be upgraded.

## 3. Design Implications for `developing-today/code`

- **Audit Log Transport Hardening**: Log forwarding and telemetry ingestion pipelines in `fleet` and hosted workers should forbid TLS/DTLS 1.0/1.1 outright and require AEAD + forward-secret cipher suites by default.
- **Time-Bounded Legacy Compatibility Flags**: Any compatibility fallback for older log emitters must be opt-in, explicitly scoped by peer/endpoint, and surfaced in startup warnings so deprecated CBC suites never linger silently in production configs.
- **Conformance Matrix Coverage**: Transport policy tests should assert rejection of DTLS 1.0 / non-AEAD handshakes unless an explicit migration flag is active.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9662/`), and claims match RFC 9662.
