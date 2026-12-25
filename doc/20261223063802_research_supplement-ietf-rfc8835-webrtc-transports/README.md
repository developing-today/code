# IETF RFC 8835: Transports for WebRTC

## Scope and Context

- **Batch / Track**: `21513-b572` / Track B (`B760-B762`)
- **Primary Specification**: [IETF RFC 8835: Transports for WebRTC](https://www.rfc-editor.org/info/rfc8835/) (H. Alvestrand, RTCWEB WG, January 2021, Standards Track)

## Normative Transport Stack (Section 3.5)

RFC 8835 specifies the transport protocols required for WebRTC endpoints and their traversal of NATs, firewalls, and relays:

- **Media Transport**: Uses Secure RTP (SRTP) per `RFC 8834`, mandating a circuit breaker (`RFC 8083`) and congestion control (`RFC 8836`).
- **Key Exchange**: MUST use DTLS-SRTP (`RFC 8827`). All ICE candidate pairs associated with a single component share one DTLS association (`RFC 8842` Section 6), so only one DTLS handshake occurs even when multiple valid candidate pairs exist.
- **Data Channels**: Endpoints MUST support SCTP over DTLS over ICE (`RFC 8261`, `RFC 8831`), SDP transport negotiation (`RFC 8841`), the SCTP `I-DATA` extension (`RFC 8260`), and the WebRTC data channel setup protocol (`RFC 8832`).
- **Multiplexing and Protocol Identification**: Endpoints MUST support multiplexing DTLS and RTP over the same port pair (`RFC 5764` Section 5.1.2, `RFC 7983`), with all application-layer payloads over the DTLS connection being SCTP packets and protocol identification supplied during the DTLS handshake (`RFC 8833`).

## Bundling, Prioritization, and Traversal Requirements

- **5-Tuple Configurations**: A sending implementation MUST support both **fully bundled** mode (multiplexing all media and data on a single 5-tuple) and **fully unbundled** mode (each media stream on its own 5-tuple and data on its own 5-tuple).
- **Priority Levels (Section 4)**: Media and data flows use exactly four API priority levels (`very-low`, `low`, `medium`, `high`), driving weighted round-robin local packet scheduling when congestion control permits transmission as well as packet DSCP markings.
- **UDP-Blocked Networks & IPv6 Privacy**: Browsers are required to support TURN over TCP and over TLS so sessions survive networks that block UDP. Deprecated temporary IPv6 addresses SHOULD be discarded unless used by an ongoing connection (and MAY be retained across an ICE restart if currently in use).
