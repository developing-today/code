# Research Supplement: RFC 9242 -- Intermediate Exchange in the Internet Key Exchange Protocol Version 2 (IKEv2)

- Track: Track B (`B511-B513`)
- Batch: `21513-b385`
- Primary Source: Valery Smyslov, _Intermediate Exchange in the Internet Key Exchange Protocol Version 2 (IKEv2)_, IETF RFC 9242 (Proposed Standard, May 2022).
- Reference URL: https://www.rfc-editor.org/info/rfc9242/

## 1. Problem Statement and Protocol Role

In base IKEv2 (RFC 7296), IKE fragmentation (RFC 7383) cannot be used during the initial `IKE_SA_INIT` exchange because `IKE_SA_INIT` is unencrypted. Large payloads required before IKE SA establishment -- notably post-quantum key exchange payloads (RFC 9370, ML-KEM) -- would therefore risk IP-level fragmentation and packet drops.

RFC 9242 defines a generic `IKE_INTERMEDIATE` exchange (IANA Exchange Type `43`) that runs one or more times _between_ `IKE_SA_INIT` and `IKE_AUTH`. Because `IKE_INTERMEDIATE` messages carry an Encrypted (`SK`) payload protected by keys derived from `IKE_SA_INIT`, they can leverage standard RFC 7383 IKE fragmentation and are protected against passive eavesdroppers.

## 2. Negotiation and Keying Progression

1. **Negotiation (Section 3.1)**: The initiator includes the status notification `INTERMEDIATE_EXCHANGE_SUPPORTED` (Notify Message Type `16438`, Protocol ID `0`, SPI Size `0`, empty Notification Data) in `IKE_SA_INIT`; if supported, the responder echoes it. Implementations `MUST` ignore non-empty Notification Data if unrecognized.
2. **Encryption and Key Chaining (Section 3.3.1)**: Each `IKE_INTERMEDIATE` exchange is encrypted and integrity-protected with the most recently computed `SK_e[i/r]` and `SK_a[i/r]` keys (initially from `IKE_SA_INIT`, updated whenever an intermediate exchange performs an additional key exchange).
3. **Deferred Authentication (`IntAuth`, Section 3.3.2)**: `IKE_INTERMEDIATE` messages are not authenticated until `IKE_AUTH` completes. Peers accumulate `IntAuth_[i/r]` over each intermediate exchange using `SK_p[i/r]` and fold the resulting digest into the signed octets verified during `IKE_AUTH`.

## 3. Session Resumption and Error Handling

- **Resumption (`IKE_SESSION_RESUME`)**: Support for `IKE_INTERMEDIATE` is never stored inside a session resumption ticket; it is re-negotiated fresh on each `IKE_SESSION_RESUME` exchange.
- **Unauthenticated Error Caution**: Because `IKE_INTERMEDIATE` completes prior to peer authentication, implementations must handle errors cautiously to avoid DoS amplification.
- Primary Source: Valery Smyslov, _Intermediate Exchange in the Internet Key Exchange Protocol Version 2 (IKEv2)_, IETF RFC 9242 (Proposed Standard, May 2022).
  RFC 9242 defines a generic `IKE_INTERMEDIATE` exchange (IANA Exchange Type `43`) that runs one or more times _between_ `IKE_SA_INIT` and `IKE_AUTH`. Because `IKE_INTERMEDIATE` messages carry an Encrypted (`SK`) payload protected by keys derived from `IKE_SA_INIT`, they can leverage standard RFC 7383 IKE fragmentation and are protected against passive eavesdroppers.
