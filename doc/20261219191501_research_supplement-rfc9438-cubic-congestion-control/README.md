# Research Supplement: RFC 9438 -- CUBIC for Fast and Long-Distance Networks (B541-B543)

- **Batch**: `21513-b408` (`code-producer-seat`)
- **Track**: Track B (`B541-B543`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `01b25a55a101c2e13d7e8c705c32c2d6b81518a8`
- **Primary Source**:
  - IETF RFC 9438 (Proposed Standard, August 2023, L. Xu, S. Ha, I. Rhee, V. Goel, L. Eggert; obsoletes RFC 8312, updates RFC 5681): https://www.rfc-editor.org/info/rfc9438/

## 1. Specification Summary

**RFC 9438** (_CUBIC for Fast and Long-Distance Networks_, Standards Track, August 2023) elevates **CUBIC** -- the default TCP congestion control algorithm across Linux, Windows, and Apple stacks -- from Informational (RFC 8312) to the Internet Standards Track and updates RFC 5681. It replaces linear congestion-window (`cwnd`) growth with a **cubic function** of elapsed time since the last congestion event to achieve high utilization over high bandwidth-delay product (BDP) paths, and explicitly applies to **QUIC (RFC 9000)** and **SCTP (RFC 9260)** as well as TCP.

## 2. Core Design Principles and Operating Regions

1. **Concave and Convex Cubic Window Growth**: After a congestion event reduces `cwnd` below `Wmax`, CUBIC grows `cwnd` along the **concave** region (rapidly approaching `Wmax`, then flattening near `Wmax` for stability) and transitions past `Wmax` into the **convex** ("maximum probing") region, which probes slowly at first before accelerating to discover new available bandwidth.
2. **Reno-Friendly Region (`max(Wcubic(t), West)`)**: On every new ACK in congestion avoidance, CUBIC evaluates both the cubic target `Wcubic(t)` and an estimated Reno window `West`, selecting the larger value so CUBIC matches standard Reno in low-BDP, short-RTT networks.
3. **RTT Fairness & High-BDP Scalability**: Window growth is driven by elapsed wall time rather than ACK arrival rate, yielding improved fairness among competing flows with differing RTTs and tolerating much higher loss rates at multi-gigabit speeds (e.g., Table 3 notes 10 Gbps requires ~`2.9e-8` loss under CUBIC vs. ~`2.0e-10` under Reno).
4. **Fast Convergence**: When multiple CUBIC flows share a bottleneck, fast convergence scales `Wmax` down slightly on consecutive reductions to help newly arriving flows converge to fair share faster (and SHOULD be disabled when only a single CUBIC flow runs in isolation).
5. **Sender-Only Incremental Deployment**: CUBIC requires only sender-side changes (expressed in SMSS segments or equivalently bytes) with no receiver or router modifications.

## 3. Relevance to `developing-today/code`

- **Transport & Simulator Modeling (`id-netsim`)**: RFC 9438 provides the authoritative Standards Track reference for modeling default QUIC/TCP congestion avoidance alongside HyStart++ (RFC 9406) when benchmarking high-BDP and multi-flow peer transfers.
