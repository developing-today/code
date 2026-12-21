# Research Supplement: RFC 5746 -- TLS Renegotiation Indication Extension

- **Batch**: `21513-b151` (`code-producer-seat`)
- **Track / Cells**: Track B (`B199`-`B201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 5746: Transport Layer Security (TLS) Renegotiation Indication Extension](https://www.rfc-editor.org/info/rfc5746/) ([Datatracker History](https://datatracker.ietf.org/doc/rfc5746/history/)), explaining how `renegotiation_info` and `TLS_EMPTY_RENEGOTIATION_INFO_SCSV` close the TLS/SSLv3 renegotiation prefix-injection vulnerability (CVE-2009-3555) and why TLS 1.3 removed renegotiation entirely.

## 2. The Prefix-Injection Vulnerability and `verify_data` Binding (`B199`)

In original TLS 1.0-1.2, a renegotiated handshake was cryptographically independent of the preceding handshake. An active MITM could open a TLS connection to a server, inject an unauthenticated plaintext prefix (such as a partial HTTP request), and then splice a victim client's initial `ClientHello` as a **renegotiation** on that existing connection -- causing the server to concatenate the attacker's prefix with the victim's authenticated request/cookies.

RFC 5746 binds every renegotiation cryptographically to the immediately preceding handshake via two state variables (`client_verify_data`, `server_verify_data`, 12 bytes each in TLS 1.0-1.2, 24 bytes concatenated):

- **Initial handshake**: The client signals support by including either an empty `renegotiation_info` extension OR the `TLS_EMPTY_RENEGOTIATION_INFO_SCSV` (`0x00, 0xFF`) signaling cipher suite value in `ClientHello`. A compliant server sets `secure_renegotiation = TRUE` and echoes an empty `renegotiation_info` extension in `ServerHello`.
- **Secure renegotiation**: The client MUST include `renegotiation_info` containing the saved `client_verify_data` (and MUST NOT include the SCSV). The server verifies `client_verify_data`, responds with `renegotiation_info` containing `client_verify_data || server_verify_data`, and both peers abort immediately on any mismatch. Both peers save the new `Finished` `verify_data` values upon completion.

## 3. Legacy (Insecure) Renegotiation Rejection (`B200`)

RFC 5746 Section 4.4 **recommends that servers refuse legacy (insecure) renegotiation** whenever `secure_renegotiation` is `FALSE`:

- If a server permits legacy renegotiation despite the recommendation, it MUST verify that neither `TLS_EMPTY_RENEGOTIATION_INFO_SCSV` nor `renegotiation_info` appears in the renegotiating `ClientHello` (aborting if either is present).
- In modern production deployments, legacy/unprotected renegotiation MUST be disabled unconditionally, and client-initiated renegotiation in TLS 1.2 is generally disabled to prevent CPU-exhaustion DoS.

## 4. Removal in TLS 1.3 and `KeyUpdate` (`B201`)

As summarized in [RFC 9852](https://www.rfc-editor.org/info/rfc9852/) and [draft-ietf-tls-extended-key-update](https://www.ietf.org/archive/id/draft-ietf-tls-extended-key-update-07.html), TLS 1.3 (RFC 8446) **completely removed renegotiation** due to its protocol complexity and attack surface, replacing its two legitimate use cases with narrower primitives: `KeyUpdate` for lightweight symmetric traffic-key rotation and Post-Handshake Authentication (`CertificateRequest`) for delayed client authentication.

## 5. Actionable Engineering & Lint Takeaways

1. **Reject insecure TLS 1.2 renegotiation in TLS server/proxy lints**: Flag OpenSSL `SSL_OP_ALLOW_UNSAFE_LEGACY_RENEGOTIATION` or equivalent flags enabling unauthenticated renegotiation.
2. **Verify `secure_renegotiation` on TLS 1.2 endpoints**: Ensure TLS 1.2 servers advertise empty `renegotiation_info` on initial handshakes and reject client-initiated renegotiation unless strictly required.
3. **Prefer TLS 1.3**: Eliminate renegotiation state machines altogether on TLS 1.3-only endpoints.

## 6. References

- [RFC 5746: Transport Layer Security (TLS) Renegotiation Indication Extension](https://www.rfc-editor.org/info/rfc5746/)
- [RFC 9852: New Protocols Using TLS Must Require TLS 1.3](https://www.rfc-editor.org/info/rfc9852/)
- [IETF Draft: Extended Key Update for TLS 1.3 (Renegotiation Context)](https://www.ietf.org/archive/id/draft-ietf-tls-extended-key-update-07.html)
