# RFC 9772: Active OAM for Generic Network Virtualization Encapsulation (Geneve)

- **Batch**: `21513-b691` (Track G, cells `G913-G915`)
- **Primary Source**: [RFC 9772](https://www.rfc-editor.org/info/rfc9772/) -- _Active Operations, Administration, and Maintenance (OAM) for Use in Generic Network Virtualization Encapsulation (Geneve)_, G. Mirsky, S. Boutros, D. Black, S. Pallagatti, NVO3 WG, Standards Track (Proposed Standard), May 2025.
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and In-Band OAM Model

RFC 9772 defines requirements and an IP-encapsulation framework for active OAM protocols (such as ICMP/ICMPv6, BFD per RFC 5880 / RFC 9521, and STAMP per RFC 8762) operating between Geneve tunnel endpoints (Network Virtualization Edges, NVEs) over a Geneve overlay (RFC 8926). End-to-end testing between tenant systems is explicitly out of scope.

**In-band OAM** in RFC 9772 means an active or hybrid OAM method (RFC 7799) that traverses the same links and interfaces and receives the same QoS treatment as the monitored object (either an entire Geneve tunnel or a specific tenant flow within a tunnel).

## 2. Five Mandatory Requirements for Geneve Active OAM (Section 2.1)

1. **Requirement 1 (Fate Sharing)**: Geneve OAM test packets MUST share fate with monitored data traffic -- in-band along the same overlay and transport forward path. Tunnel-wide monitoring may share fate with a subset of tenant flows; per-tenant-flow monitoring MUST share fate with that specific flow.
2. **Requirement 2 (Underlay Indistinguishability)**: Underlay encapsulation of OAM control packets and data packets MUST be indistinguishable to underlay transit nodes.
3. **Requirement 3 (Unambiguous Endpoint Identification)**: Presence of an OAM control message MUST be unambiguously identifiable to Geneve functionality at tunnel endpoints.
4. **Requirement 4 (No Tenant Leakage)**: OAM test packets MUST NOT be forwarded to any tenant system.
5. **Requirement 5 (Entropy Encoding)**: There MUST be a mechanism to encode entropy into underlay forwarding so OAM packets follow the same ECMP/load-balanced paths as transit data flows.

## 3. Management VNI and Control Channel Semantics (Section 2.2)

- **Management VNI**: To satisfy Requirement 4 for tunnel-wide defect detection and localization, OAM test packets SHOULD be sent on a VNI with no attached tenants (the **Geneve control channel**). A configured VNI MAY be used, and default **VNI = 1** is RECOMMENDED as the Management VNI.
- **Strict Tenant Isolation**: The Geneve control channel MUST NOT carry tenant data. A conforming system MUST NOT forward any packet received on the control channel to a tenant. A control-channel packet MUST be forwarded if and only if it is sent onto the control channel of a concatenated Geneve tunnel; otherwise it MUST be terminated locally.
- **Termination Point**: The Management VNI SHOULD terminate on the **tenant-facing side** of Geneve encapsulation/decapsulation (per RFC 8014 Section 4), NOT as a DC-network-facing shortcut, so that active OAM probes (e.g., ICMP Echo Request/Reply with RFC 4884 extensions) exercise the real Geneve encap/decap hardware path.
- **Per-Flow Monitoring**: When diagnosing a specific tenant VNI experiencing loss while other VNIs are healthy, test packets are sent using that tenant's VNI value (as realized for BFD in RFC 9521).

## 4. IP/UDP Encapsulation and Wire Invariants (Section 2.3)

Encapsulation stack: `Outer IPvX -> Outer UDP -> Geneve Header -> Inner IPvX -> Inner UDP (or ICMP/ICMPv6) -> Active OAM Packet`.

| Field                          | Normative Requirement                                                                                                                             |
| :----------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| Geneve Protocol Type           | MUST be `0x0800` (IPv4) or `0x86DD` (IPv6) for IP-encapsulated active OAM.                                                                        |
| Inner Destination IP (IPv4)    | MUST be loopback `127.0.0.1/32`.                                                                                                                  |
| Inner Destination IP (IPv6)    | MUST be selected from the Dummy IPv6 Prefix `100:0:0:1::/64` (per RFC 9780), a source-only destination triggering local exception/reply handling. |
| Inner Source IP                | IP address of the originating NVE.                                                                                                                |
| Inner TTL / Hop Limit          | MUST be set to `255` (GTSM, RFC 5082).                                                                                                            |
| Receiver TTL / Hop Limit Check | Receiver MUST drop any IP/UDP-encapsulated active OAM Geneve packet whose inner TTL/Hop Limit is not `255`.                                       |
| Inner UDP Destination Port     | Identifies the specific active OAM protocol (e.g., BFD, STAMP).                                                                                   |

## 5. Security & IANA Considerations (Sections 3 & 4)

- Inherits Geneve security considerations from RFC 8926.
- **Control-Plane Rate Limiting**: Systems MUST provide rate-limiting controls on Geneve OAM packets punted to the Geneve control plane to prevent control-plane overload / DoS.
- **GTSM Enforcement**: Any received Geneve OAM packet with inner TTL / Hop Count != `255` MUST be discarded.
- **IANA Considerations (Section 3)**: RFC 9772 defines no IANA actions.

## 6. Conformance Checklist for `developing-today/code`

1. **Overlay Health Probes & Fate Sharing**: Any tunnel/relay health-check design in `developing-today/code` SHOULD preserve underlay indistinguishability and entropy parity with data flows so probes detect real ECMP/path faults.
2. **Control-Channel Isolation**: Management/control channels MUST enforce hard non-forwarding to application/tenant payloads and terminate after full encap/decap processing.
3. **Strict GTSM & Control-Plane Budgeting**: Any active OAM/probe receiver MUST enforce exact TTL/Hop-Limit validation (`255`) and bounded control-plane punt rate limits.
