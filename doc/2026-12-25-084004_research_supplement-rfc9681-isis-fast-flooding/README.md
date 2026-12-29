# Research Supplement: IETF RFC 9681 -- IS-IS Fast Flooding

- **Batch / Track / Cells**: `21513-b671` / Track A / `A889-A891`
- **Primary Source**: IETF RFC 9681, _IS-IS Fast Flooding_ (https://www.rfc-editor.org/info/rfc9681/)
- **Metadata**: Experimental | November 2024 | Authors: B. Decraene, L. Ginsberg, T. Li, G. Solignac, M. Karasek, G. Van de Velde, T. Przygienda | WG: Link State Routing (LSR), Routing Area | DOI: `10.17487/RFC9681`
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9681 addresses a core scaling bottleneck in Intermediate System to Intermediate System (IS-IS, ISO/IEC 10589): historical static Link State PDU (LSP) flooding rates (~33 LSPs/s, derived from the 1992 `minimumBroadcastLSPTransmissionInterval = 33 ms` default) cause 30-60+ second LSDB convergence delays when a high-degree node (e.g., 1,000 neighbors) fails or comes online. Complementary to flooding-topology reduction (Mesh Groups RFC 2973, Dynamic Flooding RFC 9667), RFC 9681 defines a **Flooding Parameters TLV (Type 21)**, receiver-side acknowledgment and packet-prioritization improvements, and flow/congestion control algorithms for point-to-point IS-IS adjacencies.

## 2. Flooding Parameters TLV (Type 21) and Sub-TLVs

Carried optionally in IS-IS Hellos (IIHs) and Partial Sequence Number PDUs (PSNPs); not flooded network-wide (link-local between adjacent neighbors). Because IIHs/PSNPs are unreliably delivered, parameters SHOULD be re-advertised periodically even when unchanged.

| Sub-TLV Type | Name                      | Length     | Semantics and Recommended Ranges (Section 4 & 6.2.4.1)                                                                                   |
| ------------ | ------------------------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `1`          | LSP Burst Size            | 4 octets   | Max back-to-back LSPs receivable without delay (example range: 5-20; ISO 10589 baseline: 10).                                            |
| `2`          | LSP Transmission Interval | 4 octets   | Minimum sustainable interval in microseconds between consecutive LSPs after a burst (example range: 1-33 ms).                            |
| `3`          | LSPs per PSNP (LPP)       | 2 octets   | Unacknowledged LSP threshold triggering immediate PSNP (must be <= 90 for common MTU; recommended: 15 when RWIN >= 30).                  |
| `4`          | Flags                     | 1-8 octets | Bit 0 = **O-flag** (Ordered acknowledgment: PSNP acknowledging N LSPs acknowledges the N oldest received, enabling fast loss detection). |
| `5`          | PSNP Interval             | 2 octets   | `partialSNPInterval` in milliseconds (example range: 50-500 ms; recommended: 200 ms vs. historical 2 s).                                 |
| `6`          | Receive Window (RWIN)     | 2 octets   | Max unacknowledged in-flight LSPs per adjacency (example range: 30-200; proposed: 60; e.g., RWIN=100 needs ~150 KB buffer at 1500B MTU). |

## 3. Receiver Optimizations and Flow/Congestion Control

### 3.1 Receiver Behavior (Section 5)

- **Dual-Trigger PSNPs**: Combine a shorter timer (`partialSNPInterval` ~200 ms) with an immediate threshold trigger (`LPP` ~15 unacked LSPs) so bursts tighten the ACK feedback loop without excessive PSNP CPU/IO overhead.
- **PDU Prioritization**: On the incoming interface-to-process path, implementations SHOULD prioritize IS-IS PDUs in decreasing order: **Hellos > SNPs (CSNPs/PSNPs) > LSPs**, preventing LSP bursts from starving adjacency keepalives or dropping ACK feedback.

### 3.2 Sender Flow Control, Congestion Control, and Pacing (Section 6)

- **Window-Based Flow Control**: Sender decrements `RWIN` on LSP transmit, increments on PSNP ACK, and MUST NOT exceed receiver-advertised `LSP Burst Size` or `LSP Transmission Interval`.
- **TCP-Inspired Congestion Control (Section 6.2.2)**: Starts at `cwin0 = LPP + 1`, increments `cwin += 1 / cwin` per ACK during congestion avoidance (capped at `RWIN`), and responds to delay-based timeouts (dual-list timer `t1` using MAT/RTT) or O-flag out-of-order loss signals. Optional fast recovery sets `frthresh = cwin / 2` and grows `cwin += 1` per ACK until reaching `frthresh`.
- **Pacing (Section 6.2.3)**: Senders MUST either pace in-flight LSPs (`interval = (SRTT / cwin) / N`, e.g., `N = 1.25`, or leaky bucket) or limit bursts (SHOULD limit to `LSP Burst Size`).
- **Transmitter-Only Alternative (Section 6.3)**: When multi-queue router architectures (line-card queue -> punt queue -> control-plane queue) make advertising a clean RWIN hard, senders can adapt `LSPTxRate` up to `LSPTxMax` purely from observed PSNP acknowledgment rates, reducing aggressively on overload and increasing conservatively.

## 4. Operational and Security Notes (Sections 4.7, 6.2.5, 8)

- Point-to-point Ethernet links shared by only two IS-IS neighbors should be configured as point-to-point for full flow/congestion control benefits; on broadcast LANs, transmitters SHOULD adopt the most conservative advertised value per parameter across receivers.
- Because TLV 21 is strictly link-local and covered by IS-IS cryptographic authentication (RFC 5304 / RFC 5310), forged TLV impacts are bounded to the local adjacency and mitigated by alternate IGP neighbors and native IS-IS loss recovery.

## 5. References

- RFC 9681: https://www.rfc-editor.org/info/rfc9681/
- RFC 9667 (Dynamic Flooding on Dense Graphs): https://www.rfc-editor.org/info/rfc9667
- RFC 9002 (QUIC Loss Detection and Congestion Control): https://www.rfc-editor.org/info/rfc9002
- RFC 5304 / RFC 5310 (IS-IS Cryptographic Authentication): https://www.rfc-editor.org/info/rfc5304 and https://www.rfc-editor.org/info/rfc5310
