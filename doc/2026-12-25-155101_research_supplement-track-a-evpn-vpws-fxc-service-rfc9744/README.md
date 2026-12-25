# Research Supplement: Track A (A907-A909) -- RFC 9744 EVPN VPWS Flexible Cross-Connect (FXC) Service

- Batch: 21513-b685 (`primary-producer-seat`)
- Story / Programme Refs: Refs #21513, Refs #18437, Refs #20785
- Primary Source: [RFC 9744: EVPN Virtual Private Wire Service (VPWS) Flexible Cross-Connect (FXC) Service](https://www.rfc-editor.org/info/rfc9744/) (A. Sajassi, Ed., P. Brissette, J. Uttaro, J. Drake, S. Boutros, J. Rabadan, IETF BESS, March 2025)
- Scope: Multiplexing large numbers of Attachment Circuits (ACs) across multiple Ethernet Segments (ESs) onto a single EVPN-VPWS service tunnel with normalized VID lookup, BGP signaling modes, and Single-Active/All-Active multihoming.

## 1. Core Architecture and Control/Data-Plane Mechanics

RFC 9744 extends EVPN-VPWS (RFC 8214) and baseline EVPN (RFC 7432) to solve label-scale, OAM-scale, and BGP-signaling-scale bottlenecks when service providers backhaul millions of ACs across IP/MPLS cores.

1. **Normalized VIDs and Two-Stage Disposition Lookup (Section 3)**:
   - Because ACs from multiple physical interfaces/ESs share a single EVPN-VPWS service tunnel (one EVPN service label), overlapping local VLAN IDs MUST be translated on the ingress (imposition) PE into unique **normalized VIDs** prior to MPLS encapsulation (single-tag 12-bit or double-tag 24-bit if > 4095 VLANs are multiplexed).
   - Normalized VIDs are right-aligned in the 32-bit Ethernet Tag ID field of Ethernet A-D per-EVI routes (lower 12 bits for single VID; lower 12 bits inner / upper 12 bits outer for double VID).
   - At the disposition PE, the EVPN service label selects a **VID-VRF**, and a second lookup on the normalized VID selects the egress interface/endpoint and translates back to the local VID.
2. **Two Operational Modes (Sections 3.2-3.3)**:
   - **Default FXC (Section 3.2)**: A single Ethernet A-D per-EVI route (ESI=0 for single-homing) establishes the shared VPWS service tunnel; additional ACs are bound locally without extra BGP routes. For multihoming (Section 3.2.1), ACs on a single ES destined to the same endpoint are bundled per VPWS service tunnel, trading off more tunnels for reduced per-AC signaling.
   - **VLAN-Signaled FXC (Section 3.3)**: All ACs share one EVPN service label (one tunnel), but each normalized VID per ES is signaled via its own Ethernet A-D per-EVI route carrying its real ESI. This enables per-AC failure withdrawal and automated cross-checking (flagging misconfiguration if the same normalized VID appears on > 2 PEs with distinct ESIs).
   - **Local Switching Precedence (Section 3.3.1)**: Traffic between two ACs on multi-homed ESs sharing the same PEs MUST be locally switched during normal operation; receiving a remote Ethernet A-D per-EVI route with a local ESI must not override local switching, and advertised MPLS labels should map to destination AC/ES to avoid VID-VRF ambiguity.
3. **BGP Extended Community Extensions and Instantiation Guard (Sections 3.4, 4, 7)**:
   - Extends the EVPN Layer 2 Attributes Extended Community (Type `0x06`, Sub-type `0x04`) Control Flags with IANA-allocated bits 8-11:
     - **V (bits 8-9, VLAN-ID normalization)**: `00` = RFC 8214 default, `01` = single-VID normalization (applies to outer tag if double-tagged), `10` = double-VID normalization (both tags).
     - **M (bits 10-11, Signaling mode)**: `00` = RFC 8214, `01` = VLAN-Signaled FXC, `10` = Default FXC (ignored for forwarding; used for consistency alarms).
   - **Hard Instantiation Guard (Section 3.4)**: If both endpoints signal a matching normalized VID but disagree on single-tag vs. double-tag V-bit mode, the VPWS service tunnel MUST NOT be instantiated.
4. **Failure Propagation Semantics (Section 5)**:
   - Service failure can be detected via BFD for VCCV (RFC 5885).
   - Under AC failure: Default FXC does not signal per-VLAN faults (packets traverse core until dropped at egress unless app-layer OAM is added); VLAN-Signaled FXC withdraws the specific normalized-VID Ethernet A-D per-EVI route so remote PEs update adjacency lists immediately.
   - Under PE port or node failure: Both modes trigger route withdrawal (by PE or route reflector) and fast convergence to backup/peer PEs.

## 2. Design Takeaways for developing-today/code

- **Multiplexed Tunnel Identity Normalization**: When multiplexing tenant/logical channels over a shared transport tunnel, enforce ingress ID normalization and a strict two-stage demux table (tunnel -> normalized channel ID) with hard instantiation rejection on framing/tag-depth mismatches (mirroring the V-bit guard).
- **Control-Plane Granularity Trade-Off**: Explicitly choose between coarse tunnel-level liveness (Default FXC: minimal control traffic, coarse fault isolation) and per-channel signaling (VLAN-Signaled FXC: fast per-channel withdrawal and duplicate-endpoint conflict detection).
