# RFC 9721: Extended Mobility Procedures for Ethernet VPN Integrated Routing and Bridging (EVPN-IRB)

## Metadata

- **RFC:** 9721
- **Title:** Extended Mobility Procedures for Ethernet VPN Integrated Routing and Bridging (EVPN-IRB)
- **Published:** April 2025
- **Authors:** N. Malhotra (Ed.), A. Sajassi, A. Pattekar, J. Rabadan, A. Lingala, J. Drake
- **Status:** Proposed Standard (Internet Standards Track)
- **Stream / Working Group:** IETF / BGP Enabled ServiceS (BESS) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC9721`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9721/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Problem Statement

RFC 7432 and RFC 9135 advertise combined MAC+IP reachability via EVPN Route Type 2 (RT-2) carrying a single MAC Mobility Extended Community sequence number, implicitly assuming a fixed 1:1 MAC-to-IP binding across host moves. In virtualized and containerized EVPN-IRB overlays (symmetric IRB, asymmetric IRB, and routed EVPN overlays over MPLS, SRv6, or NVO3/VXLAN), three mobility patterns occur:

1. **MAC+IP Move:** Host IP and MAC move together (covered by baseline RFC 7432).
2. **IP Move to New MAC:** Host reload or shared-MAC server/firewall architecture reassigns `IP-a` from `MAC-a` to `MAC-b`.
3. **MAC Move to New IP:** Host re-provisioning keeps `MAC-a` while acquiring a new IP `IP-b`, when optional MAC-only RT-2 advertisements are omitted.

In addition, on EVPN all-active multi-homed Ethernet Segments (ESIs), asynchronous local learning across peering PEs can produce divergent sequence numbers for the same host unless explicitly synchronized.

## 2. Core Solution Architecture (Section 5)

RFC 9721 solves these cases while retaining a **single** sequence number attribute:

1. **Sequence Number Inheritance (Section 5.1):** Every local MAC-IP route (`Mx-IPx`) is modeled as a child of its parent local MAC route (`Mx`) and inherits `Mx`'s sequence number. MAC-only RT-2 advertisement remains optional while MAC-IP RT-2 carries the unified sequence number.
2. **MAC Address Sharing (Section 5.2):** Multiple local MAC-IP sibling routes (`Mx-IP1 .. Mx-IPx`) share parent `Mx`'s sequence number. When `IPx` moves from `Mx` (seq `N`) to a shared MAC `Mz` (seq `M`), `Mz` and all of `Mz`'s local MAC-IP children are incremented to `max(N, M) + 1` and re-advertised.
3. **Sequence Number Synchronization (Section 5.3):** Multi-homing PEs synchronize sequence numbers across local learning and BGP-received `Peer-Sync-Local` MAC / MAC-IP routes by always adopting the higher sequence number on the parent local MAC route and propagating it to all local MAC-IP children.

## 3. Normative Sequence Number Assignment Rules (Section 6)

### 3.1 Local MAC-IP Learning (Section 6.1)

On local `Mx-IPx` learning via ARP/NDP, compute the parent local MAC route `Mx` sequence number such that it:

- MUST be higher than any existing remote MAC route for `Mx` (per RFC 7432).
- MUST be at least equal to the corresponding `Peer-Sync-Local` MAC route sequence number, if present.
- MUST be higher than the sequence number of any remote MAC `Mz` currently associated with `IPx`.

All local MAC-IP routes associated with `Mx` MUST inherit the updated sequence number.

### 3.2 Local MAC Learning (Section 6.2)

On local MAC route `Mx` learning, compute `Mx`'s sequence number so it MUST be higher than any existing remote MAC route for `Mx` and MUST be at least equal to any `Peer-Sync-Local` MAC route sequence number (updating upward if lower; unchanged if equal or greater). All local MAC-IP routes for `Mx` MUST inherit the updated value.

### 3.3 Remote MAC or MAC-IP Update (Section 6.3)

Upon receiving a remote MAC or MAC-IP update for `Mx` with a higher sequence number (or equal sequence number winning best-path tie-break by lower VTEP IP per RFC 7432), the PE:

- MUST trigger a probe and deletion procedure for all local MAC-IP routes associated with `Mx`.
- MUST trigger a deletion procedure for the local MAC route for `Mx`.

### 3.4 Peer-Sync-Local Updates and Interoperability (Sections 6.4--6.6)

- **Peer-Sync-Local MAC / MAC-IP Update:** If the local MAC `Mx` sequence number is less than the received `Peer-Sync-Local` sequence number (including derived from a `Peer-Sync-Local` MAC-IP route when MAC-only RT-2 is omitted), it MUST be raised to match and inherited by all local MAC-IP children of `Mx`.
- **Interoperability with Non-Compliant PEs (Section 6.6):** If a remote PE advertises differing sequence numbers across MAC and MAC-IP routes for the same MAC, the receiving PE MUST compute the remote MAC sequence number as the highest of all received sequence numbers for that MAC (and recompute on withdrawal).

### 3.5 Race Conditions and Mobility Convergence (Sections 6.7--6.8)

- Simultaneous cross-moves in shared-MAC topologies can temporarily bounce sequence numbers until stale local entries are probed out; implementations MUST perform stale ARP/NDP and local MAC probing/deletion per Section 6.3 and RFC 9135.
- Optional generalized ARP/NDP probing MAY be triggered whenever a resolving parent MAC route is missing or conflicts (local vs. remote) with a MAC-IP neighbor route.

## 4. Purely Routed EVPN Overlays (Section 7)

In purely routed overlays (RFC 7814) where host MACs are never advertised and `/32` or `/128` host routes are advertised via EVPN RT-5 (RFC 9136):

- The RFC 7432 Section 7.7 mobility Extended Community MAY be attached to `/32` or `/128` RT-5 routes.
- Local learning on a new ESI MUST advertise a higher sequence number than the old ESI.
- Receiving a higher-sequence remote host IP route MUST update forwarding and trigger ARP/NDP probe and deletion of the stale local IP route.
- Excludes IPv6 anycast hosts advertised with NA Override Flag `O = 0` (RFC 9161).

## 5. Duplicate Host Detection and Recovery (Section 8)

- **Scenario A (Duplicate MAC):** Detected via RFC 7432 duplicate MAC detection; all associated MAC-IP routes MUST inherit the duplicate flag.
- **Scenario B (Same IP, Different MACs):** Local or remote learning of `IPx` with a different MAC counts as an "IP move" independent of the MAC (per RFC 9161). A MAC-IP route MUST be treated as duplicate if either its MAC or its IP is marked duplicate; sibling MAC-IP routes on the same MAC remain unaffected.
- **Scenario C (Routed Overlay RT-5 Duplicate IP):** Count an "IP move" whenever local/remote learning sees `IPx` on a different ESI; `N` moves within `M` seconds marks `IPx` duplicate.
- **Recovery (Section 8.4):** After un-provisioning the duplicate host, operators can use a route-unfreeze CLI (which advertises a higher sequence number and triggers event-driven ARP/NDP probe/delete at the stale location) and optional clear-MAC / clear-ARP/NDP CLIs.

## 6. Security and IANA Considerations (Sections 9--10)

- **Security:** Inherits RFC 7432 and RFC 9135 control-plane and data-plane security considerations; host-facing spoofing can trigger false moves and duplicate freezing.
- **IANA:** No IANA actions.

## 7. References

- **Normative:** RFC 826, RFC 2119, RFC 4861, RFC 7432, RFC 8174, RFC 9135, RFC 9161.
- **Informative:** RFC 3031, RFC 7348, RFC 7814, RFC 8926, RFC 8986, RFC 9136.
