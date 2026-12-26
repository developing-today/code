# RFC 9961: MPLS Segment Routing Point-to-Multipoint (P2MP) Policy Ping

- **Document:** [RFC 9961](https://www.rfc-editor.org/info/rfc9961/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Area / Working Group:** Routing Area (RTG) / Protocols for IP Multicast (PIM)
- **Published:** April 2026
- **Authors:** H. Bidgoli (Ed., Nokia), Z. Ali (Cisco), Z. Zhang (Juniper), A. Budhiraja (Cisco), D. Voyer (Cisco)
- **DOI:** `10.17487/RFC9961`

## 1. Purpose and Scope

RFC 9961 extends MPLS Point-to-Multipoint (P2MP) Label Switched Path (LSP) ping and traceroute mechanisms (RFC 6425 and RFC 8029) to detect data-plane failures and verify forwarding consistency along SR-MPLS Point-to-Multipoint Policies defined in RFC 9960. SRv6 P2MP Policies are explicitly out of scope.

## 2. Protocol Architecture and Operational Rules

### 2.1 Packet Reuse and CP/PTI Granularity

- **Packet format and port:** Reuses the RFC 8029 MPLS echo request/reply packet format and well-known UDP destination port.
- **Per-CP and per-PTI probing:** Implementations SHOULD support testing each Candidate Path (CP) and each P2MP Tree Instance (PTI) individually, whether active or inactive.
- **Downstream responder requirement (Section 3.1.2):** Any downstream node that understands the incoming Replication-SID MUST process and respond to the MPLS echo request even when the probed CP or PTI is inactive.

### 2.2 Deviations from RFC 6425 (Section 3.1.1)

- **No Egress Address P2MP Responder sub-TLVs:** Because SR P2MP trees are controller-programmed (e.g., PCE) and transit Replication nodes do not maintain Leaf membership lists, Egress Address P2MP Responder sub-TLVs SHOULD NOT be included in echo requests; receiving nodes ignore them if present.
- **Optional traceroute TTL upper limit:** Because the Root node knows the full set of Leaves, configuring a hard TTL upper limit for traceroute is optional.

### 2.3 Unicast Interworking and TTL Mode (Section 3.1.3)

When non-adjacent Replication segments are stitched across intermediate nodes via unicast SR paths:

- **Traceroute:** The ingress node of the intervening unicast SR path MUST operate in MPLS Pipe Mode (RFC 3270) so the unicast transport TTL does not expire before reaching the downstream Replication segment.
- **Ping:** Connectivity verification (ping) MAY use either MPLS Pipe Mode or Uniform Mode.

## 3. Target FEC Stack Sub-TLV Format (IANA Registration)

RFC 9961 registers Sub-Type `41` (`SR MPLS P2MP Policy Tree Instance`) in the IANA "Sub-TLVs for TLV Types 1, 16, and 21" registry under MPLS LSP Ping Parameters (used inside Target FEC Stack TLV Type 1). The sub-TLV identifies a specific PTI (not the enclosing Candidate Path).

### 3.1 Wire Layout

| Field            | Length (Octets) | Encoding / Constraints                                                      |
| ---------------- | --------------- | --------------------------------------------------------------------------- |
| `Address Family` | 2               | IPv4 (`1`) or IPv6 (`2`) only                                               |
| `Address Length` | 1               | `4` (IPv4) or `16` (IPv6)                                                   |
| `Reserved`       | 1               | MUST be set to zero on transmission and ignored on receipt                  |
| `Root`           | 4 or 16         | Root node IPv4 or IPv6 address matching `Address Family` / `Address Length` |
| `Tree-ID`        | 4               | 32-bit unsigned SR P2MP Policy Tree-ID                                      |
| `Instance-ID`    | 2               | 16-bit unsigned PTI Instance-ID                                             |

Total value length is 14 octets for IPv4 (`Root` = 4) or 26 octets for IPv6 (`Root` = 16).

## 4. Security Considerations

RFC 9961 inherits the security considerations of RFC 8029 Section 5, RFC 6425 Section 8, and RFC 4379. Implementations SHOULD rate-limit MPLS LSP ping packets punted to the control plane on the well-known UDP destination port to mitigate control-plane DoS amplification across multicast branches.

## 5. Implementation Checklist

1. Restrict scope strictly to SR-MPLS P2MP Policies (do not apply Sub-Type 41 to SRv6).
2. Encode and parse Target FEC Stack Sub-Type `41` with strict validation of `Address Family` (IPv4/IPv6 only), `Address Length` (4 or 16), zeroed `Reserved` octet, `Root`, 32-bit `Tree-ID`, and 16-bit `Instance-ID`.
3. Allow probing both active and inactive CPs/PTIs and require downstream responders to reply whenever the Replication-SID is recognized.
4. Omit and ignore Egress Address P2MP Responder sub-TLVs.
5. Enforce MPLS Pipe Mode (RFC 3270) at unicast-segment ingress during P2MP traceroute.
6. Apply control-plane rate limiting to incoming LSP ping UDP traffic.
