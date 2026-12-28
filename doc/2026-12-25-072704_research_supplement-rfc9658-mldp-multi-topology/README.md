# Research Supplement: RFC 9658 -- Multipoint LDP Extensions for Multi-Topology Routing

- **Track / Cells**: Track G (`G883-G885`)
- **Batch**: `21513-b668` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: IJ. Wijnands, M. Mishra (Ed.), K. Raza, Z. Zhang, and A. Gulko, _Multipoint LDP Extensions for Multi-Topology Routing_, IETF RFC 9658, Proposed Standard, October 2024, https://www.rfc-editor.org/info/rfc9658/ (DOI: `10.17487/RFC9658`, updates RFC 7307)

## 1. Summary of Primary Source

RFC 9658 (MPLS Working Group, Routing Area) extends Multipoint LDP (mLDP, RFC 6388) so point-to-multipoint (P2MP) and multipoint-to-multipoint (MP2MP) Label Switched Paths (LSPs) can be scoped to a specific Multi-Topology Routing (MTR) topology and IGP Algorithm (IPA, such as Flexible Algorithm per RFC 9350).

Key protocol specifications:

- **2-Tuple Sub-Topology Scope `{MT-ID, IPA}`**: Updates RFC 7307 by allocating 8 bits of the previously 16-bit Reserved field in the `MT IP` and `MT IPv6` address families to carry an 8-bit `IPA` identifier (from the IANA IGP Algorithm Types registry).
- **MT-Scoped MP FEC Elements**: Embeds `{MT-ID, IPA}` directly in the root-node address encoding of P2MP (`0x6`), MP2MP-up (`0x7`), MP2MP-down (`0x8`), and Typed Wildcard (`0x5`, RFC 5918) FEC elements, as well as MVPN PMSI tunnel identifiers (RFC 6514). Because the tuple is part of the FEC itself, each MP LSP receives a unique local label without needing separate per-topology label forwarding tables.
- **MT Multipoint Capability (`0x0510`)**: Defines a new LDP capability TLV (IANA LDP TLV Type `0x0510`) negotiated at session initialization or dynamically (RFC 5561) to announce topology-scoped mLDP support, while preserving End-of-LIB convergence signaling (RFC 5919).
- **Forwarding & OAM**: Upstream LSR selection resolves the root address within the signaled `{MT-ID, IPA}` sub-topology, downstream forwarding restricts candidate interfaces to that same sub-topology, and LSP Ping (RFC 6425 / RFC 8029) extends P2MP/MP2MP Target FEC Stack sub-TLVs with `MT IP` / `MT IPv6` (`Address Length` 8 or 20).

## 2. Design Takeaways for `developing-today/code`

1. **Embed Slice Identity in the Forwarding Key**: Carrying `{topology_id, algorithm_id}` inside the FEC key eliminates duplicate per-slice forwarding tables while still enforcing strict upstream and downstream interface isolation. Distributed pub/sub and fanout trees can use the same pattern to keep latency-optimized and cost-optimized dissemination slices cleanly separated.
2. **Explicit Capability Negotiation Before Scoped Signaling**: Negotiating a single capability bit (`0x0510`) before exchanging scoped FECs prevents silent fallback or mixed-policy loops across heterogeneous peers.
3. **End-to-End Slice-Aware Health Probing**: Extending LSP Ping Target FEC Stacks alongside the control plane ensures operators can verify data-plane liveness inside a specific `{MT-ID, IPA}` slice rather than only the default topology.

## 3. Verification & Caveats

- Producer-authored docs-only research supplement (`compiled_by_producer: false`).
- Landing verification: confirm Markdown renders cleanly, all URLs resolve, and `git diff --check` passes with no stray whitespace or non-ASCII characters.
