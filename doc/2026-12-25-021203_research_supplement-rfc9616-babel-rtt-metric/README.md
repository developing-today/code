# Research Supplement: RFC 9616 -- Delay-Based Metric Extension for the Babel Routing Protocol

- Batch: 21513-b658 (offset-producer-seat)
- Track / Matrix Cells: Track B (B871-B873)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9616 (Proposed Standard), "Delay-Based Metric Extension for the Babel Routing Protocol" (B. Jonglez, J. Chroboczek, September 2024) -- https://www.rfc-editor.org/info/rfc9616/

## 1. Executive Summary

RFC 9616 defines a lightweight, low-state Round-Trip Time (RTT) measurement and delay-based routing metric extension for the Babel routing protocol, enabling overlay and mesh routers to prefer lower-latency links without requiring synchronized clocks across peers.

## 2. Four-Timestamp RTT Estimation & Stability Rules

1. **Minimal Per-Neighbor State**:
   - Each Neighbor Table entry adds only two 32-bit modulo-2^32 timestamps: `Origin Timestamp` (neighbor's clock) and `Receive Timestamp` (local clock).
   - Timestamps are piggybacked on existing `Hello` and `IHU` (I Heard You) TLVs.
   - On receiving neighbor B's packet at local time `t2` containing a `Hello` TLV (`t2'`) and an `IHU` TLV (`t1`, `t1'`), node A computes:
     `RTT = (t2 - t1) - (t2' - t1')`
2. **Clock Discipline & Outlier Rejection**:
   - Transmit timestamps SHOULD be captured immediately before passing packets to the network stack (excluding local queueing); receive timestamps SHOULD be captured immediately upon receipt.
   - Implementations SHOULD use `CLOCK_MONOTONIC` on POSIX systems (falling back to `CLOCK_REALTIME` if unavailable), because the protocol tolerates reboot resets and occasional clock steps.
   - Samples whose `Hello` timestamp appears older than the recorded `Receive Timestamp` or advances by more than threshold `T` are discarded.
3. **Smoothing, Oscillation Control & Extensibility**:
   - Raw RTT samples exhibit congestion-induced spikes and MUST be smoothed before feeding into route selection; slow reaction intentionally prevents route oscillations in fixed networks (trading off seconds to minutes of convergence after sudden latency shifts).
   - Longer-than-expected sub-TLVs MUST have trailing bytes silently ignored to permit future high-precision or absolute timestamp extensions.

## 3. Application to developing-today/code

- Directly applicable to peer/relay path selection in `developing-today/code` (`id-sync` mesh/overlay routing): piggyback 32-bit monotonic timestamps on periodic peer heartbeats, compute clock-skew-free RTT via `(t2 - t1) - (t2' - t1')`, smooth spikes before switching relays, and ignore trailing sub-TLV bytes for forward compatibility.
