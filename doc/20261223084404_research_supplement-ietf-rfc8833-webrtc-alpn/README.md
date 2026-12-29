# Research Supplement: IETF RFC 8833 -- Application-Layer Protocol Negotiation (ALPN) for WebRTC

- **Batch**: `21513-b576` (`offset-producer-seat`)
- **Track / Items**: Track B (`B766-B768`)
- **Primary Sources**:
  - IETF RFC 8833 Info Page -- https://www.rfc-editor.org/info/rfc8833/
  - IETF Datatracker RFC 8833 History -- https://datatracker.ietf.org/doc/rfc8833/history/
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Standards Context and Scope

Published in January 2021 by M. Thomson under the IETF RTCWEB Working Group (Proposed Standard, `draft-ietf-rtcweb-alpn`, DOI `10.17487/RFC8833`), RFC 8833 defines Application-Layer Protocol Negotiation (ALPN, RFC 7301) protocol identifiers for Web Real-Time Communication (WebRTC, RFC 8825).

Because WebRTC relies on Datagram Transport Layer Security (DTLS, RFC 6347) to secure peer-to-peer media and data communications, ALPN enables endpoints to positively identify WebRTC usage during the DTLS handshake and distinguish it from other non-WebRTC DTLS protocols sharing similar transport endpoints.

## 2. Registered ALPN Protocol Identifiers

RFC 8833 distinguishes two WebRTC DTLS usage profiles via ALPN labels:

- **`webrtc`**: Identifies a standard WebRTC DTLS session (media and data channels governed by WebRTC transport rules).
- **`c-webrtc`**: Identifies a **confidential** WebRTC DTLS session. It describes the same underlying WebRTC protocol, but the negotiating peers additionally agree to maintain the confidentiality of the media by **not sharing it with other applications** -- specifically protecting media confidentiality from the application that manages session signaling.

## 3. Security and Protocol-Binding Motivation

Using ALPN during the DTLS handshake binds the intended usage profile cryptographically into the handshake transcript rather than relying solely on out-of-band signaling assertions. This allows endpoints to constrain behavior strictly to what is appropriate for the negotiated WebRTC profile and prevents cross-protocol confusion between WebRTC and other DTLS services.

## 4. Transport-Specification Takeaways

1. **Cryptographic Profile Binding**: Transport specs that multiplex multiple application profiles over DTLS/TLS should register and enforce explicit ALPN tokens so protocol-usage intent is authenticated inside the handshake.
2. **Signaling vs. Media Trust Separation**: The `c-webrtc` distinction models a concrete trust boundary where the signaling application is untrusted with raw media payloads, requiring explicit peer agreement before media flows.
3. **Fail-Closed Negotiation**: Implementations enforcing confidential media isolation should verify the negotiated ALPN token before exposing decoded frames or streams to higher-level application APIs.
