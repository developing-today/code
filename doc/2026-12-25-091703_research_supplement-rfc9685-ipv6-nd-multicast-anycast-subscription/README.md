# Research Supplement: IETF RFC 9685 - Listener Subscription for IPv6 Neighbor Discovery Multicast and Anycast Addresses

- **Batch / Track / Cells**: `21513-b672` | Track D | `D889-D891`
- **Primary Source**: [IETF RFC 9685](https://www.rfc-editor.org/info/rfc9685/) (Proposed Standard, November 2024, DOI `10.17487/RFC9685`)
- **Author / WG**: P. Thubert (Ed.); 6LO Working Group, Internet Area
- **Updates / Extends**: Updates RFC 4861, RFC 6550, RFC 6553, RFC 8505, RFC 9010; extends RFC 7400 (6CIO)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Motivation and 6LoWPAN ND Registration Model

Classic IPv6 multicast listener discovery (MLDv2) relies on periodic link-wide multicast queries that force battery-powered 6LoWPAN Nodes (6LNs) to wake up frequently and fail on non-broadcast multi-access (NBMA) wireless meshes. IETF RFC 9685 extends 6LoWPAN Neighbor Discovery (`NS(EARO)` / `EDAR` from RFC 8505) so sleeping or constrained 6LNs can subscribe to IPv6 multicast and anycast addresses proactively during their own wake windows via unicast registration to their 6LoWPAN Router (6LR).

## 2. Protocol Extensions: P-Field, 6CIO, and ARO Status Codes

RFC 9685 introduces a 2-bit **P-Field** (Registered Address Type Indicator) across EARO (bits 2-3), EDAR flags (bits 0-1), and RPL Target Option RTO (bits 2-3):

| P-Field Value | Meaning    | Behavior                                                        |
| ------------- | ---------- | --------------------------------------------------------------- |
| `0`           | Unicast    | Existing RFC 8505 unicast registration semantics                |
| `1`           | Multicast  | Registers 6LN as a listener for the target IPv6 multicast group |
| `2`           | Anycast    | Registers 6LN as a member of the target IPv6 anycast address    |
| `3`           | Unassigned | Reserved for future prefix registration                         |

Additional wire-level allocations and extensions:

- **6CIO Capability Bit 8 (`X` flag)**: Signals router support for RFC 9685 multicast/anycast registration extensions.
- **ARO Status `11` (`Registration Refresh Request`)**: Sent by a router via multicast `NA(EARO)` to `ff02::1` (using lollipop TID values `252..255`) to prompt nodes to refresh registrations after state loss.
- **ARO Status `12` (`Invalid Registration`)**: Rejects malformed or unauthorized multicast/anycast registrations.

## 3. RPL Integration (MOP 5) and Origin Merging

RFC 9685 updates RPL (RFC 6550 / RFC 6553 / RFC 9010) to propagate multicast and anycast subscriptions across multi-hop LLNs:

- **RPL MOP 5**: Defines Non-Storing Mode of Operation with Multicast support via ingress replication, where the RPL Root unicast-encapsulates packet copies down source-routed paths to each transit 6LR serving subscribed listeners.
- **Anycast Routing**: Supported in both Storing and Non-Storing modes, plus an optional MOP 1 brownfield mixed-mode deployment.
- **ROVR Tracking and Lifetime Merging**: The Registration Ownership Verifier (ROVR) MUST be carried in the RPL Target Option (RTO) so routers can distinguish distinct subscribers sharing a multicast/anycast address. When merging multiple subscriptions, a router advertises the longest remaining lifetime, and Transaction ID (TID) freshness checks apply strictly per identical ROVR.

## 4. Reboot Detection (CUO) and Security (AP-ND)

- **Consistent Uptime Option (CUO, ND Option Type 42)**: Carries Uptime Exponent, Uptime Mantissa, `S`/`U` flags, a 12-bit Node State Sequence Indicator (`NSSI`), and `Peer NSSI`. Peers compare uptime and NSSI deltas to detect silent router/node reboots and trigger targeted state resynchronization.
- **Authorization via AP-ND (RFC 8928)**: Multicast and anycast registrations leverage Address-Protected Neighbor Discovery (AP-ND) with pre-provisioned shared key pairs and ROVRs so unauthorized nodes cannot hijack anycast delivery or flood multicast listener tables.

### Relevance to `developing-today/code`

- Offers a compact reference design for low-power mesh and edge discovery protocols: replace polling queries with node-initiated unicast subscriptions, tag origin ownership per subscriber (`ROVR`) when merging shared group state, and include monotonic uptime/sequence markers (`CUO`) to detect silent peer restarts.
