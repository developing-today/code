# Research Supplement: QUIC Congestion Control, BBR vs. CUBIC, and Stream Prioritization (Track C: C34-C36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C34 RFC 9002 QUIC loss detection and recovery, C35 CUBIC vs. BBR congestion control and quinn-proto pacing, C36 RFC 9218 extensible stream prioritization for interactive deltas vs. bulk blobs)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID multiplexes small latency-sensitive CRDT/presence deltas alongside multi-megabyte media/snapshot transfers over shared peer-to-peer and relay QUIC connections:

1. How does RFC 9002 improve loss detection and tail-loss recovery in QUIC compared to classic TCP?
2. How do CUBIC (RFC 9438) and BBR differ on lossy wireless/cellular paths, and what congestion controllers does Rust's `quinn-proto` expose?
3. How should ID prioritize control and interactive sync streams over background blob replication using RFC 9218 scheduling?

## 2. Primary Source Findings

### 2.1 RFC 9002 QUIC Loss Detection and Recovery (C34)

RFC 9002 assigns monotonically increasing packet numbers to every transmitted QUIC packet (even retransmissions), eliminating TCP's retransmission ambiguity and enabling accurate RTT sampling during loss episodes (see [RFC 9002: QUIC Loss Detection and Congestion Control](https://datatracker.ietf.org/doc/html/rfc9002)).

- **Per-stream independence**: Because QUIC frames belong to independent streams, losing one packet stalls only the streams carried in that packet rather than blocking the entire connection (eliminating transport-level head-of-line blocking).

### 2.2 CUBIC vs. BBR Congestion Control (C35)

CUBIC (RFC 9438) is loss-based: it grows its congestion window until a packet drop occurs, then backs off multiplicatively, which can induce bufferbloat on deep ISP queues and unnecessarily halve throughput on random wireless packet loss (see [RFC 9438: CUBIC for Fast and Long-Distance Networks](https://datatracker.ietf.org/doc/html/rfc9438)). BBR estimates the bottleneck bandwidth and minimum propagation RTT directly, pacing packets to operate near the bandwidth-delay product without filling router queues (see [IETF CCWG BBR Draft](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr)).

- **Rust `quinn-proto` support**: `quinn-proto` (used by `quinn` and `iroh`) ships pluggable `ControllerFactory` implementations including `CubicConfig`, `BbrConfig`, and `NewRenoConfig`, allowing per-endpoint tuning without changing application framing (see [quinn_proto::congestion Documentation](https://docs.rs/quinn-proto/latest/quinn_proto/congestion/index.html)).

### 2.3 Extensible Stream Prioritization (C36)

RFC 9218 defines a simple urgency (`0` highest to `7` lowest) and incremental (`bool`) scheduling model so interactive control frames and small UI/CRDT updates preempt bulk background downloads on the same connection (see [RFC 9218: Extensible Prioritization Scheme for HTTP](https://datatracker.ietf.org/doc/html/rfc9218)).

- **Preventing self-inflicted latency**: Without stream priority tiers, a single background snapshot upload can saturate the peer's QUIC send window and push interactive cursor or chat deltas past 500 ms.

## 3. Comparative Summary

| Controller / Policy    | Signal Used              | Wireless Loss Tolerance            | Queue Bloat Risk         | Best Fit in ID                          |
| ---------------------- | ------------------------ | ---------------------------------- | ------------------------ | --------------------------------------- |
| CUBIC (RFC 9438)       | Packet loss / ECN        | Moderate (halves on random loss)   | Higher on deep buffers   | Conservative datacenter / LAN links     |
| BBR                    | Bottleneck BW + min RTT  | High (ignores shallow random loss) | Low (paced to BDP)       | Mobile, Wi-Fi, high-BDP WAN peers       |
| RFC 9218 Urgency Tiers | Application stream class | N/A (scheduler layer)              | Prevents bulk starvation | Separate control/CRDT from blob streams |

## 4. Design Takeaways for ID

1. **Assign explicit QUIC stream priority classes**: Put MLS commits, presence, and small CRDT deltas at high urgency (`0-2`), interactive queries at medium (`3-4`), and background blob/snapshot replication at low urgency (`6-7`).
2. **Benchmark BBR vs. CUBIC under simulated loss and jitter**: Expose `quinn_proto::congestion` selection as a transport configuration knob and evaluate BBR on high-latency / lossy mobile paths where CUBIC collapses.
3. **Bound per-stream send buffers**: Pair stream priorities with bounded flow-control windows so low-priority bulk transfers cannot hog connection-level send memory.

## 5. References

1. [RFC 9002: QUIC Loss Detection and Congestion Control](https://datatracker.ietf.org/doc/html/rfc9002)
2. [RFC 9438: CUBIC for Fast and Long-Distance Networks](https://datatracker.ietf.org/doc/html/rfc9438)
3. [RFC 9218: Extensible Prioritization Scheme for HTTP](https://datatracker.ietf.org/doc/html/rfc9218)
4. [IETF CCWG BBR Congestion Control Draft](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr)
5. [quinn_proto::congestion Rust Documentation](https://docs.rs/quinn-proto/latest/quinn_proto/congestion/index.html)
   | Controller / Policy | Signal Used | Wireless Loss Tolerance | Queue Bloat Risk | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | CUBIC (RFC 9438) | Packet loss / ECN | Moderate (halves on random loss) | Higher on deep buffers | Conservative datacenter / LAN links |
   | BBR | Bottleneck BW + min RTT | High (ignores shallow random loss) | Low (paced to BDP) | Mobile, Wi-Fi, high-BDP WAN peers |
   | RFC 9218 Urgency Tiers | Application stream class | N/A (scheduler layer) | Prevents bulk starvation | Separate control/CRDT from blob streams |
