# Research Supplement: IETF RFC 4828 -- TCP Friendly Rate Control (TFRC): The Small-Packet (SP) Variant

- **Primary source**: S. Floyd and E. Kohler, "TCP Friendly Rate Control (TFRC): The Small-Packet (SP) Variant", IETF RFC 4828 (Experimental), April 2007.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc4828`
- **Track / Batch**: Track B (`B676-B678`) / `21513-b509`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation: Why Standard TFRC Penalizes Small-Packet Flows

Standard TFRC (RFC 3448, later updated by RFC 5348) computes its allowed sending rate `X` in bytes per second using the TCP throughput equation parameterized by the flow's actual segment size `s`:

```
X_Bps = s / (R * sqrt(2*b*p/3) + t_RTO * (3 * sqrt(3*b*p/8) * p * (1 + 32*p^2)))
```

For real-time media flows such as VoIP or interactive telemetry that must send fixed small payloads (e.g., 20-200 bytes) frequently to bound playout latency, standard TFRC restricts the flow to a much lower byte rate than a competing 1460-byte TCP flow experiencing the same packet drop rate `p`. RFC 4828 specifies **TFRC-SP** as an experimental variant intended for flows that send small packets and want to achieve roughly the same _byte_ bandwidth (not packet rate) as standard-MTU TCP flows, subject to explicit packet-rate safety limits.

## 2. Core Protocol Modifications in TFRC-SP

RFC 4828 modifies standard TFRC in four concrete ways:

1. **Nominal segment size (`s_nom = 1460` bytes)**: The throughput equation uses a fixed nominal packet size of `1460` bytes instead of the flow's actual small payload size `s`, allowing the computed byte rate `X_Bps` to match a standard TCP flow under the same loss event rate `p` and round-trip time `R`.
2. **Header overhead accounting**: Because small packets carry a high ratio of IP/transport header bytes to payload bytes, TFRC-SP accounts for an assumed header size `H` (typically 32 bytes for IPv4+DCCP/UDP+RTP or 52 bytes for IPv6) when converting allowed byte rate into permitted payload sending rate: `X_payload = X_Bps * s / (s + H)`.
3. **Minimum inter-packet interval (10 ms floor)**: To prevent small-packet flows from flooding routers with excessive packet-per-second (pps) load -- since router forwarding capacity and tail-drop queues can bottleneck on packet rate rather than byte rate -- TFRC-SP enforces a minimum inter-packet sending interval of **10 ms** (capping the flow at **100 packets per second**).
4. **Loss-rate measurement for short loss intervals**: When multiple small packets are lost within a single RTT, TFRC-SP retains TFRC's single-loss-event-per-RTT aggregation but applies additional caution in measuring loss intervals when packets are small and closely spaced, avoiding artificially inflated throughput estimates during burst drops.

## 3. Deployment Scope and Applicability Constraints

RFC 4828 explicitly restricts TFRC-SP to applications that:

- Cannot aggregate payload into larger packets due to strict interactive latency budgets (such as VoIP codecs or low-latency game/control streams).
- Operate with a maximum packet rate bounded by the 10 ms inter-packet floor.
- Are deployed over networks where byte-level fairness (rather than packet-level fairness) is appropriate and where routers are not severely packet-rate-bottlenecked at 100 pps per flow.

## 4. Fairness and Operational Tradeoffs

- **Byte-fair vs. packet-fair queues**: In byte-mode AQM queues (e.g., byte-mode RED), TFRC-SP shares bandwidth fairly with 1460-byte TCP flows. In packet-mode DropTail queues, however, small packets experience the same drop probability as large packets while consuming less queue space per packet, which can cause TFRC-SP to slightly under- or over-utilize depending on queue dynamics.
- **Relation to DCCP CCID 4**: TFRC-SP serves as the congestion control foundation for DCCP CCID 4 (RFC 5622), pairing the 1460-byte nominal segment model with DCCP's feedback framing.
- **Engineering takeaway**: Any custom UDP/QUIC telemetry or media pacer adopting small-packet rate control must explicitly account for L3/L4 header overhead and enforce a hard pps ceiling to avoid starving packet-rate-limited middleboxes.
