# Research Supplement: RFC 8831 -- WebRTC Data Channels

- **Track / Cells**: Track B (`B757-B759`)
- **Batch**: `21513-b570` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [RFC 8831: WebRTC Data Channels](https://www.rfc-editor.org/info/rfc8831/)
  - [RFC Editor SCTP Subject Index](https://www.rfc-editor.org/subjects/sctp/)

## 1. Architectural Overview and Protocol Stack

RFC 8831 specifies the non-media data transport layer of WebRTC, enabling peer-to-peer exchange of arbitrary application data between browsers and WebRTC endpoints. The transport stack layers **SCTP over DTLS over UDP/ICE**:

- **DTLS over UDP**: Provides confidentiality, integrity, and privacy for both SCTP user data and SCTP control chunks, sharing the PeerConnection DTLS transport alongside SRTP media channels (DTLS 1.0 per RFC 4347, DTLS 1.2 per RFC 6347, and DTLS 1.3).
- **SCTP over DTLS (RFC 8261)**: Mandatory encapsulation; because SCTP sits above DTLS, SCTP associations in WebRTC are single-homed and rely on ICE (RFC 8445) beneath DTLS for NAT traversal and path management.

## 2. SCTP Transport Features and Required Extensions

WebRTC selects SCTP to support flexible per-channel delivery semantics on a single association without head-of-line blocking across independent channels:

- **Multiple SCTP streams**: Each SCTP stream is a unidirectional logical channel within the association; a bidirectional WebRTC data channel pairs an incoming and outgoing stream with matching stream identifiers.
- **Per-message ordering and reliability**: User messages can be sent ordered or unordered, and with either full reliability or partial reliability (PR-SCTP, RFC 3758 / RFC 7496).
- **Large message interleaving and prioritization**: Using RFC 8260 (`I-DATA` chunks and Weighted Fair Queueing `SCTP_SS_WFQ`) allows large user messages to be interleaved across streams so a single large payload does not monopolize the association, while enabling stream prioritization.
- **Congestion control**: Uses TCP-friendly congestion control, designed to remain modifiable for integration with SRTP media stream congestion control sharing the same PeerConnection.

## 3. Operational and Design Takeaways

1. **Unified NAT traversal**: Multiplexing control, media (SRTP), and data channels (SCTP/DTLS) over the same ICE/UDP transport minimizes firewall and NAT binding overhead.
2. **Tailored channel semantics**: Applications can run reliable ordered control messages alongside unreliable unordered telemetry or game state on the same PeerConnection by configuring distinct data channels.
3. **Interleaving prevents head-of-line stalls**: Negotiating RFC 8260 user message interleaving is essential whenever large binary transfers coexist with low-latency interactive channels.
