# Research Supplement: RFC 9331 The Explicit Congestion Notification (ECN) Protocol for L4S

- **Track / Cells**: Track B (`B547-B549`)
- **Batch**: `21513-b412` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9331: The Explicit Congestion Notification (ECN) Protocol for Low Latency, Low Loss, and Scalable Throughput (L4S) (Experimental, January 2023)](https://www.rfc-editor.org/info/rfc9331/)
  - [RFC 9330: L4S Internet Service Architecture](https://www.rfc-editor.org/info/rfc9330/)

## Overview

RFC 9331 specifies the IP-layer Explicit Congestion Notification (ECN) wire protocol and host/network interoperability rules for L4S. Building on `RFC 8311` (which relaxed `RFC 3168`'s drop-equivalence requirement and recategorized the `RFC 3540` ECN nonce as Historic), RFC 9331 assigns the `ECT(1)` IP ECN codepoint to identify L4S-capable packets and pairs it with immediate `CE` (Congestion Experienced) marking at L4S bottlenecks.

## Core Protocol Rules

- **Non-Drop-Equivalent ECN Semantics**: Unlike Classic ECN (`RFC 3168`), where a `CE` mark must be applied and answered equivalently to a packet drop, L4S networks mark `CE` immediately and far more frequently at shallow queue thresholds, and L4S transports respond with smaller, smoothed rate reductions proportional to the marked fraction.
- **Transport-Orthogonal Identification**: Packet classification depends on congestion-control behavior (`ECT(1)`), not transport protocol header type, enabling TCP (e.g., TCP Prague), QUIC, SCTP, DCCP, and real-time RTP/RTCP (`SCReAM-L4S`) to share the same L4S queue treatment.
- **Prague L4S Safety Requirements (Section 4)**: Normative requirements ensure Scalable congestion controls coexist safely on the public Internet (including Accurate ECN feedback, coexistence with Classic traffic via Dual-Queue Coupled AQM in `RFC 9332`, and fallback to Classic congestion control when needed).
- **Mandatory Kill Switch**: Because L4S is Experimental, every L4S implementation MUST provide a configuration control to disable L4S treatment; once disabled, `ECT(1)` packets MUST be treated as if they were `Not-ECT`.

## Specification and Design Takeaways

1. **Explicit Escape Hatch for Experimental Wire Protocols**: Requiring a disable switch that degrades `ECT(1)` to `Not-ECT` gives operators a safe rollback path if unexpected path or coexistence issues emerge.
2. **Layer-Independent Classification**: Keeping the L4S identifier in the IP ECN field allows AQMs to classify encapsulated traffic without deep transport-layer inspection.
