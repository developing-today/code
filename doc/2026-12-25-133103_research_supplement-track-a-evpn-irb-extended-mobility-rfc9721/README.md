# EVPN-IRB Extended Mobility Procedures Supplement (RFC 9721)

- **Batch**: 21513-b680 (Track A: A901-A903)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9721, _Extended Mobility Procedures for Ethernet VPN Integrated Routing and Bridging (EVPN-IRB)_ (April 2025, Proposed Standard, BESS WG / RTG Area)
- **Authors**: N. Malhotra (Ed.), A. Sajassi, A. Pattekar, J. Rabadan, A. Lingala, J. Drake
- **Source URL**: https://www.rfc-editor.org/info/rfc9721/
- **DOI**: https://doi.org/10.17487/RFC9721

## 1. Mobility Gaps in RFC 7432 / RFC 9135 EVPN-IRB (A901)

Baseline EVPN mobility (RFC 7432) associates a single sequence number with a combined MAC+IP Route Type 2 (RT-2), implicitly assuming a fixed 1:1 MAC-to-IP binding. Virtualized and containerized EVPN-IRB overlays (symmetric IRB, asymmetric IRB, and routed overlays across MPLS, SRv6, or VXLAN/NVO3) break this assumption in three cases:

1. **Host IP moves to a new MAC** (e.g., VM reload or shared-MAC physical server / firewall where `IP-a, MAC-a` becomes `IP-a, MAC-b`).
2. **Host MAC moves to a new IP** when optional MAC-only RT-2 advertisements are suppressed.
3. **All-Active Multi-Homed ES desynchronization**: Asynchronous local learning across PEs sharing an ESI can yield mismatched sequence numbers (e.g., `0` vs. `N+1`), breaking remote ECMP programming and consistent route versioning.

## 2. Single-Sequence Inheritance and Multi-Homing Sync (A902)

Rather than introducing separate MAC and IP sequence numbers, RFC 9721 preserves backward compatibility using three rules (Sections 5-6):

- **Sequence Number Inheritance**: Every local `Mx-IPx` route is a dependent child of parent local MAC route `Mx` and inherits `Mx`'s sequence number (using a forward-reference MAC object if ARP/NDP learns `Mx-IPx` before data-plane learning of `Mx`).
- **Parent Computation on Local MAC-IP Learning (Section 6.1)**: `Mx`'s sequence number `MUST` be strictly higher than any remote `Mx` route, at least equal to any `Peer-Sync-Local` MAC sequence number on the shared ES, and strictly higher than any remote `Mz` sequence number where `IPx` was previously bound to `Mz`. All sibling `Mx-IP*` routes inherit the updated sequence number.
- **Multi-Homing Synchronization & Interop**: On `Peer-Sync-Local` MAC or MAC-IP updates, PEs bump the local parent MAC sequence number up to match the peer's higher value. For non-compliant remote PEs advertising mismatched MAC vs. MAC+IP sequence numbers, receivers treat the remote MAC sequence number as the maximum across all received MAC and MAC+IP routes for that MAC (Section 6.6).
- **Purely Routed Overlays (Section 7)**: When host MACs are never advertised, `/32` or `/128` host prefixes in EVPN RT-5 carry the RFC 7432 sequence number Extended Community directly (excluding IPv6 anycast NA with `O=0` per RFC 9161).

## 3. Stale-Entry Probing, Duplicate Detection, and Recovery (A903)

- **Race Mitigation & Convergence (Sections 6.3, 6.7-6.8)**: Receiving a higher-sequence remote route (or equal-sequence tie-break via lower VTEP IP) `MUST` trigger ARP/NDP probing and deletion of stale local MAC-IP and MAC routes, preventing bounce loops during simultaneous shared-MAC moves.
- **Three Duplicate Host Scenarios (Section 8)**:
  - **Scenario A (Duplicate MAC)**: Detected per RFC 7432; all child MAC-IP routes inherit the duplicate/frozen state.
  - **Scenario B (Duplicate IP, Different MACs)**: Tracked as independent IP moves per RFC 9161; freezes only the affected MAC-IP route without penalizing healthy sibling IPs on the same MAC.
  - **Scenario C (Duplicate IP in RT-5 Routed Overlay)**: `N` IP moves across distinct ESIs within `M` seconds marks `IPx` duplicate.
- **Recovery (Section 8.4)**: After un-provisioning the duplicate host, operators use a route-unfreeze CLI (which re-advertises with a higher sequence number to auto-clear the peer via event-driven ARP/NDP probe/delete), optionally paired with `Clear MAC` or `Clear ARP/NDP` CLIs.
