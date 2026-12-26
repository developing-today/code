# RFC 9856: Multicast Source Redundancy in EVPNs

- **RFC**: [RFC 9856](https://www.rfc-editor.org/info/rfc9856/)
- **Status**: Proposed Standard
- **Published**: September 2025
- **Working Group / Area**: BESS (BGP Enabled ServiceS) / RTG
- **Authors**: J. Rabadan (Ed.), J. Kotalwar, S. Sathappan, Z. Zhang, W. Lin
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track E, E940-E942)

## 1. Problem Statement and Single Flow Groups (SFGs)

RFC 9856 extends EVPN intra-subnet (RFC 9251) and Optimized Inter-Subnet
Multicast (OISM, RFC 9625) procedures to suppress duplicate IP multicast
traffic when multiple redundant G-sources transmit identical flows into a
tenant domain.

- **Single Flow Group (SFG)**: Represented either as `(*,G)` (any source to
  group `G` is a redundant G-source) or as `(S,G)` where `S` is a
  variable-length IPv4/IPv6 source prefix.
- **Supported P-Tunnels**: Ingress Replication (IR), Assisted Replication
  (AR, RFC 9574), BIER (RFC 8296), mLDP, and P2MP RSVP-TE.
- **Multi-Homed Sources**: When multi-homing is used for a G-source, EVPN
  multi-homed Ethernet Segments (ESes) MUST be used so only one upstream PE
  forwards each stream.

## 2. BGP EVPN Protocol Extensions and IANA Allocations (Sections 3, 5.2, 7)

| Registry                                           | Bit | Name                      | Semantics                                                                                     |
| -------------------------------------------------- | --- | ------------------------- | --------------------------------------------------------------------------------------------- |
| Multicast Flags Extended Community (RFC 9251)      | `4` | `Single Flow Group` (SFG) | Set in S-PMSI A-D routes carrying `(*,G)` or `(S,G)` SFG state                                |
| EVPN ESI Label Extended Community Flags (RFC 9746) | `5` | `ESI-DCB`                 | Indicates the ESI label in an EVPN A-D per ES route is a Domain-wide Common Block (DCB) label |

- **ESI Label Extended Community in S-PMSI A-D Routes**: Allowed multiple times
  alongside an EVPN S-PMSI A-D route (with distinct ESI label values) for Hot
  Standby. Only the ESI label value is relevant; the Flags field MUST be set to
  `0x00` on transmission and MUST be ignored on reception.

## 3. Warm Standby (WS) Solution (Section 4)

Upstream PE-based redundancy requiring **no downstream PE upgrades**:

1. **Signaling**: Upon receiving the first packet for a configured SFG, an
   upstream PE MUST advertise an S-PMSI A-D route for `(*,G)` or `(S,G)` with
   `BD-RT` (and `SBD-RT` in OISM), the `SFG` flag in the Multicast Flags
   Extended Community, and the Designated Forwarder Election Extended Community
   (RFC 8584). Omit the PMSI Tunnel Attribute for IR, AR, or BIER. Withdraw the
   route when traffic ceases (inactivity timer RECOMMENDED).
2. **Single Forwarder (SF) Election**: Upstream PEs receiving matching SFG
   S-PMSI A-D routes (matching tenant, source length/address, group
   length/address) elect a Single Forwarder using a consistent DF Election
   Algorithm (e.g., Preference-based Election, RFC 9785). In OISM networks, the
   Default DF Election Algorithm MUST NOT be used when redundant G-sources span
   BDs with different Ethernet Tags. Algorithm/capability mismatch tie-breaker:
   lowest PE Originator IP address.
3. **Upstream RPF Check**:
   - **Non-SF PEs**: MUST discard all SFG packets received on local ACs.
   - **Single Forwarder PE**: MUST forward SFG packets from one (and only one)
     local AC.

## 4. Hot Standby (HS) Solution (Section 5)

Downstream PE-based redundancy delivering fast failover at higher core
bandwidth cost:

1. **S-ESI Association**: Every redundant G-source (single-homed or
   multi-homed) MUST be associated with an ES (`S-ESI`) on upstream PEs, with
   ESI labels allocated from a Domain-wide Common Block (DCB, RFC 9573) or
   context-specific label space.
2. **DCB Extensions (Section 5.2)**: RFC 9856 allows DCB-allocated ESI labels
   with IR tunnels and on PEs not using DCB-allocated PMSI labels, signaled via
   the `ESI-DCB` flag (bit 5) or Context-Specific Label Space ID Extended
   Community.
3. **Control Plane**: Upstream PEs advertise S-PMSI A-D routes on **configuration**
   (not traffic arrival) carrying the `SFG` flag and S-ESI Label Extended
   Communities, plus EVPN ES and A-D per ES/EVI routes (carrying `SBD-RT` in
   OISM for mass withdrawal).
4. **Data Plane & Downstream RPF**: Upstream PEs push the DCB S-ESI label to
   the bottom of the stack on all SFG packets (including across IR/AR tunnels
   to all tenant PEs). Downstream PEs select a primary `S-ES` by local policy
   and install an ingress RPF filter that discards SFG packets carrying any
   non-primary S-ESI label.
5. **Failover & BFD (Section 5.3)**: Withdrawal of the last A-D per EVI or A-D
   per ES route for the primary `S-ES` triggers immediate primary switchover
   (with cross-tenant mass withdrawal). Multipoint BFD (RFC 9780) MAY also
   monitor multipoint tunnels via the BGP-BFD Attribute on S-PMSI A-D or IMET
   routes.

## 5. Trade-Offs and System Support (Sections 2.3-2.4, 6)

- Supporting both WS and HS on one system is NOT mandatory (implementing one
  makes the other OPTIONAL).
- **Warm Standby**: Lower bandwidth and lighter PE control-plane load; slower
  failover.
- **Hot Standby**: Fast failover; higher data-plane bandwidth and tenant-wide
  control-plane load.
