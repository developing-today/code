# RFC 6773: DCCP-UDP -- UDP Encapsulation for NAT Traversal

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b554` / Track B (`B736-B738`)
- **Primary Sources**:
  - [RFC 6773 -- DCCP-UDP: A Datagram Congestion Control Protocol UDP Encapsulation for NAT Traversal](https://www.rfc-editor.org/info/rfc6773)
  - [RFC Editor Subject Index -- DCCP](https://www.rfc-editor.org/subjects/dccp/)
  - [IETF MMUSIC SDP Multiplexing Attributes -- Section 5.9 (RFC 6773)](https://datatracker.ietf.org/doc/draft-ietf-mmusic-sdp-mux-attributes/17/)

## 1. Purpose and Middlebox Deployment Problem

RFC 6773 (Proposed Standard, November 2012, T. Phelan, G. Fairhurst, and C. Perkins) specifies **DCCP-UDP**, an alternative UDP encapsulation of the Datagram Congestion Control Protocol (DCCP, RFC 4340). Although native DCCP offers congestion-controlled, unreliable datagram delivery well suited to real-time media and online games, deployed Network Address Translators (NATs) and firewalls frequently recognize only TCP and UDP IP protocol numbers and drop native IP-protocol-33 DCCP packets.

RFC 6773 updates both RFC 4340 (DCCP) and RFC 5762 (RTP over DCCP) so DCCP packets can traverse legacy NATs and middleboxes **without requiring any modification or DCCP-specific awareness in those middleboxes**.

## 2. Encapsulation Model and Relation to Companion RFCs

- **UDP Carrier Layer**: DCCP headers and payloads are encapsulated inside standard UDP datagrams so middleboxes treat the flow as ordinary UDP traffic for port translation and pinhole state maintenance.
- **Complementary to Simultaneous-Open (RFC 5596)**: While RFC 5596 (`DCCP-Listen`) and RFC 5597 define native DCCP NAT traversal and NAT behavioral requirements, RFC 6773 addresses environments where middleboxes cannot be upgraded to inspect native DCCP headers at all.
- **SDP / Multiplexing Considerations**: When signaled via SDP alongside RTP/RTCP, IETF MMUSIC guidance notes that multiplexing DCCP-UDP with other protocols on the same UDP port is not standardized and is not recommended due to demultiplexing ambiguity.

## 3. Systems & Transport Engineering Takeaways

- **Ossification Bypass Pattern**: UDP encapsulation (also seen later in QUIC and SCTP-over-UDP) is the pragmatic deployment mechanism for shipping new transport semantics across middlebox-ossified Internet paths.
- **Header Overhead vs. Traversability**: Carrying an 8-byte UDP header plus DCCP header slightly reduces effective MSS/MTU for media frames, so senders must account for encapsulation overhead during path MTU discovery to avoid IP fragmentation.
