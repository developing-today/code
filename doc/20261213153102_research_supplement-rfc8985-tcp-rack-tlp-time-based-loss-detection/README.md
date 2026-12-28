# Research Supplement: RFC 8985 -- The RACK-TLP Loss Detection Algorithm for TCP

- **Batch**: `21513-b115` (`code-producer-seat`)
- **Track / Cells**: Track B (`B151`-`B153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes time-based TCP loss detection and Tail Loss Probe (TLP) recovery defined in [RFC 8985: The RACK-TLP Loss Detection Algorithm for TCP](https://www.rfc-editor.org/rfc/rfc8985.html), contrasting its timestamp-driven model with classic duplicate-ACK counting.

## 2. Primary Specification & Grounded Mechanics

### 2.1 RACK Time-Based Loss Detection & Adaptive `RACK.reo_wnd`

- **Timestamp-Ordered Detection**: Instead of relying solely on receiving `DupThresh` (3) duplicate ACKs, RACK (Recent ACKnowledgment) tracks per-segment transmission timestamps (`Segment.xmit_ts`) and the most recently delivered segment's RTT (`RACK.rtt`). A segment sent earlier than a subsequently acknowledged segment is marked lost once at least `RACK.rtt + RACK.reo_wnd` has elapsed since its transmission (handling both original transmissions and lost retransmissions uniformly).
- **Adaptive Reordering Window (`RACK.reo_wnd`)**: Starts at `min_RTT / 4` and scales linearly via `RACK.reo_wnd_mult` when packet reordering is detected, avoiding spurious fast recovery. To adapt back if reordering subsides, RACK persists the inflated `RACK.reo_wnd` for up to **16 loss recoveries**, after which it resets to `min_RTT / 4` (bounding spurious recoveries to roughly once per 16 episodes, or `< 7%`).
- **RTO Interaction**: Upon RTO expiration, RACK marks `SND.UNA` as lost and marks other unacknowledged segments lost only if `Segment.xmit_ts + RACK.rtt + RACK.reo_wnd <= Now()`.

### 2.2 Tail Loss Probe (TLP) & Single-Probe Invariant

- **Preventing Tail-Loss RTO Stalls**: When the end of a flight is lost (or the flight is too small to elicit SACKs), TLP arms a short Probe Timeout (**PTO**) timer after transmitting new data or receiving an ACK that cumulatively acknowledges new data -- unless the connection is already in fast recovery, RTO recovery, or has SACKed segments (`RACK.segs_sacked != 0`).
- **One Probe In Flight (`TLP.end_seq`)**: Upon PTO expiration, the sender transmits a single loss probe (new data if available, otherwise retransmitting the highest-sequence unacknowledged segment) ONLY if no prior TLP probe is still in flight (tracked via `TLP.end_seq`), ensuring at most one extra packet beyond `cwnd` enters the network.

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                         | Guardrail                                                                                                                  |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Spurious fast recovery on ECMP/multipath reordered links         | Fixed 3-DupACK threshold misclassifies out-of-order delivery as packet loss        | Enable RFC 8985 RACK-TLP so `RACK.reo_wnd` dynamically widens on reordering and resets after 16 recoveries                 |
| Multi-hundred-millisecond tail latency spikes on short RPCs      | Tail segment drops cannot trigger DupACK fast retransmit and fall back to full RTO | Rely on TLP PTO probes to elicit SACK feedback in ~2 RTTs instead of waiting for an RTO                                    |
| O(N) CPU spikes scanning large SACK scoreboards on high-BDP WANs | Linearly scanning every unacknowledged segment on each ACK                         | Maintain a transmission-time-ordered doubly linked list of in-flight segments so RACK stops once `xmit_ts >= RACK.xmit_ts` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8985: The RACK-TLP Loss Detection Algorithm for TCP -- RFC Editor](https://www.rfc-editor.org/rfc/rfc8985.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Spurious fast recovery on ECMP/multipath reordered links | Fixed 3-DupACK threshold misclassifies out-of-order delivery as packet loss | Enable RFC 8985 RACK-TLP so `RACK.reo_wnd` dynamically widens on reordering and resets after 16 recoveries |
  | Multi-hundred-millisecond tail latency spikes on short RPCs | Tail segment drops cannot trigger DupACK fast retransmit and fall back to full RTO | Rely on TLP PTO probes to elicit SACK feedback in ~2 RTTs instead of waiting for an RTO |
  | O(N) CPU spikes scanning large SACK scoreboards on high-BDP WANs | Linearly scanning every unacknowledged segment on each ACK | Maintain a transmission-time-ordered doubly linked list of in-flight segments so RACK stops once `xmit_ts >= RACK.xmit_ts` |
