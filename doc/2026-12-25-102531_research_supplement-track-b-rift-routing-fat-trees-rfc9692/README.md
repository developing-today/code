# Research Supplement: Track B (Cells B892-B894) - RIFT: Routing in Fat Trees (RFC 9692)

- Batch: `21513-b674` (`offset-producer-seat`)
- Issue references: Refs #21513, Refs #18437, Refs #20785
- Primary source: [RFC 9692: RIFT: Routing in Fat Trees](https://www.rfc-editor.org/info/rfc9692/) (April 2025, Proposed Standard, RIFT WG, T. Przygienda, Ed., J. Head, Ed., A. Sharma, P. Thubert, B. Rijsman, D. Afanasiev)
- Producer status: producer-complete (`compiled_by_producer: false`); awaiting landing verification

## 1. Cell B892 - Anisotropic Hybrid Routing Architecture

RFC 9692 specifies Routing in Fat Trees (RIFT), a dynamic routing protocol tailored for Clos, fat tree, and folded spine-and-leaf IP fabrics. RIFT combines link-state routing northbound with distance-vector routing southbound to minimize control-plane state at the leaves while preserving loop-free, valley-free forwarding across dense ECMP fabrics.

Core protocol structures from Sections 3, 5, and 6:

- Directional state split: North Topology Information Elements (North TIEs) flood full link-state topology and specific prefixes upward toward the Top of Fabric (ToF); South TIEs advertise node adjacencies and default routes (`0/0`, `::/0`) downward one hop at a time.
- Neighbor discovery and Zero Touch Provisioning (ZTP, Sections 6.2 and 6.7): Link Information Elements (LIEs) over UDP (TTL/HL 1 or 255) drive the `OneWay -> TwoWay -> ThreeWay` adjacency FSM (`MultipleNeighborsWait` on conflict) and automatic level derivation from Top-of-Fabric anchors using Valid Offered Levels (VOLs), Highest Available Level (HAL), and Highest Adjacency ThreeWay (HAT).
- Database synchronization and flooding reduction (Section 6.3): Topology Information Description Elements (TIDEs) and Request Elements (TIREs) synchronize the LSDB with total ordering over `TIEHeader`. Flood Repeaters (FRs) elected via a deterministic per-node Fisher-Yates shuffle over parent groups bound northbound flooding volume while delivering redundancy `R >= 2` to grandparents. RAIN (`you_are_sending_too_quickly`) throttles non-Node TIEs during restart inrush.
- Transport and security envelope (Sections 6.1, 6.9, 7): Thrift binary-encoded `ProtocolPacket` payloads travel inside a UDP security envelope (`RIFT MAGIC = 0xA1F7`) with outer adjacency key IDs, TIE origin key IDs, mandatory HMAC-SHA256 support, and 16-bit weak nonces (`maximum_valid_nonce_delta`) for replay resistance.

## 2. Cell B893 - Disaggregation, Mobility, and Key-Value Distribution

RIFT addresses fabric failure modes and operational extensions without abandoning aggregation:

- Positive, non-transitive disaggregation (Section 6.5.1): via South Reflection of peer South Node TIEs, a spine detects when a same-level peer lacks reachability to a lower-level prefix and advertises that more-specific prefix one level south to prevent blackholing or bow-tying.
- Negative, transitive disaggregation for fallen leaves (Sections 5.3-5.5, 6.5.2, 6.6): in multi-plane fabrics interconnected by ToF East-West control-plane rings, a ToF plane that cannot reach a fallen leaf originates negative South Prefix TIEs that "punch holes" in inherited shorter positive routes in the RIB/FIB; when all northbound parents negatively disaggregate a prefix, the node propagates the negative advertisement transitively down to the leaves so ingress plane selection avoids the broken plane.
- Hybrid mobility tracking (Section 6.8.4): `PrefixSequenceType` combines IEEE 1588 timestamps (`MAXIMUM_CLOCK_DELTA` default 200 ms) with RFC 8505 1-octet sequence counters (TIDs) and an abstract negative clock (ASNC) to distinguish unicast mobility from anycast.
- Bandwidth Adjusted Distance (BAD, Section 6.8.7) and KV TIEs (Section 6.8.5): exponential bandwidth weighting (`log_2(next_power_2(T_N_u))`) rebalances northbound weighted ECMP within a two-level blast radius, while northbound/southbound Key-Value TIEs distribute post-convergence operational metadata.

## 3. Cell B894 - Mapping to `developing-today/code` (`pkgs/id`)

For `pkgs/id` hierarchical peer routing, sync topology, and state propagation (Refs #21513, #18437):

- Anisotropic state partitioning: mirroring RIFT's North/South TIE split lets edge/leaf `id` nodes maintain minimal routing and directory state (defaulting upward to relay/spine tiers) while upper-tier aggregators maintain full downward membership graphs.
- Flood Repeater election and inrush control: deterministic parent-subset flood repeaters and RAIN-style backpressure (`Node TIE` priority over bulk prefix updates) directly inform `id-sync` anti-entropy storm control during peer reconnects.
- Negative exception propagation: RIFT's hole-punching negative disaggregation offers a clean pattern for advertising scoped unreachability or revoked-route exceptions across multi-plane relay meshes without abandoning coarse prefix aggregation.
- Outer security envelope before deserialization: validating key IDs, major schema version, and weak-nonce freshness prior to deserializing structured payloads aligns with `pkgs/id` admission-gate hardening.

## 4. Verification Notes

This is a docs-only research supplement (`compiled_by_producer: false`). Landing verification should confirm clean patch replay on `main`, Markdown formatting, strict ASCII encoding, and source URL resolution for [RFC 9692](https://www.rfc-editor.org/info/rfc9692/).
