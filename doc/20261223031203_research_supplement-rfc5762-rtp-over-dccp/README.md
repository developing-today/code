# RFC 5762: RTP and the Datagram Congestion Control Protocol (DCCP)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b565` (`code-producer-seat`)
- **Cells**: `B751`, `B752`, `B753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

RFC 5762 (_"RTP and the Datagram Congestion Control Protocol (DCCP)"_, authored by Colin Perkins, published April 2010 as a Proposed Standard in the IETF DCCP Working Group, and later updated by RFC 6773 for UDP encapsulation) specifies how the Real-time Transport Protocol (RTP, RFC 3550) and RTP Control Protocol (RTCP) are framed over DCCP (RFC 4340) and negotiated using the Session Description Protocol (SDP) offer/answer model.

## Motivation

Real-time multimedia applications traditionally run RTP over UDP, which provides unreliable, low-latency datagram delivery but lacks built-in congestion control. DCCP provides a congestion-controlled, unreliable datagram transport that lets real-time media applications trade reliability for timeliness while remaining congestion-safe on shared IP networks.

## Framing & Session Architecture (Section 4)

- **RTP Data and RTCP Control Framing**: Defines encapsulation of RTP data packets and RTCP control packets within DCCP datagrams, preserving datagram boundaries without requiring additional stream-framing headers (unlike RTP over TCP).
- **Data/Control Multiplexing**: Supports both separate DCCP connections for RTP and RTCP and single-port multiplexing of RTP and RTCP on one DCCP connection following RFC 5761 rules.
- **RTP Sessions vs. DCCP Connections**: Clarifies semantic mismatches between RTP sessions (which may be multipoint/multicast or unidirectional) and DCCP connections (which are strictly unicast and connection-oriented), guiding connection setup, teardown, and bidirectional media usage.
- **RTP Profile Compatibility**: Covers operation with standard RTP profiles including AVP, SRTP (RFC 3711), AVPF (RFC 4585), and SAVPF (RFC 5124).

## SDP Signaling (Section 5)

RFC 5762 defines SDP signaling extensions for negotiating RTP-over-DCCP sessions (for example, via SIP):

- **Protocol Identification**: Registers SDP transport protocol identifiers for running RTP profiles over DCCP.
- **DCCP Service Codes**: Maps RTP/RTCP media streams to registered DCCP Service Codes so middleboxes and endpoints can identify application intent.
- **Connection Management**: Uses SDP connection setup attributes (active/passive roles) to coordinate which endpoint initiates the DCCP handshake, alongside multiplexing signaling when RTP and RTCP share a connection.
- **NAT Traversal Update**: RFC 6773 subsequently updated RFC 5762's SDP signaling to support DCCP-over-UDP encapsulation (`DCCP-UDP`) for traversing legacy NAT middleboxes.

## Primary Sources

- [RFC Editor: RFC 5762 -- RTP and the Datagram Congestion Control Protocol (DCCP)](https://www.rfc-editor.org/info/rfc5762/)
- [Colin Perkins Publications: RFC 5762 (April 2010)](https://csperkins.org/publications/2010/04/rfc5762/)
