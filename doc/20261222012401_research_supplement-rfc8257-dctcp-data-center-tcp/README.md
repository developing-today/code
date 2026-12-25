# Research Supplement: RFC 8257 - Data Center TCP (DCTCP)

- **Batch / Track**: `21513-b516` / Track B (`B685-B687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: S. Bensley, D. Thaler, P. Balasubramanian, L. Eggert, and G. Judd, "Data Center TCP (DCTCP): TCP Congestion Control for Data Centers", RFC 8257 (Informational), October 2017, https://www.rfc-editor.org/rfc/rfc8257

## 1. Motivation

Standard TCP congestion control with drop-tail or Classic ECN (RFC 3168) treats any single congestion event as a binary signal and halves the congestion window (`cwnd`). In high-bandwidth, low-RTT data-center fabrics with shallow-buffered switches, this causes either high queue occupancy (hurting latency-sensitive mice flows) or buffer underflow and throughput loss for elephant flows. DCTCP extracts multi-bit congestion extent from single-bit ECN marks to keep switch queues very short while sustaining high throughput.

## 2. Three-Component Mechanism

1. **Switch-Side Instantaneous Threshold Marking**:
   - Switches mark arriving ECN-capable packets with the ECN Congestion Experienced (CE) codepoint whenever the instantaneous queue length exceeds a single threshold `K` (rather than using RED's time-averaged queue length).
2. **Receiver-Side Accurate ECN Feedback**:
   - The DCTCP receiver maintains a one-bit state variable `DCTCP.CE` (`0` or `1`) tracking whether the previous packet had the IP CE codepoint set.
   - When the CE state changes on an arriving in-order segment, the receiver emits an immediate ACK (bypassing delayed ACK) reflecting the prior run of segments before updating `DCTCP.CE`. This lets the sender determine the exact fraction of marked bytes per RTT.
3. **Sender-Side Proportional Window Reduction**:
   - Once per congestion window (approximately once per RTT), the sender computes `F` (the fraction of acknowledged bytes that were ECN-marked) and updates an exponentially weighted moving average:
     `alpha = (1 - g) * alpha + g * F` (with recommended weight `g = 1/16`).
   - On receiving an ECE indication, instead of halving `cwnd`, the sender reduces `cwnd` proportionally to `alpha`:
     `cwnd = cwnd * (1 - alpha / 2)`.
   - Packet loss still triggers standard RFC 5681 multiplicative decrease (`cwnd / 2`).

## 3. Deployment Scope and Coexistence Constraints

- **Controlled Administrative Domains Only**: RFC 8257 explicitly scopes DCTCP to controlled data-center networks and advises against deploying it on the public Internet.
- **Classic ECN Incompatibility**: Because DCTCP reacts much less aggressively to a single CE mark than RFC 3168 Classic ECN, mixing DCTCP and Classic ECN flows in the same switch queue causes DCTCP to starve Classic ECN flows. Traffic classes must be isolated (e.g., via separate queues or DSCP/ECN separation such as L4S).
