# Research Supplement: RFC 4336 -- Problem Statement for DCCP

- **Batch**: `21513-b563` (Track B, items `B748-B750`)
- **Primary References**:
  - [RFC 4336 Info Page](https://www.rfc-editor.org/info/rfc4336/)
  - [Datagram Congestion Control Protocol Overview](https://en.wikipedia.org/wiki/Datagram_Congestion_Control_Protocol)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Core Problem Space

RFC 4336 (Informational, March 2006, S. Floyd, M. Handley, and E. Kohler) articulates the problem statement motivating the Datagram Congestion Control Protocol (DCCP, RFC 4340). Real-time and timing-sensitive applications -- such as streaming media, Internet telephony, and multiplayer online games -- prefer timely delivery of fresh datagrams over TCP's head-of-line-blocking retransmissions, which cause playback stalls and rebuffering. Yet running uncongested UDP flows risks Internet congestion collapse (RFC 2914, RFC 3714) and lacks standard firewall/NAT connection state and parameter negotiation.

## 2. Evaluation of Architectural Alternatives (Section 3)

RFC 4336 systematically evaluates why congestion control for unreliable datagrams should live in a dedicated transport protocol rather than other layers:

1. **Above UDP (Section 3.1)**: Pushing congestion control into every application places a heavy implementation burden on application developers, complicates Explicit Congestion Notification (ECN) access and verification, and makes it easier for misbehaving implementations to evade congestion control.
2. **Below UDP (Section 3.2)**: Approaches like the Congestion Manager require either application-level feedback hooks or a new shim layer below UDP without standardized connection setup/teardown semantics.
3. **Modifying TCP, SCTP, or RTP (Section 3.3)**: Removing reliability from TCP breaks middlebox assumptions; SCTP's partial-reliability extension (RFC 3758) carries multi-streaming/reliability machinery not needed by lightweight datagram flows; RTP is not a general-purpose transport layer.

## 3. Design Requirements for DCCP

From this analysis, RFC 4336 distills key design goals realized in RFC 4340:

- Reliable connection setup and teardown (enabling stateful firewall/NAT traversal) paired with unreliable datagram delivery.
- Pluggable congestion control profiles (CCIDs) and optional ECN support.
- Low per-packet header overhead and protocol complexity.
- Built-in server DoS resistance (such as stateless SYN-flood protection) and long (48-bit) packet sequence numbers to resist blind packet-injection and reset attacks.

## 4. Relevance to developing-today/code

For real-time streaming, media transport, and low-latency telemetry protocols in `developing-today/code`:

1. Never deploy unthrottled UDP flows over shared or WAN links; either adopt a congestion-controlled datagram transport (QUIC datagrams / WebRTC / DCCP) or enforce explicit rate/ECN feedback.
2. Separate connection-lifecycle reliability (handshake, feature negotiation, teardown) from payload retransmission semantics so latency-sensitive frames do not suffer head-of-line blocking.
