# RFC 9524: Segment Routing Replication for Multipoint Service Delivery

- **RFC:** [RFC 9524](https://www.rfc-editor.org/info/rfc9524/)
- **DOI:** `10.17487/RFC9524`
- **Status:** Proposed Standard (SPRING Working Group, Routing Area; updated by RFC 9960)
- **Published:** February 2024
- **Authors:** D. Voyer (Ed.), C. Filsfils, R. Parekh, H. Bidgoli, Z. Zhang
- **Scope:** Defines the Segment Routing Replication segment for Point-to-Multipoint (P2MP) and Ingress Replication service delivery across both SR-MPLS (RFC 8660) and SRv6 (RFC 8986).

## 1. Replication Segment Model and Node Roles

A **Replication segment** is uniquely identified by `<Replication-ID, Node-ID>` and instantiated locally by a `Replication-SID`. It binds to **Replication State (`RS`)**, which contains a list of downstream replication branches `<downstream node, downstream Replication-SID>` plus an optional per-branch SID list, Flex-Algo, or SR Policy to steer each copy through the underlay.

Primary service use cases include Multicast VPN (MVPN, RFC 6513) and EVPN Broadcast, Unknown Unicast, and Multicast (BUM, RFC 7432 / RFC 7988).

| Node Role       | Replication State (`RS`)                | Behavior                                                                      |
| --------------- | --------------------------------------- | ----------------------------------------------------------------------------- |
| **Root (Head)** | Non-empty branch list                   | Replicates ingress service packets toward downstream branches                 |
| **Transit**     | Non-empty branch list                   | Replicates received packets to downstream branches; no local service delivery |
| **Leaf**        | Empty `RS`                              | Delivers packet off-tree to local service context                             |
| **Bud**         | Non-empty branch list + local leaf role | Performs both local off-tree service delivery and downstream replication      |

## 2. SR-MPLS Data-Plane Behavior (RFC 8660)

When a packet arrives with an active `Replication-SID` at the top of the MPLS label stack:

1. Execute `POP` on the active `Replication-SID` and look up the associated `RS`.
2. For each downstream branch in `RS`, replicate the packet and `PUSH` the downstream `Replication-SID` followed by any optional steering SID list / SR Policy labels.
3. On a **Leaf** or **Bud** node, execute `NEXT` and forward the payload off-tree using the local service context.
4. **Anycast-SID / PeerSet-SID:** Permitted for downstream branches if and only if all nodes sharing the Anycast-SID or PeerSet-SID share the identical `Replication-SID` and downstream receiver set.

## 3. SRv6 Data-Plane Behavior (`End.Replicate`, RFC 8986)

RFC 9524 allocates IANA **SRv6 Endpoint Behavior `75` (`0x004B`)** for `End.Replicate`:

- **Header Reuse & Encapsulation:** Reuses the outer IPv6 header by replacing the Destination Address (`DA`) with `RS.R-SID` for each downstream branch. If a branch requires steering via an SR Policy, apply per-branch `H.Encaps.Red` with Ultimate Segment Decapsulation (USD) on the penultimate segment. A Root node SHOULD combine service encapsulation and replication encapsulation into a single `H.Encaps`.
- **Hop Limit & Loop Guard:** Decrement the IPv6 Hop Limit. If the resulting Hop Limit is `<= 1` or `< IPv6 Hop Limit Threshold`, discard the packet and emit a rate-limited log entry.
- **Leaf / Bud Off-Tree Delivery:** Derive the Packet Processing Context (PPC) from SRH `Segments Left > 0` (next SID) or from the `FUNCT` bits of the `Replication-SID`, and decapsulate the inner Upper-Layer payload for protocol `4` (IPv4), `41` (IPv6), or `143` (Ethernet).
- **SRH HMAC TLV (RFC 8754):** Any SRH `HMAC` TLV carried on a replicated packet MUST set the `'D'` (Destination Address excluded) bit because `DA` is rewritten per branch. If HMAC verification fails, discard the packet with a rate-limited log and do NOT generate an ICMPv6 error.

## 4. OAM and ICMPv6 Constraints

- **Ping:** Direct or transit ICMPv6 echo requests addressed to a Leaf or Bud `Replication-SID` succeed when the sender computes the ICMPv6 checksum using the target Leaf/Bud `Replication-SID` as the Destination Address.
- **Traceroute:** Standard hop-by-hop traceroute is not supported across Replication segments because ICMPv6 error origination is prohibited per RFC 4443 Section 2.4, with the sole exceptions of **Packet Too Big** and **Parameter Problem Code 2**.

## 5. IANA and Security Considerations

- **IANA:** Allocated `End.Replicate` = codepoint `75` (`0x004B`) in the **SRv6 Endpoint Behaviors** registry.
- **Domain Boundary Protection:** Operators MUST secure SR domain edges by disabling MPLS on external-facing interfaces and enforcing SRv6 inbound Infrastructure Access Control Lists (IACLs) on SID prefixes `S/s` and `Sk/sk` (following BCP 38 / RFC 2827 and BCP 84 / RFC 3704).
- **Loop Prevention & Amplification Mitigation:** The control plane MUST prevent or mitigate replication loops, and enforcing the configurable `IPv6 Hop Limit Threshold` mitigates ICMPv6 error amplification storms.
