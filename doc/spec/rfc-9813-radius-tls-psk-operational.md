# RFC 9813 (BCP 243): Operational Considerations for Using TLS Pre-Shared Keys (TLS-PSKs) with RADIUS

## 1. Document Metadata

- **Identifier:** RFC 9813 (BCP 243)
- **Title:** Operational Considerations for Using TLS Pre-Shared Keys (TLS-PSKs) with RADIUS
- **Status:** Best Current Practice (July 2025)
- **Author:** A. DeKok
- **Working Group / Area:** IETF RADEXT, Security (SEC) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9813/
- **Applies To:** RADIUS/TLS (RFC 6614) and RADIUS/DTLS (RFC 7360)

## 2. Purpose and Deployment Boundaries

RFC 9813 provides implementation and operational guidance for deploying TLS Pre-Shared Keys (TLS-PSKs) with RADIUS/TLS and RADIUS/DTLS to ease migration away from legacy RADIUS/UDP without immediately deploying a full client-certificate PKI.

- **Same-organization scope:** Because PSKs are symmetric (either party could impersonate the other), TLS-PSK is RECOMMENDED for replacing RADIUS/UDP within a single organization and NOT RECOMMENDED across unrelated organizational boundaries.
- **No dynamic discovery:** TLS-PSK requires statically known peer addresses/hostnames; dynamic server discovery (RFC 7585) requires certificates.
- **RADIUS layer unchanged:** TLS-PSK operates solely at the (D)TLS transport layer; RADIUS packet encoding and RADIUS/TLS shared-secret requirements (RFC 6614 / RFC 7360) remain unchanged.

## 3. PSK Generation, Entropy, and Separation Rules

- **No cross-version PSK reuse:** Implementations MUST NOT use the same PSK for TLS 1.3 and earlier TLS versions (RFC 8446 Appendix E.7); either provision distinct PSKs, forbid TLS < 1.3, or use RFC 9258 PSK import KDF binding.
- **Length and randomness:** Implementations MUST require PSKs of at least 16 octets, MUST support at least 32 octets, and SHOULD support 64 octets or more. Administrators SHOULD generate at least 24 octets from a cryptographically secure RNG (RFC 8937). Passwords are not acceptable for TLS-PSK.
- **Strict isolation from RADIUS shared secrets:** Any RADIUS shared secret MUST NOT be used as a TLS-PSK (and vice versa). Implementations MUST reject configurations that set both to the same value and label UI/API fields explicitly as `"PSK"` or `"TLS-PSK"`.
- **Per-relationship uniqueness & forward secrecy:** Implementations MUST support unique PSK and PSK Identity per client-server relationship (and dual-role systems MUST NOT reuse PSK Identities between incoming and outgoing connections). TLS-PSK MUST use forward-secret modes (`psk_dhe_ke` for TLS 1.3; `ECDHE_PSK` / ephemeral keying for TLS 1.2). When rotating a PSK, its PSK Identity MUST also change.
- **No TOFU:** Trust-on-first-use (TOFU) for unknown clients is NOT RECOMMENDED; servers should log unknown PSK Identities and source IPs instead.

## 4. PSK Identity Handling and Security

- **Encoding and length:** External PSK Identities SHOULD be UTF-8 (preferably NAI format per RFC 7542, using an opaque token in the user part for privacy since PSK Identities traverse the wire in cleartext). Implementations MUST support PSK Identities of at least 128 octets and handle them safely as undistinguished octets (following RFC 9257 Section 6.1.1 and RFC 8265).
- **Untrusted input validation:** Before any database/LDAP/REST/shell lookup, servers MUST validate or escape incoming PSK Identities (rejecting malformed UTF-8, embedded NUL octets, injection characters, or lengths exceeding a configured maximum between 128 and 1024 octets) and close the TLS connection on failure.
- **Distinguishing external vs. resumption PSKs:** Servers MUST distinguish administratively configured external PSK Identities from TLS 1.3 session-resumption tickets (for example, enforcing UTF-8/NAI for external identities and non-UTF-8 markers such as `0x00` in resumption `key_name`, or maintaining separate lookup tables).

## 5. Client and Server Requirements

### 5.1 RADIUS Clients

- MUST support TLS-PSK with configurable server IP/hostname, PSK Identity, and PSK.
- MUST support `psk_dhe_ke` in TLS 1.3 and recommended cipher suites from RFC 9325 (TLS 1.2) and RFC 8446 Section 9.1 (TLS 1.3).
- MUST close a TLS 1.3 connection if the client offered a PSK and the server did not select it.
- MUST use only one TLS authentication method per client configuration (no silent fallback from failed PSK to certificates).

### 5.2 RADIUS Servers

- **Mandatory source IP filtering:** Servers MUST support configurable allowed source IP ranges (global and/or per-client, supporting overlapping ranges, dynamic client IPs, and multiple PSK Identities behind a single NAT IP). Connections from unauthorized source IPs MUST be rejected before checking any PSK Identity; servers MUST NOT process RADIUS data before authentication succeeds.
- **Stale credential pruning:** Servers SHOULD track last connection time per PSK Identity and automatically invalidate long-inactive credentials.
- **Resumption constraints:** Session resumption for TLS-PSK sessions is NOT RECOMMENDED. If enabled, peers MUST NOT store resumption tickets or cached data longer than 604,800 seconds (7 days), MUST cache authorization state from the initial handshake, and MUST reevaluate policy/IP changes during resumption to prevent TOCTOU bypasses (falling back to a full handshake if safe validation is impossible).
- **Coexistence:** Servers supporting both TLS-PSK and client certificates MUST accept either method concurrently, including from the same source IP address.

## 6. Security and IANA Considerations

- RADIUS transports user credentials and PII for many users; compromising a PSK exposes future sessions (mitigated for past sessions only via forward-secret modes like `psk_dhe_ke` / `ECDHE_PSK`) and allows server impersonation.
- **IANA:** This document has no IANA actions.
