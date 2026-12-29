# Research Supplement: RFC 8085 (`BCP 145`) -- UDP Usage Guidelines, Congestion Control & Tunnels

- **Batch**: `21513-b131` (`code-producer-seat`)
- **Track / Cells**: Track B (`B172`-`B174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Internet Best Current Practice guidelines for unicast and multicast UDP applications, congestion control, RTT estimation, and tunnel encapsulation from [RFC 8085 (BCP 145): UDP Usage Guidelines](https://www.rfc-editor.org/info/rfc8085/) and [RFC 9097: Metrics and Methods for One-Way IP Capacity](https://www.rfc-editor.org/info/rfc9097/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Congestion Control, Retransmissions & RTT Sampling

- **Mandatory Congestion Control Scope**: Because UDP provides neither reliability nor congestion control, any application implementing retransmissions over UDP is responsible for congestion-controlling **both** its original traffic and its retransmissions (Section 3.1 / 3.3). RFC 8085 obsoletes RFC 5405 and extends these requirements to multicast UDP.
- **Initial RTT & Karn's Algorithm**: UDP applications without a prior RTT measurement SHOULD initialize their latency/RTO estimate to **1 second** (per RFC 6298; shorter defaults risk spurious retransmissions). Furthermore, latency samples **MUST NOT** be derived from ambiguous transactions where a protocol retransmits data and cannot distinguish which copy was acknowledged (Karn's algorithm).

### 2.2 DSCP Marking, Tunnels & ECMP Port Selection

- **Multiple DSCP Reordering Hazard**: Marking packets of a single UDP flow with multiple Differentiated Services Code Points (`DSCP`) can route packets through different forwarding queues, causing severe reordering and exposing the flow to uneven congestion drops.
- **UDP Tunnel & ECMP Considerations**: UDP-encapsulated tunnels must explicitly address IP DSCP propagation (RFC 2983), ICMP error handling, MTU/fragmentation avoidance, IPv6 UDP checksum protection rules (Section 3.4.1), and source-port entropy selection so Equal-Cost Multipath (`ECMP`) routers distribute tunnel flows without misordering single inner flows (Section 5.1.1).

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                                                | Guardrail                                                                                                                         |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Congestion collapse from custom UDP retry loops | Retransmitting lost UDP datagrams on fixed aggressive timers without backoff or congestion control        | Use a 1s initial RTO, exponential backoff, and RFC 8085-compliant congestion control (or adopt QUIC)                              |
| Corrupted RTT / RTO estimates                   | Updating smoothed RTT from replies to retransmitted UDP requests with identical transaction IDs           | Exclude ambiguous retransmitted transactions from RTT updates per Karn's algorithm (or include per-transmission attempt counters) |
| Packet reordering inside UDP flows or tunnels   | Mixing DSCP values within one flow or varying outer UDP source ports per packet instead of per inner flow | Keep a single DSCP per flow and hash inner 5-tuple stably into the outer UDP source port for ECMP                                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8085 (BCP 145): UDP Usage Guidelines -- RFC Editor](https://www.rfc-editor.org/info/rfc8085/)
- [RFC 9097: Metrics and Methods for One-Way IP Capacity (Appendix B: RFC 8085 Check) -- RFC Editor](https://www.rfc-editor.org/info/rfc9097/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Congestion collapse from custom UDP retry loops | Retransmitting lost UDP datagrams on fixed aggressive timers without backoff or congestion control | Use a 1s initial RTO, exponential backoff, and RFC 8085-compliant congestion control (or adopt QUIC) |
  | Corrupted RTT / RTO estimates | Updating smoothed RTT from replies to retransmitted UDP requests with identical transaction IDs | Exclude ambiguous retransmitted transactions from RTT updates per Karn's algorithm (or include per-transmission attempt counters) |
  | Packet reordering inside UDP flows or tunnels | Mixing DSCP values within one flow or varying outer UDP source ports per packet instead of per inner flow | Keep a single DSCP per flow and hash inner 5-tuple stably into the outer UDP source port for ECMP |
