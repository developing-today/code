# RFC 9852: New Protocols Using TLS Must Require TLS 1.3

- **RFC**: [RFC 9852](https://www.rfc-editor.org/info/rfc9852/)
- **Status**: Best Current Practice (BCP 195)
- **Published**: July 2026
- **Working Group / Area**: UTA (Using TLS in Applications) / SEC
- **Authors**: R. Salz, N. Aviram
- **Updates**: RFC 9325
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track A, A940-A942)

## 1. Scope and Applicability

RFC 9852 establishes a Best Current Practice requiring any new protocol that
uses Transport Layer Security (TLS) to specify TLS 1.3 (RFC 9846) as its
default transport security protocol.

- **TLS-Only Scope**: This specification applies strictly to TLS. It does NOT
  pertain to Datagram Transport Layer Security (DTLS) in any version, because
  DTLS 1.3 is not yet widely deployed.
- **No IANA Actions**: RFC 9852 introduces no new registries or code point
  registrations (Section 7).

## 2. Normative Requirements for New Protocols (Section 4)

1. **Default Version**: Any new protocol using TLS MUST specify TLS 1.3
   (RFC 9846) as its default version. Protocols may terminate connections on
   older versions (following the precedent of QUIC in RFC 9001).
2. **Optional Fallback**: New protocol specifications MAY specify TLS 1.2 as
   an additional, non-default option when interoperability constraints require
   it. This reverses the earlier TLS 1.2 preference documented for DNS over TLS
   in RFC 8310.
3. **Client Version Negotiation**: Clients using TLS version negotiation
   SHOULD specify only the minimum acceptable version (`TLS 1.3` or `TLS 1.2`)
   rather than pinning an upper bound, ensuring forward compatibility with
   future TLS versions.

## 3. Updates to RFC 9325 Section 3.1.1 (Section 5)

RFC 9852 formally updates the version selection guidance in RFC 9325
Section 3.1.1 for new protocols using TLS:

| TLS Version | RFC 9325 Requirement | RFC 9852 Updated Requirement        |
| ----------- | -------------------- | ----------------------------------- |
| TLS 1.3     | SHOULD               | MUST (default for new protocols)    |
| TLS 1.2     | MUST                 | MAY (non-default optional fallback) |

## 4. Post-Quantum Cryptography (PQC) Rationale (Section 3)

- Active TLS Working Group work on post-quantum key exchange and
  authentication targets TLS 1.3 and newer versions exclusively.
- TLS 1.2 is frozen for new cryptographic extensions (RFC 9851), making TLS 1.3
  a prerequisite for PQC migration in new application protocols.

## 5. Security Deficiencies of TLS 1.2 (Section 6)

Protocols that permit TLS 1.2 as a non-default option inherit substantial
complexity and attack surface that TLS 1.3 eliminates by design:

- **Renegotiation and Triple Handshake**: Require strict enforcement of the
  renegotiation indication extension (RFC 5746) or complete disabling of
  renegotiation.
- **Weak Key Exchanges**: Static RSA and weak finite-field Diffie-Hellman
  (FFDH) parameters (RFC 10015) expose sessions to Logjam and FREAK downgrade
  attacks.
- **Deprecated Ciphers and Padding Oracles**: RC4 (prohibited by RFC 7465) and
  CBC-mode ciphersuites enable BEAST and Lucky13 timing/padding-oracle attacks.
- **Transcript and Signature Weaknesses**: Legacy hash/signature combinations
  expose handshakes to SLOTH collision attacks.
- **Unencrypted Handshake Metadata**: Server certificates and handshake
  messages are transmitted in cleartext in TLS 1.2, whereas TLS 1.3 encrypts
  handshake messages after ServerHello.

## 6. Conformance Checklist

- [ ] Protocol specification mandates TLS 1.3 (RFC 9846) as default.
- [ ] Any TLS 1.2 allowance is explicitly documented as non-default (`MAY`).
- [ ] Client negotiation specifies only minimum TLS version (`SHOULD`).
- [ ] DTLS applicability is evaluated separately outside RFC 9852 scope.
- [ ] If TLS 1.2 is permitted, RFC 5746, AEAD-only ciphersuites, and ECDHE key
      exchange constraints are enforced.
