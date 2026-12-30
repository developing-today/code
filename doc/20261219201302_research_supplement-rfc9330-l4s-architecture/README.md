# Research Supplement: RFC 9330 L4S Internet Service Architecture

- **Track / Cells**: Track B (`B544-B546`)
- **Batch**: `21513-b410` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9330: Low Latency, Low Loss, and Scalable Throughput (L4S) Internet Service: Architecture (Experimental, January 2023)](https://www.rfc-editor.org/info/rfc9330/)

## Overview

RFC 9330 defines the architecture for the Low Latency, Low Loss, and Scalable Throughput (L4S) Internet service. L4S targets consistently low queuing delay (removing delay variability at network bottlenecks) and near-zero congestion loss while scaling throughput across high-bandwidth links and coexisting non-disruptively with Classic congestion-controlled traffic.

## Architectural Components

- **Packet Identifier (`RFC 9331`)**: L4S senders mark packets with the IP ECN `ECT(1)` codepoint so L4S-aware bottlenecks can classify them separately from Classic (`Not-ECT` / `ECT(0)`) traffic, while bottlenecks signal incipient queue growth immediately via the `CE` (Congestion Experienced) codepoint.
- **Network Queue Management (`RFC 9332`)**: Bottleneck routers or access devices (such as Low Latency DOCSIS modems) deploy a Dual-Queue Coupled AQM (or modified per-flow queue schedulers like FQ-CoDel/FQ-PIE with shallow unsmoothed ECN marking) to isolate L4S packets from Classic standing queues while coupling congestion signaling for fair capacity sharing.
- **Scalable Endpoint Congestion Control**: L4S senders (such as TCP Prague or L4S-enabled QUIC/RTP/BBRv2 transports) respond proportionally to the fraction of CE-marked packets rather than halving the window on every event, maintaining tight control with minimal standing queue.
- **Incremental Deployment and Fallback**: L4S flows must preserve compatibility across non-L4S bottlenecks by falling back to Classic behavior when an L4S-aware DualQ AQM is absent, and paths must avoid ECN bleaching that strips `ECT(1)`.

## Specification and Design Takeaways

1. **Coexistence Without Flag Days**: Decoupling L4S and Classic queues via `ECT(1)` enables incremental deployment at access bottlenecks without harming legacy Reno/CUBIC flows.
2. **Shallow Immediate Signaling**: Replacing large, rare loss-driven window cuts with frequent, proportional ECN adjustments keeps queuing delay low enough for interactive remote control, cloud gaming, and XR workloads.
