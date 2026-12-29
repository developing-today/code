# Research Supplement: RFC 4341 -- DCCP Congestion Control ID 2 (TCP-like Congestion Control)

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track B (`B691-B693`)
- **Batch**: `21513-b520` (`code-producer-seat`)
- **Canonical Sources**:
  - RFC 4341 (Profile for Datagram Congestion Control Protocol (DCCP) Congestion Control ID 2: TCP-like Congestion Control): https://www.rfc-editor.org/rfc/rfc4341
  - RFC 4340 (Datagram Congestion Control Protocol (DCCP)): https://www.rfc-editor.org/rfc/rfc4340

## Overview

RFC 4341 defines **CCID 2** (Congestion Control Identifier 2) for the Datagram Congestion Control Protocol (DCCP, RFC 4340). CCID 2 provides TCP-like, additive-increase multiplicative-decrease (AIMD) congestion control tailored to unreliable datagram flows that prioritize rapid bandwidth acquisition and responsiveness over smooth sending rates (such as interactive media or latency-sensitive bulk transfers willing to tolerate halving events).

## Congestion Control Mechanics

1. **Window Management**: The sender maintains a congestion window (`cwnd`, measured in packets) and slow-start threshold (`ssthresh`). Slow start doubles `cwnd` per RTT until reaching `ssthresh` or observing a congestion event; congestion avoidance increments `cwnd` by roughly one packet per RTT.
2. **Loss and ECN Detection**: Because DCCP never retransmits dropped application data, loss detection relies on sequence-number gaps reported in **Ack Vector** options (RFC 4340 Section 11.4). Three or more packets acknowledged with higher sequence numbers than an unacknowledged packet (the `NumDupAcks` threshold, default 3) or an ECN-Marked entry in the Ack Vector triggers a congestion response, halving `cwnd` and setting `ssthresh = max(cwnd / 2, 2)`.
3. **ACK Ratio and Reverse-Path Congestion**: Unlike TCP, DCCP applies congestion control to acknowledgments via the negotiable **Ack Ratio** feature (`R`, meaning one DCCP-Ack per `R` data packets). The sender monitors Ack loss using Ack sequence numbers and adjusts `R` dynamically so reverse-path congestion halves ACK traffic rather than saturating the return link.

## Operational and Implementation Considerations

- **Quiescence and Idle Periods**: After an idle period exceeding one RTO, CCID 2 decays `cwnd` toward the initial window in accordance with RFC 2861 / RFC 4341 Section 5.
- **Packet Size Sensitivity**: Because `cwnd` is tracked in packets rather than bytes, applications sending markedly smaller datagrams than the path MTU receive proportionally less throughput than byte-counted TCP unless they account for packet sizing.
