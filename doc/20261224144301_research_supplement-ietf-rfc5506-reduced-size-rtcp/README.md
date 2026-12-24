# Research Supplement: IETF RFC 5506 -- Reduced-Size RTCP

- **Batch / Cells**: `21513-b636` (Track B: `B841-B843`)
- **Primary Source**: I. Johansson and M. Westerlund, _Support for Reduced-Size Real-Time Transport Control Protocol (RTCP): Opportunities and Consequences_, IETF RFC 5506 (Proposed Standard, April 2009, DOI `10.17487/RFC5506`) -- https://www.rfc-editor.org/info/rfc5506/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Protocol Motivation and Scope

RFC 3550 Section 6.1 requires all RTCP packets to be sent as compound RTCP packets beginning with a Sender Report (SR) or Receiver Report (RR) and including at least an SDES CNAME item. In RTP/AVPF (RFC 4585) sessions that send timely feedback (such as NACK, PLI, or codec control messages), prepending SR/RR and SDES headers adds at least 32 bytes (RR + SDES) or 52 bytes (SR + SDES) of overhead to every feedback packet.

RFC 5506 relaxes the compound packet rule strictly for **early** and **immediate** RTCP feedback packets in AVPF sessions, defining **Reduced-Size RTCP** packets that omit the mandatory SR/RR and SDES CNAME prefix while preserving full compound RTCP for all Regular RTCP transmissions.

## 2. Core Normative Rules

1. **Regular vs. Early/Immediate Distinction**:
   - All **Regular RTCP** packets MUST continue to follow RFC 3550 compound formatting (SR/RR + SDES CNAME) so that RTCP group-size estimation, SSRC discovery, and lip-synchronization metadata remain intact.
   - **Reduced-Size RTCP** packets are permitted only for AVPF early or immediate feedback packets when explicitly negotiated.
2. **SDP Negotiation (`a=rtcp-rsize`)**:
   - Support for Reduced-Size RTCP is signaled in SDP using the media-level attribute `a=rtcp-rsize`.
   - Senders MUST NOT transmit Reduced-Size RTCP packets unless the receiver has indicated support via `a=rtcp-rsize` (or an equivalent out-of-band signaling mechanism).
3. **Packet Validation and Middlebox Considerations**:
   - RFC 3550 Appendix A.2 validity checks expect the first packet in a compound RTCP datagram to have payload type 200 (SR) or 201 (RR). Receivers supporting RFC 5506 must update validity checks to accept non-SR/RR leading payload types (such as transport-layer feedback PT 205, payload-specific feedback PT 206, or XR PT 207).
   - Middleboxes, NATs, and firewalls that inspect RTCP headers for PT 200/201 may drop Reduced-Size RTCP packets; implementations must remain resilient to loss of early feedback packets.
4. **Security, Multiplexing, and Compression Interactions**:
   - Under SRTP/SRTCP (RFC 3711), Reduced-Size RTCP packets are encrypted and authenticated identically to compound RTCP packets, still carrying the SRTCP index and authentication tag.
   - When RTP and RTCP are multiplexed on the same port (RFC 5761), Reduced-Size RTCP payload types must remain disjoint from negotiated RTP payload types (typically keeping RTP PT outside 64-95 or 72-76 depending on RTCP PT range).
   - Header compression schemes (such as ROHC) benefit from smaller, single-purpose RTCP feedback datagrams over bandwidth-constrained links.

## 3. Specification and Implementation Checklist

- **Signaling parser**: Parse and emit `a=rtcp-rsize` at media level in SDP offer/answer; default to compound-only when absent.
- **RTCP scheduler**: Gate Reduced-Size serialization strictly on AVPF early/immediate transmission modes; enforce full compound SR/RR + SDES on regular intervals.
- **RTCP demuxer / validator**: Accept single RTCP feedback packets without requiring a leading SR (200) or RR (201) when `rtcp-rsize` is active, while still validating version (`V=2`), length bounds, and padding bits.
- **Telemetry**: Track counts of compound vs. reduced-size packets sent/received and bytes saved per feedback burst.
