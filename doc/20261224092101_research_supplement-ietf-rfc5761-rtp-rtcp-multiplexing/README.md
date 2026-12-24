# IETF RFC 5761: Multiplexing RTP Data and Control Packets on a Single Port

- **Track / Cells**: Track C (`C826-C828`)
- **Batch**: `21513-b625`
- **Primary Source**:
  - [RFC 5761: Multiplexing RTP Data and Control Packets on a Single Port (C. Perkins & M. Westerlund, April 2010, Standards Track)](https://www.rfc-editor.org/info/rfc5761/)

## Overview

Published in April 2010, RFC 5761 updates RFC 3550 (STD 64) and RFC 3551 (STD 65) to specify how RTP data packets and RTP Control Protocol (RTCP) packets can be multiplexed onto a single UDP port. Historically, RTP sessions used separate ports for media and control; multiplexing trades minor demultiplexing work at the RTP layer for significantly simpler NAT traversal, fewer ICE candidates, and reduced firewall pinhole consumption.

## SDP Signaling and Demultiplexing

1. **SDP Attribute (`a=rtcp-mux`)**:
   - Multiplexing is signaled in SDP using the `a=rtcp-mux` attribute.
   - If `a=rtcp-mux` is absent from the SDP answer, the session falls back to separate RTP and RTCP ports (as signaled by `a=rtcp:`), running ICE connectivity checks across both RTP and RTCP candidates.
2. **Distinguishing RTP vs. RTCP**:
   - Section 4 defines payload-type allocation constraints so receivers can unambiguously separate incoming RTP packets from RTCP packets arriving on the same transport address.
3. **Protocol Interactions**:
   - Covers unicast sessions, SIP forking, ICE candidate reduction (Section 5.1.3), header compression interactions (Section 5.1.4), Any-Source Multicast (ASM), and Source-Specific Multicast (SSM) topologies (where receiver-to-source RTCP feedback paths remain RTCP-only).
4. **Subsequent Updates**:
   - Clarified by RFC 8035 (SDP Offer/Answer clarifications for RTP/RTCP multiplexing) and extended by RFC 8858 (`a=rtcp-mux-only` for exclusive multiplexing support).

## Relevance to `developing-today/code`

Documents the transport-port multiplexing rules and SDP `a=rtcp-mux` negotiation semantics required by WebRTC and real-time media engines alongside RFC 7983 (DTLS/SRTP demultiplexing) and RFC 9143 (SDP BUNDLE).
