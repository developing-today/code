# Research Supplement: IETF RFC 9666 - Area Proxy for IS-IS

- **Track / Cells**: Track B (`B883-B885`)
- **Batch**: `21513-b667` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9666, _Area Proxy for IS-IS_ (October 2024, Experimental), https://www.rfc-editor.org/info/rfc9666/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9666 defines an experimental IS-IS extension ("Area Proxy") that allows an entire Level 1 routing area to present itself to Level 2 (outside) routers as a single virtual node identified by a shared Area Proxy System Identifier. An elected Area Leader synthesizes and floods a Proxy LSP representing the area's external adjacencies, insulating the external topology from internal node churn while keeping failover invisible to outside peers.

## 2. Core Protocol & Election Mechanisms

1. **Area Proxy TLV & Inside-Node Signaling**:
   - All Inside Nodes (including pseudonodes) advertise the `Area Proxy TLV` in their LSPs to declare Area Proxy participation and carry sub-TLVs for proxy metadata.
2. **Area Leader Election & Proxy LSP Synthesis**:
   - The Area Leader is elected using the election TLVs defined in RFC 9667 (_Dynamic Flooding on Dense Graphs_).
   - The Area Leader generates the `Proxy LSP` with the shared `Area Proxy System Identifier` as its Source ID and floods it across the Inside Area; Inside Routers flood it verbatim while ignoring its internal routing payload.
3. **Seamless Failover & Adjacency Isolation**:
   - Outside Routers form adjacencies with the `Proxy System ID` rather than the individual Inside Edge Router's real System ID (avoiding spurious parallel adjacencies).
   - If the Area Leader fails, a standby candidate assumes leadership and regenerates the Proxy LSP using the same configured Proxy System ID and hostname, appearing externally as a routine LSP refresh rather than a node outage.

## 3. Design Implications for `developing-today/code`

- **Federated Cluster Abstraction**: In `id-sync` federation and `fleet` multi-region topologies, presenting an internal cluster behind a single logical proxy identity shields external peers from internal worker churn and reduces global directory/routing state.
- **Deterministic Leader Handoff**: Reusing a stable logical proxy identity across leader failover (with standby candidates configured identically) prevents cascading external reconnect storms when a coordinator restarts.
- **Explicit Inside/Outside Role Separation**: Tagging internal cluster members with an explicit membership marker prevents accidental split-horizon loops when proxy summaries propagate through internal gossip.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9666/`), and claims match RFC 9666.
