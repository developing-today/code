# RFC 9566: Deterministic Networking (DetNet) Packet Replication, Elimination, and Ordering Functions (PREOF) via MPLS over UDP/IP

## Metadata

- **RFC**: 9566
- **Title**: Deterministic Networking (DetNet) Packet Replication, Elimination, and Ordering Functions (PREOF) via MPLS over UDP/IP
- **Published**: April 2024
- **Status**: Informational (IETF DETNET Working Group, Routing Area)
- **Authors**: B. Varga, J. Farkas, A. Malis
- **DOI**: `10.17487/RFC9566`
- **Source**: https://www.rfc-editor.org/info/rfc9566/

## 1. Purpose and Architecture (Sections 1, 3, 4.1)

The DetNet architecture (RFC 8655) provides service protection via Packet Replication (PRF), Packet Elimination (PEF), and Packet Ordering (POF) Functions (collectively PREOF; POF implementation described in RFC 9550). While the DetNet MPLS data plane (RFC 8964) carries sequence numbers in the DetNet Control Word (`d-CW`), the baseline DetNet IP data plane (RFC 8939) lacks an in-packet sequencing field.

RFC 9566 adds end-to-end PREOF support to the DetNet IP data plane without requiring an MPLS forwarding plane by reusing DetNet MPLS-over-UDP/IP (RFC 9025) with **zero F-Labels**:

- **DetNet Service Sub-Layer**: Carries the DetNet Control Word (`d-CW`) for PREOF sequencing and a `Service-ID` (`S-Label`) identifying the DetNet flow and App-flow type.
- **DetNet Forwarding Sub-Layer**: Uses underlay UDP/IP tunnels between overlay DetNet relay nodes, preserving 6-tuple-based DetNet flow identification in RFC 8939 transit nodes.

## 2. Encapsulation, Processing, and Aggregation (Sections 4.2-4.6)

- **Packet Stack**: `IP Header | UDP Header | Service-ID (S-Label) | DetNet Control Word (d-CW) | DetNet App-Flow (Original IP) Packet`.
- **Service-ID Semantics**: `Service-ID` (`S-Label`) values are **receiver-driven** local identifiers provisioned via configuration (e.g., Controller Plane, RFC 8938). Relay nodes may rewrite `Service-ID` values between incoming and outgoing hops, and a replication node (PRF) assigns per-member-flow `Service-ID`, UDP, and IP headers (using the UDP Source Port to uniquely identify the DetNet flow).
- **Flow Aggregation (Section 4.4)**:
  1. **Shared UDP Tunnel**: Multiple DetNet pseudowires share one underlay UDP/IP tunnel (following the same path) and are demultiplexed at the service sub-layer by distinct `Service-ID` values.
  2. **Hierarchical Aggregation**: Prepends an outer `Aggregate-ID` (`A-Label`, a special case of `Service-ID`) and outer `d-CW` ahead of the inner `Service-ID`/`d-CW` tuple, known only to the aggregation and deaggregation endpoints.
- **End-to-End Domain OAM (Section 5)**: Applying MPLS-over-UDP/IP across the entire DetNet IP domain enables reuse of MPLS-based DetNet OAM (RFC 9546).

## 3. Control and Management Plane Parameters (Section 5)

Flow identification and provisioning (aligned with RFC 9016 and the DetNet YANG model) include:

- **Flow Identification**: `Service-ID` to UDP/IP mapping (a single `Service-ID` may map to multiple UDP/IP tuples under PREOF), IPv4/IPv6 Source and Destination Address + prefix length (`0` = ignore), IPv6 Flow Label, IPv4 Protocol / IPv6 last Next Header = `UDP`, optional DSCP list, UDP Source/Destination Ports (exact and wildcard matching required; ranges optional), and optional max outgoing IP packet size for end systems.
- **Service Sub-Layer Config**: App-flow identification, sequence number length, PREOF operation type, member-flow `Service-ID`(s), forwarding sub-layer binding, and service aggregation config.
- **Forwarding Sub-Layer Config**: UDP tunnel parameters and traffic parameters.

## 4. Security and IANA Considerations (Sections 6, 7)

- **Security (Section 6)**: Introduces no new security considerations beyond RFC 8964 (DetNet MPLS) and RFC 9025 (DetNet MPLS over UDP/IP).
- **IANA Considerations (Section 7)**: This document has no IANA actions.
