# Track C Supplement (C109-C111): RFC 9002 QUIC Loss Detection, PTO & Persistent Congestion

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, HTTP, Transport & Edge Protocols) -- `C109`, `C110`, `C111`
- **Created**: 2026-12-12T23:56:00Z

## 1. Scope & Motivation

Unlike TCP, where retransmitted segments reuse sequence numbers and create
retransmission ambiguity, QUIC assigns a strictly increasing packet number to
every transmitted packet across three separate packet number spaces (Initial,
Handshake, and Application Data). RFC 9002 (May 2021) defines QUIC's loss
detection, Probe Timeout (PTO), and persistent congestion mechanisms on top of
this unambiguous numbering.

## 2. Packet-Threshold & Time-Threshold Loss Detection (`C109`)

A packet is declared lost when it is unacknowledged, in flight, sent prior to an
acknowledged packet in the **same packet number space**, and satisfies either:

| Mechanism            | Recommended Constant   | Semantics                                                                                            |
| -------------------- | ---------------------- | ---------------------------------------------------------------------------------------------------- |
| **Packet Threshold** | `kPacketThreshold = 3` | Sent at least `kPacketThreshold` packet numbers before the largest acknowledged packet in that space |
| **Time Threshold**   | `kTimeThreshold = 9/8` | Sent at least `max(kTimeThreshold * max(smoothed_rtt, latest_rtt), kGranularity)` in the past        |

- **Per-Space Isolation, Unified RTT/CC**: Separate packet number spaces prevent
  acknowledgments at one encryption level from triggering spurious loss in
  another, while RTT estimation and congestion control remain unified across the
  connection.
- **Ack-Eliciting Rule**: Pure `ACK`-only packets are not ack-eliciting and are
  not counted as in-flight for congestion control; they are acknowledged
  opportunistically alongside ack-eliciting packets.

## 3. Probe Timeout (PTO) & Tail-Loss Recovery (`C110`)

- **PTO Formula**: `PTO = smoothed_rtt + max(4 * rttvar, kGranularity) + max_ack_delay`
  (omitting `max_ack_delay` before handshake confirmation).
- **Non-Loss Trigger**: When the PTO timer expires, QUIC does **not** immediately
  declare in-flight packets lost or collapse `cwnd`; instead, it sends one or
  two ack-eliciting probe packets (carrying new data or retransmitted frames)
  and backs off the PTO timer exponentially (`2^pto_count`).
- **Anti-Amplification Coupling**: Before a server validates a client's address,
  it cannot exceed the 3x amplification limit, which can prevent arming or
  firing PTO until the client sends another packet.

## 4. Persistent Congestion & Spurious Reordering (`C111`)

- **Persistent Congestion**: When two lost packets span a duration exceeding
  `(smoothed_rtt + max(4 * rttvar, kGranularity) + max_ack_delay) *
kPersistentCongestionThreshold` (recommended `3`) with no intervening
  acknowledged packets (after an RTT sample exists), QUIC declares persistent
  congestion and collapses `cwnd` to the minimum congestion window.
- **Spurious Retransmission Adaptation**: Because some mobile and multi-path
  networks reorder packets beyond `3` packets or `9/8` RTT, RFC 9002 allows
  senders that detect spurious retransmissions to raise their packet or time
  reordering thresholds dynamically.

## 5. Primary References

- IETF RFC 9002 -- QUIC Loss Detection and Congestion Control (May 2021):
  https://www.rfc-editor.org/info/rfc9002/
- IETF Datatracker (`draft-ietf-quic-recovery-23`, historical reference to RFC 9002):
  https://datatracker.ietf.org/doc/html/draft-ietf-quic-recovery-23
