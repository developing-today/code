# Research Supplement: RFC 5077 -- Stateless TLS Session Resumption (`SessionTicket`)

- **Batch**: `21513-b171` (`code-producer-seat`)
- **Track / Cells**: Track B (`B226`-`B228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 5077: Transport Layer Security (TLS) Session Resumption without Server-Side State](https://www.rfc-editor.org/info/rfc5077/) (Standards Track, January 2008; J. Salowey, H. Zhou, P. Eronen, H. Tschofenig; obsoletes RFC 4507; later obsoleted for TLS 1.3 by RFC 8446 / RFC 9846). It covers how TLS 1.2 servers offload session state into opaque encrypted client tickets via the `SessionTicket` extension and `NewSessionTicket` handshake message, plus ticket lifetime and key-rotation security requirements.

## 2. `SessionTicket` Extension & `NewSessionTicket` Flow (`B226`)

- **Motivation**: Eliminates per-session server-side RAM caches for high-connection-rate servers, long-lived session caching, and stateless horizontal load balancing across server fleets sharing ticket-protection keys.
- **Wire identifiers**:
  - `SessionTicket` TLS extension: IANA extension type **35**. A client signals support by including an empty `SessionTicket` extension in `ClientHello` (or populated with a previously issued ticket to request resumption).
  - `NewSessionTicket` handshake message: IANA `HandshakeType` **4**. Sent by the server immediately before `ChangeCipherSpec`; `MUST` be sent if the server echoed the `SessionTicket` extension in `ServerHello`.
- **Error cleanup**: If a server accepts a ticket but the subsequent handshake fails, the client `SHOULD` delete that ticket.

## 3. Ticket Lifetime & Server Authority (`B227`)

- **`ticket_lifetime_hint`**: Carried in `NewSessionTicket` as a 32-bit unsigned integer in network byte order (seconds), with `0` reserved to mean unspecified lifetime.
- **Server-enforced validity**: The server remains authoritative over actual ticket validity and `MAY` accept or reject a ticket for a shorter or longer window than `ticket_lifetime_hint`. Clients `SHOULD` discard expired tickets and `MAY` purge them earlier under local policy.

## 4. Cryptographic Protection & Key Rotation (`B228`)

- **Authenticated encryption required**: Because tickets hold session state on untrusted clients, tickets `MUST` be both encrypted and integrity-protected (e.g., strong cipher plus keyed HMAC-SHA-256) with keys of at least 128-bit strength to prevent eavesdropping or forged-ticket impersonation.
- **Strict key hygiene**: Ticket protection keys `SHOULD NOT` be reused for any other purpose, `SHOULD` be rotated regularly (critical for forward secrecy in TLS 1.2), and `SHOULD` be changed whenever the ticket format or cryptographic algorithms change.

## 5. Actionable Engineering Takeaways

1. **Rotate TLS 1.2 session-ticket encryption keys frequently across load-balanced fleets**: Static or long-lived ticket keys undermine forward secrecy even when ECDHE cipher suites are negotiated.
2. **Isolate ticket keys from all other signing/encryption keys**: Prevents cross-protocol oracle attacks against `StatePlaintext`.
3. **Prefer TLS 1.3 (`RFC 8446`) PSK resumption with `(EC)DHE` (`psk_dhe_ke`) where available**: Preserves per-resumption forward secrecy natively rather than relying on TLS 1.2 RFC 5077 ticket-key rotation alone.

## 6. References

- [RFC 5077: Transport Layer Security (TLS) Session Resumption without Server-Side State (IETF RFC Editor)](https://www.rfc-editor.org/info/rfc5077/)
