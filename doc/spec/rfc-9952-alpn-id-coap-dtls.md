# RFC 9952: Application-Layer Protocol Negotiation (ALPN) ID for CoAP over DTLS

## Document Metadata

- **RFC Number:** 9952
- **Title:** Application-Layer Protocol Negotiation (ALPN) ID for CoAP over DTLS
- **Category:** Informational (IETF Stream)
- **Working Group / Area:** Constrained RESTful Environments (CORE) / Web and Internet Transport (WIT)
- **Published:** March 2026
- **Authors:** M. S. Lenders (TU Dresden), C. Amsuss, T. C. Schmidt (HAW Hamburg), M. Wahlisch (TU Dresden and Barkhausen Institut)
- **DOI:** `10.17487/RFC9952`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9952/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Motivation

Constrained Application Protocol (CoAP, RFC 7252) runs natively over UDP and uses Datagram Transport Layer Security (DTLS 1.2 per RFC 6347 or DTLS 1.3 per RFC 9147) for transport protection. While CoAP over TCP/TLS (RFC 8323) registered the ALPN identifier `"coap"`, CoAP over DTLS lacked an Application-Layer Protocol Negotiation (ALPN, RFC 7301) protocol identifier.

Service discovery mechanisms such as DNS Service Binding (SVCB, RFC 9460) and Discovery of Designated Resolvers (DNR) rely on the `alpn` SvcParamKey to signal supported application protocols and their underlying transport bindings. Reusing `"coap"` across both TLS (stream-oriented, RFC 8323 framing) and DTLS (datagram-oriented, RFC 7252 framing) would create transport ambiguity. RFC 9952 resolves this gap by registering a dedicated, compact ALPN identifier specifically for CoAP over DTLS.

## 2. Registered ALPN Protocol Identifier

RFC 9952 registers the following entry in the IANA `TLS Application-Layer Protocol Negotiation (ALPN) Protocol IDs` registry (Section 2, Section 4):

| Field                   | Value                |
| ----------------------- | -------------------- |
| Protocol                | CoAP over DTLS       |
| Identification Sequence | `0x63 0x6f` (`"co"`) |
| Length                  | 2 octets             |
| Reference               | RFC 9952             |

### Design Constraints

1. **Transport Separation:** `"co"` identifies exclusively CoAP over DTLS (RFC 7252 framing over DTLS 1.2/1.3). It is distinct from `"coap"`, which identifies CoAP over TLS (RFC 8323).
2. **Constrained-Link Efficiency:** The identifier is intentionally 2 bytes long (`0x63 0x6f`) to minimize byte overhead inside DTLS `ClientHello` and `ServerHello` messages and reduce the likelihood of fragmentation over constrained link layers such as 6LoWPAN (RFC 4944).
3. **DNS SVCB and Service Discovery:** Clients and servers advertise `"co"` in DNS SVCB `alpn` parameters (e.g., `alpn=co` alongside `docpath` for DNS over CoAP in RFC 9953) to signal CoAP-over-DTLS reachability.

## 3. Protocol Handshake and Compatibility Rules

- **No Retroactive RFC 7252 Handshake Mandate:** Unlike CoAP over TLS (RFC 8323 Section 8.2), RFC 9952 does **not** alter RFC 7252's rules regarding the presence or enforcement of the ALPN TLS extension during a DTLS handshake. Existing CoAP-over-DTLS deployments without ALPN negotiation remain conformant.
- **ALPN Extension Negotiation:** When endpoints do send the ALPN extension in DTLS `ClientHello` / `ServerHello`, `"co"` (`0x63 0x6f`) selects CoAP over DTLS per RFC 7301 rules.
- **Default Port Binding:** Unless overridden by a DNS SVCB `port` parameter or explicit URI authority, CoAP over DTLS uses UDP port `5684` (RFC 7252).

## 4. Security Considerations

RFC 9952 introduces no new cryptographic mechanisms and inherits the security considerations of:

- **ALPN (RFC 7301):** In DTLS 1.2, the ALPN extension is transmitted in plaintext inside `ClientHello` and `ServerHello`, exposing the application protocol (`"co"`) to passive on-path observers. DTLS 1.3 (RFC 9147) encrypts `ServerHello` extensions (`EncryptedExtensions`), while `ClientHello` remains exposed unless paired with encrypted handshake extensions.
- **DNS SVCB (RFC 9460):** Relying on unauthenticated DNS SVCB records to select `"co"` exposes clients to downgrade or redirection attacks; DNSSEC validation or authenticated discovery channels SHOULD be used when resolving SVCB records.
- **CoAP over DTLS (RFC 7252 / RFC 9147):** Endpoint authentication, replay protection, and cipher suite selection remain governed by the underlying DTLS specification.

## 5. Implementation Checklist

- [ ] Register `"co"` (`[0x63, 0x6f]`) in DTLS ALPN configuration tables separately from `"coap"` (TLS).
- [ ] Parse and emit `alpn=co` in DNS SVCB / DNR resolver discovery without conflating it with TCP/TLS `"coap"`.
- [ ] Preserve backward compatibility with CoAP-over-DTLS peers that omit the ALPN extension in `ClientHello`.
- [ ] Enforce 2-byte exact byte matching (`0x63 0x6f`) when dispatching multiplexed DTLS listeners.

## 6. Normative and Informative References

- RFC 4944: Transmission of IPv6 Packets over IEEE 802.15.4 Networks
- RFC 6347: Datagram Transport Layer Security Version 1.2
- RFC 7252: The Constrained Application Protocol (CoAP)
- RFC 7301: Transport Layer Security (TLS) Application-Layer Protocol Negotiation Extension
- RFC 8323: CoAP (Constrained Application Protocol) over TCP, TLS, and WebSockets
- RFC 9147: The Datagram Transport Layer Security (DTLS) Protocol Version 1.3
- RFC 9460: Service Binding and Parameter Specification via the DNS (SVCB and HTTPS Resource Records)
- RFC 9953: DNS over CoAP (DoC)
