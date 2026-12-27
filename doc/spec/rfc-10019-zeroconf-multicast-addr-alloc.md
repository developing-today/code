# RFC 10019: Zeroconf Multicast Address Allocation Problem Statement and Requirements

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10019/
- **RFC Number**: 10019
- **Category**: Informational (IETF Stream)
- **Working Group / Area**: PIM (Protocols for IP Multicast) / RTG (Routing)
- **Publication Date**: July 2026
- **DOI**: 10.17487/RFC10019
- **Authors**: N. Karstens (Garmin), D. Farinacci (lispers.net), M. McBride (Futurewei)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Problem Statement and Target Environments (Section 1)

Zero-configuration (zeroconf) multicast networks -- such as marine vessel
networks (sensors, radar, sonar, displays), industrial automation, small-scale
AV networks, and ad hoc sensor networks -- require dynamic allocation of
unique multicast IP addresses without centralized servers or manual operator
configuration.

Existing mechanisms fall short in zeroconf deployments:

- **MADCAP (RFC 2730)**: Relies on a centralized allocation server.
- **Unicast-prefix / Link-scoped IPv6 allocation (RFC 3306, RFC 4489)**: Do
  not adequately prevent link-layer MAC address collisions.
- **RFC 3307**: Provides an IPv6 multicast allocation framework, but requires
  refinement to prevent dynamic group-ID range overlaps (Section 4).

## 2. Link-Layer Address Collisions (Section 2)

Assigning multiple multicast groups that map to the same Ethernet/link-layer
MAC address causes three concrete operational failures:

1. **Host NIC Hardware Filter Bypass**: NICs filter multicast in hardware by
   MAC address; collisions force the OS stack to perform per-packet software
   filtering, raising CPU load.
2. **L2 Multicast Snooping Degradation (RFC 4541)**: Cost-effective L2
   switches often forward multicast strictly by destination MAC rather than
   IP group or SSM; collisions flood high-bandwidth streams onto low-bandwidth
   links.
3. **Switch Hash-Table Bucket Exhaustion**: Fixed-bucket MAC hash tables can
   overflow when colliding multicast MACs hash to the same bucket, causing
   forwarding drops.

## 3. Solution Requirements (Section 3)

### 3.1 Mandatory Requirements (`SHALL`)

| ID      | Requirement                            | Summary                                                                                         |
| ------- | -------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `REQ-1` | Unique Address Assignment              | Assign a unique multicast address at both network (IP) and link (MAC) layers.                   |
| `REQ-2` | Resilience to Single Points of Failure | Decentralized design continuing operation if individual nodes or links fail.                    |
| `REQ-3` | Zero User Configuration                | Operate autonomously without manual or administrator configuration.                             |
| `REQ-4` | Coexistence                            | Coexist with manual assignments and existing dynamic allocation protocols.                      |
| `REQ-5` | Single-Subnet Operation                | Support isolated or link-local single-subnet topologies.                                        |
| `REQ-6` | No External Connectivity               | Require no Internet access or external infrastructure.                                          |
| `REQ-7` | Multiple Host Applications             | Support multiple independent applications allocating and sending on one host.                   |
| `REQ-8` | Collision Detection and Resolution     | Detect and resolve network- and link-layer collisions, including after network partition heals. |

### 3.2 Design Considerations (`SHOULD`)

- `CONS-1` Multi-Subnet Support (routed environments)
- `CONS-2` Standards Compatibility (minimize breaking protocol changes)
- `CONS-3` Cross-Platform Availability (standard host OS primitives)
- `CONS-4` Minimal Dependency on Manufacturing Data (avoid preloaded device tables)
- `CONS-5` Low Overhead (minimal steady-state control traffic)
- `CONS-6` Advertisement (mechanism to advertise and discover allocated groups)
- `CONS-7` Network Topology Independence (resilient to topology/adjacency shifts)

## 4. IPv6 vs. IPv4 Considerations (Sections 4-5)

- **IPv6 (Recommended)**:
  - Ethernet maps the low 32 bits (group ID) of an IPv6 multicast address into
    the link-layer MAC address (RFC 2464, RFC 3307).
  - **Known Gaps in RFC 3307**: Section 4.3 shares the same dynamic group-ID
    range between server-assigned and host-assigned mechanisms, and that range
    overlaps with **Solicited-Node multicast** addresses (RFC 4291 Sec 2.7.1),
    creating link-layer collision risks that future specs must address.
- **IPv4 (Fallback Only)**:
  - Ethernet maps only the lower 23 bits of the 28-bit IPv4 multicast group
    space (RFC 1112 Sec 6.4), so `2^(28-23) = 32` distinct IPv4 multicast
    addresses map to each Ethernet MAC address.
  - New zeroconf designs are recommended to use **IPv6**. Where IPv4 is
    unavoidable, addresses SHOULD be drawn from the Administratively Scoped
    Block (`239.0.0.0/8`), avoiding addresses already used on the network.

## 5. Excluded Solutions, Security, and IANA (Sections 6-7, Appendix A)

- **Excluded Approaches (Appendix A)**: Shrinking the fixed Ethernet multicast
  prefix (breaks deployed hardware/OSes), introducing a DHCP-like dynamic
  IP-to-MAC mapping protocol, or reserving 32 non-overlapping IPv4 multicast
  blocks (discouraged by RFC 5771).
- **Security**: Derived solutions SHALL mitigate accidental or malicious
  address collisions (`REQ-8`) to prevent DoS or traffic misdirection, and
  SHOULD prevent unauthorized address use.
- **IANA Considerations**: None (no IANA actions).
