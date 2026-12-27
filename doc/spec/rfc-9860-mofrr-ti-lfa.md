# RFC 9860: Multicast-Only Fast Reroute (MoFRR) Based on TI-LFA

- **RFC**: [RFC 9860](https://www.rfc-editor.org/info/rfc9860/) (DOI `10.17487/RFC9860`)
- **Published**: October 2025
- **Authors**: Y. Liu, M. McBride, Z. Zhang, J. Xie, C. Lin
- **Stream / Working Group**: IETF / Protocols for IP Multicast (PIM), Routing Area (RTG)
- **Category**: Informational
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b712`, Track I `I940-I942`)

## 1. Scope and Problem Statement

Multicast-Only Fast Reroute (MoFRR, [RFC 7431](https://www.rfc-editor.org/info/rfc7431)) reduces multicast packet loss on link or node failure by establishing a standby multicast tree using a secondary Upstream Multicast Hop (UMH) in Protocol Independent Multicast - Sparse Mode (PIM-SM, [RFC 7761](https://www.rfc-editor.org/info/rfc7761)). Classic MoFRR selects the secondary UMH strictly via Loop-Free Alternate (LFA, [RFC 5286](https://www.rfc-editor.org/info/rfc5286)), which is topology-dependent and cannot compute a loop-free secondary UMH when no direct neighbor has a shortest path to the source that avoids the protected link or node (RFC 9860 Section 2.1).

RFC 9860 integrates Topology Independent Loop-Free Alternate (TI-LFA, [RFC 9855](https://www.rfc-editor.org/info/rfc9855)) with MoFRR for PIM within a single link-state IGP area (RFC 9860 Section 1). Because PIM Join messages must build `(S, G)` forwarding state hop by hop on every intermediate router along the backup path, unicast-tunneling PIM Joins along a TI-LFA segment list is insufficient (Section 2.2). Instead, RFC 9860 maps the TI-LFA repair segment list into standard PIM Reverse Path Forwarding (RPF) Vector attributes without requiring new PIM protocol extensions (Section 3.1).

### Scope Boundaries

- Protects links and nodes strictly within a single link-state IGP area; protecting domain exit routers or inter-domain links is out of scope (Section 1).
- All required Segment Identifiers (SIDs) are obtained from the local IGP Link State Database (LSDB).
- Does not alter LFA, RLFA ([RFC 7490](https://www.rfc-editor.org/info/rfc7490), [RFC 8102](https://www.rfc-editor.org/info/rfc8102)), or TI-LFA management and operation; PIM micro-loop prevention during post-failure reconvergence ([RFC 5715](https://www.rfc-editor.org/info/rfc5715)) is out of scope.
- Intermediate nodes along backup Join paths must support the RPF Vector Attribute ([RFC 5496](https://www.rfc-editor.org/info/rfc5496)) and Explicit RPF Vector ([RFC 7891](https://www.rfc-editor.org/info/rfc7891)). When both vector and non-vector Joins are present on intermediate nodes, non-vector Joins are prioritized; Join attribute conflicts follow Section 3.3.3 of [RFC 5384](https://www.rfc-editor.org/info/rfc5384).

## 2. Segment-List to PIM RPF Vector Mapping

Given a TI-LFA repair segment list `(NodeSID(A), AdjSID(A-B))`, where node `A` is in P-space and node `B` is in Q-space (Section 3.2):

| TI-LFA Repair Element                            | IGP LSDB Lookup                                  | PIM Join Attribute                                                                  | Attribute Type | Role in Hop-by-Hop Join Forwarding                                                                      |
| ------------------------------------------------ | ------------------------------------------------ | ----------------------------------------------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------- |
| `NodeSID(A)` (SR-MPLS Node SID / SRv6 End SID)   | Node IP address `IP-a` of P-node `A`             | RPF Vector Attribute ([RFC 5496](https://www.rfc-editor.org/info/rfc5496))          | Type `0`       | Guides PIM Join hop by hop via unicast routing until reaching node `A`, which strips it.                |
| `AdjSID(A-B)` (SR-MPLS Adj SID / SRv6 End.X SID) | Local endpoint `IP-La` and peer endpoint `IP-Lb` | Explicit RPF Vector Attribute ([RFC 7891](https://www.rfc-editor.org/info/rfc7891)) | Type `4`       | At node `A`, selects incoming interface and upstream neighbor `IP-Lb` toward node `B`, which strips it. |
| Remote PQ node (`A` in both P-space and Q-space) | Node IP address `IP-a` of PQ-node `A`            | Single RPF Vector Attribute                                                         | Type `0`       | Simplified single-vector path; once stripped at `A`, normal RPF toward the source resumes.              |

### Forwarding Procedure (Section 3.2 and Section 4)

1. The Point of Local Repair (PLR) retrieves the IPv4 (SR-MPLS, [RFC 8660](https://www.rfc-editor.org/info/rfc8660)) or IPv6 (SRv6, [RFC 8986](https://www.rfc-editor.org/info/rfc8986)) addresses for the repair segment list from the local IGP LSDB.
2. The PLR installs the secondary UMH and emits the secondary PIM `(S, G)` Join carrying the Type `0` RPF Vector (`IP-a`) followed by the Type `4` Explicit RPF Vector (`IP-Lb`), or only the single Type `0` RPF Vector when a remote PQ node exists.
3. Intermediate nodes between the PLR and P-node `A` perform unicast RPF lookups against `IP-a` and forward the Join hop by hop, creating multicast forwarding state at each hop.
4. Node `A` recognizes itself as owner of `IP-a`, pops the Type `0` RPF Vector, and uses the Type `4` Explicit RPF Vector (`IP-Lb`) to forward the Join directly across the `A-B` link to neighbor `B`.
5. Node `B` recognizes itself as owner of `IP-Lb`, pops the Type `4` Explicit RPF Vector, and with no remaining RPF Vectors forwards the Join hop by hop toward the multicast source using standard unicast RPF.

## 3. Management, Operational, and IANA Considerations

- **Configuration and Loop Prevention (Section 5)**: Management aligns with [RFC 7916](https://www.rfc-editor.org/info/rfc7916). Nodes on backup Join paths require independent configuration policy for inserting and sending RPF Vector Joins. Any node on the backup path that cannot parse RPF Vector Attributes must discard them; leaving unrecognized RPF Vectors intact risks upstream nodes looping the Join back.
- **Diagnostics (Section 5)**: Administrators manually specifying backup Join paths should ensure every hop supports Explicit RPF Vectors and validate state installation using multicast diagnostic tools such as Mtrace Version 2 ([RFC 8487](https://www.rfc-editor.org/info/rfc8487)).
- **IANA Considerations (Section 6)**: None. RFC 9860 defines no new code points or registries.

## 4. Security Considerations

RFC 9860 inherits PIM-SM ([RFC 7761](https://www.rfc-editor.org/info/rfc7761)), LFA ([RFC 5286](https://www.rfc-editor.org/info/rfc5286)), RLFA ([RFC 7490](https://www.rfc-editor.org/info/rfc7490)), MoFRR ([RFC 7431](https://www.rfc-editor.org/info/rfc7431)), and Segment Routing ([RFC 8402](https://www.rfc-editor.org/info/rfc8402), [RFC 8660](https://www.rfc-editor.org/info/rfc8660), [RFC 8754](https://www.rfc-editor.org/info/rfc8754), [RFC 8986](https://www.rfc-editor.org/info/rfc8986)) security properties and highlights four operational threat surfaces when rerouting multicast over TI-LFA backup paths (Section 7):

1. **Spoofing and false route advertisements**: Forged link-state advertisements can steer LFA/RLFA/TI-LFA backup computation onto suboptimal or attacker-controlled paths. Mitigate with authenticated control-plane protocols (OSPFv3 with IPsec, IS-IS HMAC-SHA256, PIM with IPsec).
2. **On-path attacks on alternate paths**: Multi-hop alternate paths expose multicast traffic to routers not on the primary path.
3. **Confidentiality and integrity of encapsulated/explicit paths**: Unprotected encapsulation or manipulated SR segment lists risk interception or rerouting; operate within a trusted SR domain.
4. **Expanded attack surface**: Reliance on additional topology nodes and links widens the set of routers whose compromise can disrupt multicast delivery.

## 5. Primary References

- [RFC 9860](https://www.rfc-editor.org/info/rfc9860/): Multicast-Only Fast Reroute (MoFRR) Based on Topology Independent Loop-Free Alternate (TI-LFA) Fast Reroute
- [RFC 9855](https://www.rfc-editor.org/info/rfc9855): Topology Independent Fast Reroute Using Segment Routing
- [RFC 7431](https://www.rfc-editor.org/info/rfc7431): Multicast-Only Fast Reroute
- [RFC 5496](https://www.rfc-editor.org/info/rfc5496): The Reverse Path Forwarding (RPF) Vector TLV
- [RFC 7891](https://www.rfc-editor.org/info/rfc7891): Explicit Reverse Path Forwarding (RPF) Vector
