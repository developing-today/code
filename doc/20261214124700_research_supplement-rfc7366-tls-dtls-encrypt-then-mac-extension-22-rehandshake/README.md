# Research Supplement: RFC 7366 TLS & DTLS Encrypt-then-MAC (`encrypt_then_mac(22)`)

- **Batch**: `21513-b158` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B208`-`B210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7366: Encrypt-then-MAC for Transport Layer Security (TLS) and Datagram Transport Layer Security (DTLS)](https://www.rfc-editor.org/info/rfc7366/) ([IETF Datatracker history](https://datatracker.ietf.org/doc/rfc7366/history/), [draft-ietf-tls-encrypt-then-mac-03](https://datatracker.ietf.org/doc/html/draft-ietf-tls-encrypt-then-mac-03)), covering the `encrypt_then_mac(22)` extension, why it fixes TLS/DTLS MAC-then-encrypt padding-oracle vulnerabilities, and rehandshake state-retention rules.

## 2. Motivation: Replacing MAC-then-Encrypt (`B208`)

Legacy TLS (RFC 5246) and DTLS (RFC 6347) non-AEAD CBC cipher suites authenticate plaintext _before_ encrypting it (MAC-then-encrypt). Decryption must therefore process ciphertext and padding before verifying the MAC, which historically enabled repeated padding-oracle and timing attacks. Encrypt-then-MAC computes the MAC over the ciphertext (and record header/IV), allowing receivers to reject tampered records in constant time before any decryption or padding inspection occurs.

## 3. Extension Negotiation (`extension_type = 22`) (`B209`)

- **Single extension avoids cipher-suite explosion**: Rather than duplicating every existing CBC cipher suite, RFC 7366 defines a single TLS/DTLS extension `encrypt_then_mac` with `extension_type = 22` (`0x16`) and an **empty** `extension_data` field.
- **Mutual agreement required**: A client sends `encrypt_then_mac` in `ClientHello`; if the server supports it, it echoes `encrypt_then_mac` in `ServerHello`. Neither peer MUST enable Encrypt-then-MAC unless both sides exchanged the extension.
- **Compatibility with `truncated_hmac`**: Implementations MAY combine Encrypt-then-MAC with the RFC 6066 `truncated_hmac` extension when shorter MAC tags are negotiated.

## 4. Rehandshake Consistency and Modern TLS Context (`B210`)

- **Retain state across rehandshakes**: RFC 7366 Section 3.1 warns that Encrypt-then-MAC status could otherwise change across renegotiations and specifies that implementations SHOULD retain the active Encrypt-then-MAC session state across all rehandshakes for a session.
- **AEAD & TLS 1.3 scope**: AEAD cipher suites (such as AES-GCM and ChaCha20-Poly1305) and all TLS 1.3 cipher suites already provide authenticated encryption natively; RFC 7366 specifically hardens legacy TLS 1.2 / DTLS 1.2 CBC suites when they cannot yet be retired.

## 5. Actionable Engineering & Lint Takeaways

1. **Prefer AEAD suites (TLS 1.3 / TLS 1.2 AES-GCM or ChaCha20-Poly1305) first**: Only retain CBC suites for legacy interoperability.
2. **Require `encrypt_then_mac(22)` whenever TLS 1.2 / DTLS 1.2 CBC suites remain enabled**: Never decrypt unauthenticated CBC padding on exposed endpoints.
3. **Forbid silently downgrading Encrypt-then-MAC during renegotiation**: Enforce consistent session state across rehandshakes.

## 6. References

- [RFC 7366: Encrypt-then-MAC for TLS and DTLS (RFC Editor Info)](https://www.rfc-editor.org/info/rfc7366/)
- [IETF Datatracker: RFC 7366 History](https://datatracker.ietf.org/doc/rfc7366/history/)
- [IETF Datatracker: draft-ietf-tls-encrypt-then-mac-03](https://datatracker.ietf.org/doc/html/draft-ietf-tls-encrypt-then-mac-03)
  Legacy TLS (RFC 5246) and DTLS (RFC 6347) non-AEAD CBC cipher suites authenticate plaintext _before_ encrypting it (MAC-then-encrypt). Decryption must therefore process ciphertext and padding before verifying the MAC, which historically enabled repeated padding-oracle and timing attacks. Encrypt-then-MAC computes the MAC over the ciphertext (and record header/IV), allowing receivers to reject tampered records in constant time before any decryption or padding inspection occurs.
