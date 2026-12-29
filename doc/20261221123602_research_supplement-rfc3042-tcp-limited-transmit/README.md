# Research Supplement: RFC 3042 -- Enhancing TCP's Loss Recovery Using Limited Transmit

- **Track / Cells**: Track B (`B652-B654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Allman, H. Balakrishnan, and S. Floyd, _Enhancing TCP's Loss Recovery Using Limited Transmit_, RFC 3042 (Standards Track, TSVWG), January 2001, <https://www.rfc-editor.org/info/rfc3042/> (DOI: `10.17487/RFC3042`)
- **Related Standards**: RFC 793 (_Transmission Control Protocol_), RFC 2581/5681 (_TCP Congestion Control_), RFC 2582 (_NewReno_), RFC 2018 (_TCP SACK_)

## 1. Problem Statement

Standard TCP Fast Retransmit requires **three duplicate ACKs** (four identical ACKs total) before retransmitting a lost segment without waiting for a costly retransmission timeout (RTO). When a connection has a small congestion window (`cwnd <= 3` segments, common in short HTTP/RPC transfers or after congestion backoff) or loses a segment near the end of a flight, fewer than three segments remain in flight behind the lost packet. Even if all subsequent segments arrive safely, the sender receives only one or two duplicate ACKs and stalls until RTO expires.

## 2. The Limited Transmit Algorithm (RFC 3042 Section 2)

Limited Transmit is a sender-only modification that requires no receiver changes:

- Upon receiving each of the **first two consecutive duplicate ACKs** (1st and 2nd dupACK), the sender **SHOULD** transmit **one previously unsent data segment**, provided two conditions hold:
  1. The receiver's advertised window (`rwnd`) allows transmitting the new segment.
  2. The total amount of outstanding data (`FlightSize`) remains less than or equal to `cwnd + 2 * SMSS`.
- **No `cwnd` Inflation**: Crucially, Limited Transmit does **not** increment `cwnd` when sending these extra segments; it strictly bounds extra in-flight bytes to at most 2 segments, preserving TCP's packet-conservation principle (each duplicate ACK signals that one segment has left the network).
- **Triggering Fast Retransmit**: Each newly transmitted segment that arrives at the receiver generates an additional duplicate ACK, allowing a sender with a 2- or 3-segment window to accumulate the 3 duplicate ACKs needed to trigger Fast Retransmit instead of waiting for RTO.

## 3. Interaction with Reordering and Security (Sections 3--4)

- **Packet Reordering Resilience**: Unlike lowering the duplicate-ACK threshold below 3 (which causes spurious fast retransmits on mild packet reordering), Limited Transmit keeps the 3-dupACK threshold intact while keeping the ACK clock running.
- **Security Considerations (Section 4)**: Because Limited Transmit sends at most 2 new segments before requiring either a cumulative ACK or entering standard congestion control on the 3rd duplicate ACK, it introduces minimal additional risk beyond standard TCP ACK-spoofing considerations.
