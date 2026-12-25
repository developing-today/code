# Research Supplement: RFC 9332 -- Dual-Queue Coupled AQM for L4S (B550-B552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track B (`B550-B552`)
- **Primary Source**: [RFC 9332: Dual-Queue Coupled Active Queue Management (AQM) for Low Latency, Low Loss, and Scalable Throughput (L4S)](https://www.rfc-editor.org/info/rfc9332/) (K. De Schepper, B. Briscoe, Ed., G. White; January 2023, Experimental, IETF TSVWG)

## Overview

RFC 9332 completes the core L4S specification trilogy (alongside RFC 9330 and RFC 9331) by defining the Dual-Queue Coupled AQM framework. It enables scalable congestion-control flows (such as DCTCP and TCP Prague) to achieve sub-millisecond queuing delay (around 500 microseconds average and ~2 ms at the 99th percentile, compared with 5-15 ms average and 20-30 ms at the 99th percentile under Classic AQMs) while coexisting safely with Reno/CUBIC Classic traffic over the same bottleneck link -- without per-flow inspection or static bandwidth partitioning.

## Core Mechanisms and Normative Requirements

1. **ECN-Based Two-Queue Isolation**:
   - Arriving packets are classified by IP ECN codepoint: `ECT(1)` (and `CE` from L4S) enters the Low-Latency (L4S) queue, while `Not-ECT` and `ECT(0)` enter the Classic queue.
   - Separating queues prevents the large rate sawteeth of Classic flows (which require roughly one base RTT of buffer to maintain full utilization) from inflating queuing delay for scalable L4S flows.
2. **Coupled Congestion Signaling (`p_C = (p_CL / k)^2`)**:
   - Rather than running independent control loops, the Classic AQM runs in two stages: a base stage produces an internal probability `p'`, and a squaring stage produces Classic drop/mark probability `p_C`, while L4S receives coupled marking probability `p_CL = k * p'` (with coupling factor `k`, commonly `k = 2`).
   - This quadratic coupling matches the inverse-square-root throughput scaling of Classic CCAs against the inverse-linear scaling of scalable CCAs so competing flows converge to roughly equal long-term throughput.
3. **Conditional Priority and Overload Hysteresis**:
   - The L4S queue is scheduled with conditional priority over the Classic queue (for example, WRR with weight ratio `w:1`) to prevent short-term Classic starvation.
   - Under overload (when `p_L` reaches 100% or unresponsive traffic saturates the link), the AQM falls back to dropping and SHOULD report overload start time and duration asynchronously using hysteresis to avoid flapping event storms.
   - Appendices provide concrete pseudocode for DualQ Coupled PI2 (`DualPI2`) and Curvy RED.

## Relevance to `developing-today/code`

- **Latency-Sensitive Sync Scheduling**: Conditional priority plus coupled backpressure offers a clean model for separating interactive low-latency control frames from bulk sync transfers without starving bulk streams.
- **Hysteresis in Overload Telemetry**: Applying hysteresis when emitting overload-state transitions prevents telemetry flapping storms during transient congestion spikes.

## References

- RFC 9332, "Dual-Queue Coupled Active Queue Management (AQM) for Low Latency, Low Loss, and Scalable Throughput (L4S)": https://www.rfc-editor.org/info/rfc9332/
