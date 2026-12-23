# Research Supplement: RFC 8899 -- Datagram Packetization Layer Path MTU Discovery (DPLPMTUD) (B553-B555)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track B (`B553-B555`)
- **Primary Source**: [RFC 8899: Packetization Layer Path MTU Discovery for Datagram Transports](https://www.rfc-editor.org/info/rfc8899/) (September 2020, Proposed Standard; G. Fairhurst, T. Jones, M. Tuxen, I. Rungeler, T. Volker; updates RFC 4960, RFC 4821, RFC 6951, RFC 8085, RFC 8261)

## Overview

RFC 8899 specifies Datagram Packetization Layer Path MTU Discovery (DPLPMTUD), a robust mechanism for datagram transports (such as QUIC, SCTP, SCTP over UDP/DTLS, or UDP Options) to discover the supported Path MTU (PLPMTU) and Maximum Packet Size (MPS) without relying on ICMP Packet Too Big (PTB) messages, which are frequently filtered and cause ICMP black holes in Classical PMTUD (RFC 1191 / RFC 8201).

## Core Requirements and Probing Mechanics

1. **Strict PLPMTU Enforcement and Unfragmented Probes**:
   - A Packetization Layer (PL) MUST NOT send non-probe datagrams larger than the current effective PLPMTU.
   - Probe packets larger than the current PLPMTU MUST be transmitted without network-layer endpoint fragmentation: IPv4 probes MUST set the Don't Fragment (`DF`) bit, and IPv6 probes MUST be sent without source fragmentation (RFC 8201 Section 5.4).
2. **Positive Reception Feedback and Loss Isolation**:
   - The destination PL endpoint MUST provide explicit acknowledgment feedback confirming reception of a probe packet of a given size.
   - Probes SHOULD NOT carry user data requiring retransmission if dropped; if a probe carries user data, the PL must arrange retransmission and remain resilient to probe loss from congestion or link errors.
3. **PTB Validation and Black-Hole Recovery**:
   - Simple implementations MAY ignore ICMP PTB messages altogether; implementations that process PTB messages MUST validate them before adjusting PLPMTU.
   - When the current PLPMTU stops working, DPLPMTUD steps down to a lower PLPMTU/MPS (e.g., `BASE_PLPMTU`) and reconfirms path connectivity; multipath/multihomed transports maintain an independent state machine per path.

## Relevance to `developing-today/code`

- **Black-Hole-Resilient Datagram Framing (`pkgs/id`)**: Probing upward with disposable padding packets and requiring explicit peer acknowledgment avoids silent stalls over VPNs, mobile NATs, and tunnels that drop ICMP PTB messages.
- **Per-Path Sizing State**: Maintaining independent MPS limits per active peer path prevents a constrained relay path from capping throughput on direct LAN peers.

## References

- RFC 8899, "Packetization Layer Path MTU Discovery for Datagram Transports": https://www.rfc-editor.org/info/rfc8899/
