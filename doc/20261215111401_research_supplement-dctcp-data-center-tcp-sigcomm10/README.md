# Data Center TCP (DCTCP) (SIGCOMM 2010)

- **Track / Cells**: Track A (`A268`, `A269`, `A270`)
- **Batch**: `21513-b203` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Multi-Bit Congestion Feedback from Single-Bit ECN

Standard TCP reacts to the _presence_ of congestion (halving `cwnd` on any ECN mark or drop), which drives sawtooth buffer oscillations that hurt latency-sensitive short flows in datacenter fabrics. **DCTCP** (Alizadeh et al., _ACM SIGCOMM 2010_) extracts _multi-bit_ congestion extent from commodity switch ECN with roughly 30 lines of TCP stack changes:

1. **Simple switch marking (`K`)**: Each switch port uses a single instantaneous queue-occupancy threshold `K` (repurposing standard RED with `min_th = max_th = K`). An arriving packet is marked with the ECN Congestion Experienced (`CE`) codepoint if and only if queue length exceeds `K` upon arrival.
2. **Two-state delayed-ACK receiver**: To preserve delayed ACKs without blurring mark counts, the receiver tracks `DCTCP.CE` (`true`/`false`) and sends an **immediate ACK** whenever `CE` transitions (`0 -> 1` or `1 -> 0`), allowing the sender to reconstruct exact runs of marked packets.
3. **Proportional sender controller (`alpha`)**: Once per window of data (roughly one RTT), the sender updates an EWMA estimate of the fraction `F` of marked packets:
   ```text
   alpha <- (1 - g) * alpha + g * F
   ```
   On receiving an ECN-Echo (`ECE`), instead of unconditionally halving `cwnd`, DCTCP reduces its window proportionally to `alpha` (at most once per RTT):
   ```text
   cwnd <- cwnd * (1 - alpha / 2)
   ```
   When `alpha` is near `0`, `cwnd` backs off gently to keep switch queues low while sustaining high throughput; when `alpha = 1`, DCTCP falls back to standard TCP's 50% cut.

## 2. Deployment Scope and Trade-Offs

- **Low buffer footprint & burst tolerance**: By keeping standing queues near `K` (theoretically ~17% of bandwidth-delay product for 100% throughput), DCTCP leaves switch buffer headroom free to absorb incast bursts and supported 10x increases in foreground and background traffic in the paper's 1--10 Gbps evaluations.
- **Datacenter-only boundary**: DCTCP has no in-band negotiation mechanism and does not safely coexist with classic loss-based or RFC 3168 ECN flows over the public Internet; operators must scope DCTCP strictly to controlled datacenter fabrics (separating WAN traffic via proxies/load balancers).

## 3. Primary Sources

- Alizadeh et al., _Data Center TCP (DCTCP)_, ACM SIGCOMM 2010 (CCR 40(4), pp. 63--74): https://people.csail.mit.edu/alizadeh/papers/dctcp-sigcomm10.pdf
- IETF TCPM Specification Draft (`draft-ietf-tcpm-dctcp`): https://datatracker.ietf.org/doc/draft-ietf-tcpm-dctcp/10/
  Standard TCP reacts to the _presence_ of congestion (halving `cwnd` on any ECN mark or drop), which drives sawtooth buffer oscillations that hurt latency-sensitive short flows in datacenter fabrics. **DCTCP** (Alizadeh et al., _ACM SIGCOMM 2010_) extracts _multi-bit_ congestion extent from commodity switch ECN with roughly 30 lines of TCP stack changes:
- Alizadeh et al., _Data Center TCP (DCTCP)_, ACM SIGCOMM 2010 (CCR 40(4), pp. 63--74): https://people.csail.mit.edu/alizadeh/papers/dctcp-sigcomm10.pdf
