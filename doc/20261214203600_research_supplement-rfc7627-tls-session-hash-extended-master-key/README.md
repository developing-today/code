# Research Supplement: RFC 7627 -- TLS Session Hash & Extended Master Key Extension

- **Batch**: `21513-b174` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B229`-`B231`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes RFC 7627 (Proposed Standard, September 2015, DOI `10.17487/RFC7627`; authors K. Bhargavan, A. Delignat-Lavaud, A. Pironti, A. Langley, M. Ray; tracked in [`draft-ietf-tls-session-hash-05`](https://datatracker.ietf.org/doc/draft-ietf-tls-session-hash-05) and [`draft-ietf-tls-session-hash-02`](https://datatracker.ietf.org/doc/html/draft-ietf-tls-session-hash-02)), covering the triple-handshake vulnerability in legacy TLS 1.0-1.2 key derivation, extension type `23` (`0x0017`) negotiation, and transcript-bound `session_hash` derivation.

## 2. Triple-Handshake Threat Model (`B229`)

- **Root flaw in legacy TLS 1.0-1.2 derivation**: In standard TLS 1.2 without RFC 7627, the master key is derived only from the premaster key plus `ClientHello.random` and `ServerHello.random`. It omits ciphersuites, server/client certificates, and other handshake parameters.
- **How a triple-handshake attack exploits this**: A malicious server `A` can sit between client `C` and honest server `S`, forwarding `ClientHello`/`ServerHello` randoms while substituting its own certificate chain to `C` and re-encrypting the premaster key for `S`. Because both sessions share identical randoms and premaster material, both connections end up with the exact same master key, enabling session resumption and renegotiation confusion across distinct identities.

## 3. Extension `0x0017` Negotiation & `session_hash` Derivation (`B230`)

- **Wire code point**: IANA assigns TLS ExtensionType `23` (`0x0017`) with an empty `extension_data` payload.
- **Client and server negotiation**: A supporting client MUST include extension `0x0017` in `ClientHello`, and a supporting server receiving it MUST echo extension `0x0017` in `ServerHello` (even during resumption handshakes so negotiation logic stays uniform and clients learn server support).
- **Transcript-bound key derivation**: When negotiated on a full handshake, the PRF uses the extended label and substitutes `session_hash` -- the running hash of the handshake transcript (covering `ClientHello`, `ServerHello`, ciphersuites, and server/client certificates) -- in place of `ClientHello.random + ServerHello.random`. Consequently, any difference in peer identity or negotiated parameters produces a cryptographically distinct master key.

## 4. Compatibility & Implementation Alignment (`B231`)

- **Minimal implementation footprint**: Defining `session_hash` over the same handshake transcript already hashed for `Finished` aligns directly with existing TLS stacks that maintain a running handshake log hash.
- **TLS 1.3 baseline**: While TLS 1.3 natively incorporates the full handshake transcript into its key schedule, enforcing RFC 7627 remains critical for any legacy TLS 1.2 listener or client that permits session resumption or renegotiation.

## 5. Actionable Engineering Takeaways

1. **Require RFC 7627 (`0x0017`) on all TLS 1.2 endpoints that allow session resumption or client certificates**: Blocks triple-handshake identity confusion without changing application protocols.
2. **Audit legacy TLS 1.2 peers during migration**: Reject or disallow resumption when a TLS 1.2 peer omits extension `0x0017`, and prefer TLS 1.3 wherever supported.
3. **Preserve uniform extension echoing in custom TLS proxies or test harnesses**: Always negotiate `0x0017` consistently across full and abbreviated handshakes per Section 5.2.

## 6. References

- [IETF Datatracker: `draft-ietf-tls-session-hash-05` (became RFC 7627)](https://datatracker.ietf.org/doc/draft-ietf-tls-session-hash-05)
- [IETF Datatracker: `draft-ietf-tls-session-hash-02` (Session Hash & Extension 0x0017 Specification)](https://datatracker.ietf.org/doc/html/draft-ietf-tls-session-hash-02)
