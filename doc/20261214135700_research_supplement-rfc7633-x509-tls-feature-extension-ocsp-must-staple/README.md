# Research Supplement: RFC 7633 -- X.509v3 TLS Feature Extension (OCSP Must-Staple)

- **Batch**: `21513-b160` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B211`-`B213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7633: X.509v3 Transport Layer Security (TLS) Feature Extension](https://www.rfc-editor.org/info/rfc7633/) (P. Hallam-Baker, Standards Track, October 2015), covering how X.509 certificates declare required TLS extensions (most notably `status_request` / OCSP Must-Staple), backward-compatibility criticality rules, and operational failure modes.

## 2. Downgrade Prevention & `status_request` (`B211`)

- **Closing soft-fail revocation gaps**: Standard TLS handshakes allow an active attacker to strip or omit OCSP stapling (`status_request`) and force clients into soft-fail or online OCSP fallback. RFC 7633 embeds a list of required TLS extension identifiers directly inside the CA-signed X.509 certificate.
- **Relying-party enforcement**: When an end-entity certificate carries the TLS Feature extension naming `status_request` (Section 4.2.3.1), a compliant client MUST reject the certificate if the server fails to deliver a valid stapled OCSP response during the handshake.

## 3. Criticality and RFC 5280 Compatibility (`B212`)

- **Non-critical by default**: RFC 7633 specifies that the TLS Feature extension SHOULD NOT be marked critical. Under RFC 5280, relying parties that encounter an unrecognized critical extension MUST reject the certificate, so marking TLS Feature critical breaks backward compatibility with older validators unless hard rejection is explicitly desired.
- **Lifecycle sensitivity (Section 4.3)**: Advertising a TLS Feature extension alters relying-party expectations immediately upon deployment; particular care is required at the start of a certificate lifecycle so servers already have a fresh stapled response cached before serving the new certificate.

## 4. Security Boundaries & Denial-of-Service Hazards (`B213`)

- **Denial-of-service blast radius (Section 5.2)**: Because compliant clients hard-fail when a required staple is missing or expired, a CA OCSP responder outage or a misconfigured reverse-proxy staple cache turns an otherwise valid certificate into a full service outage.
- **Explicit non-goal -- cipher suites (Section 5.3)**: RFC 7633 explicitly states that the TLS Feature extension does NOT protect against cipher suite downgrade attacks; cipher suite negotiation integrity remains the responsibility of the TLS protocol itself.

## 5. Actionable Engineering & PKI Takeaways

1. **Prefetch and monitor OCSP staples before enabling Must-Staple**: Verify automated staple refresh, cache persistence across restarts, and alerting well ahead of `nextUpdate` expiry.
2. **Keep TLS Feature non-critical unless targeting a closed fleet**: Avoid breaking legacy clients that do not recognize the extension OID.
3. **Never rely on TLS Feature for cipher-suite policy**: Enforce TLS 1.3 / cipher suites via TLS stack configuration rather than X.509 extensions.

## 6. References

- [RFC 7633: X.509v3 Transport Layer Security (TLS) Feature Extension (RFC Editor)](https://www.rfc-editor.org/info/rfc7633/)
