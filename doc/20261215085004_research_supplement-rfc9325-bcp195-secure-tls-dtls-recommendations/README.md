# RFC 9325 (BCP 195): Recommendations for Secure Use of TLS and DTLS

- **Track / Cells**: Track B (`B262`, `B263`, `B264`)
- **Batch**: `21513-b198` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Protocol Version Baseline (Obsoleting RFC 7525)

RFC 9325 (part of BCP 195, obsoleting RFC 7525 and updating RFCs 5288 and 6066) modernizes deployment requirements for TLS and DTLS:

- **TLS / DTLS floor**: Implementations MUST NOT negotiate legacy TLS 1.0/1.1 or **DTLS 1.0** (RFC 4347), and MUST support **TLS 1.2 / DTLS 1.2** (RFC 6347) as the minimum interoperable baseline.
- **TLS 1.3 / DTLS 1.3 preference**: Implementations SHOULD support **TLS 1.3 / DTLS 1.3** (RFC 9147) and, when implemented, MUST prefer negotiating 1.3 over earlier versions.
- **No mixed cleartext fallback**: Combining unprotected and TLS-protected communication exposes endpoints to SSL-stripping attacks because initial plaintext negotiation lacks integrity protection.

## 2. Cipher Suite Hygiene, Forward Secrecy, and Session Resumption

- **Forbidden cipher suites**:
  - MUST NOT negotiate `NULL` encryption (no confidentiality).
  - MUST NOT negotiate `RC4` (cryptographic weaknesses per RFC 7465; already banned in DTLS).
  - MUST NOT negotiate cipher suites offering **less than 112 bits** of effective security (including 40-bit/56-bit export ciphers).
- **Recommended floor & forward secrecy**:
  - SHOULD NOT negotiate algorithms offering **less than 128 bits** of effective security (evaluating algorithms like 3DES by their effective 112-bit strength under meet-in-the-middle attacks rather than nominal 168-bit key size).
  - SHOULD NOT negotiate static RSA key transport (`TLS_RSA_WITH_*`) because it lacks **forward secrecy**.
- **Session ticket key rotation**: To preserve forward secrecy in TLS 1.2 resumption, servers SHOULD rotate ticket-encryption keys regularly and SHOULD NOT resume sessions older than two ticket-key rotation periods.
- **Handshake footprint reduction** (Section 3.3.1): Recommends compact keys (e.g., ECDSA), limiting unnecessary certificate names/extensions, and using certificate compression where supported.

## 3. Primary Sources

- RFC 9325 (BCP 195) -- Recommendations for Secure Use of TLS and DTLS: https://www.rfc-editor.org/info/rfc9325/
