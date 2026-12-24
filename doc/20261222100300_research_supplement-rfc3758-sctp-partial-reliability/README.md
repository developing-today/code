# IETF RFC 3758 -- Stream Control Transmission Protocol (SCTP) Partial Reliability Extension (PR-SCTP)

- **Batch**: `21513-b534` (`code-producer-seat`, Track B, cells `B709-B711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Stewart, M. Ramalho, Q. Xie, M. Tuexen, and P. Conrad, "Stream Control Transmission Protocol (SCTP) Partial Reliability Extension", IETF RFC 3758, May 2004 (`https://datatracker.ietf.org/doc/html/rfc3758`)

## 1. Overview and Motivation

Base SCTP (RFC 4960 / RFC 9260) provides fully reliable, message-oriented delivery across multiple streams. Real-time workloads -- such as telephony signaling, telemetry frames, game state snapshots, and **WebRTC DataChannels** (RFC 8831) -- often prefer dropping stale, unacknowledged messages rather than stalling head-of-line or retransmitting obsolete data, while still sharing a single congestion-controlled association with reliable control messages.

**RFC 3758 (PR-SCTP)** extends SCTP with sender-controlled **partial reliability**, allowing the sender to abandon an unacknowledged message according to a per-message policy and notify the receiver via a `FORWARD-TSN` control chunk so the receiver can advance its Cumulative TSN Ack Point without waiting for the abandoned data.

## 2. Handshake Capability and Wire Framing

| Element                           | Code     | Role                                                                                                                             |
| --------------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `Forward-TSN-Supported` Parameter | `0xC000` | Advertised inside `INIT` and `INIT-ACK` (zero-length parameter value). PR-SCTP is enabled only if **both** endpoints include it. |
| `FORWARD-TSN` Chunk               | `0xC0`   | Sent by the data sender to instruct the receiver to advance its Cumulative TSN Ack Point to `New Cumulative TSN`.                |

### `FORWARD-TSN` Chunk Payload

1. **New Cumulative TSN (32 bits)**: The highest TSN the receiver should now treat as cumulatively acknowledged/skipped.
2. **Stream / Stream Sequence Pairs (repeating 32-bit entries)**: For each ordered stream (`U=0`) that had one or more messages skipped up to `New Cumulative TSN`, the chunk lists `(Stream Identifier, Stream Sequence Number)` so the receiver can unblock ordered delivery on those streams without false gaps. Unordered messages (`U=1`) do not require a stream/sequence entry.

## 3. Reliability Policies and Sender Rules

RFC 3758 defines the framework and specifies one baseline policy: **Timed Reliability** (a message expires after a sender-specified lifetime in milliseconds; later extended by RFC 7496 with `RTX` max-retransmissions and `PRIO` buffer-priority policies, both exposed in WebRTC DataChannel `maxPacketLifeTime` and `maxRetransmits`).

### Sender State Machine Rules

1. **Advancing `Advanced.Peer.Ack.Point`**: When a message is abandoned, the sender updates its internal `Advanced.Peer.Ack.Point` past the abandoned TSNs (and any subsequent already-acknowledged TSNs) and transmits a `FORWARD-TSN` chunk.
2. **Retransmission of `FORWARD-TSN`**: If the `FORWARD-TSN` chunk itself is lost, the sender retransmits it upon T3-rtx expiry or when a `SACK` reveals the peer's Cumulative TSN Ack Point still lags `Advanced.Peer.Ack.Point`.
3. **Congestion Control Preserved**: Abandoning a message **never** bypasses SCTP congestion control (`cwnd` / `ssthresh` reductions on packet loss still apply identically to reliable chunks), ensuring PR-SCTP remains TCP-friendly.

## 4. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify RFC 3758 URL (`https://datatracker.ietf.org/doc/html/rfc3758`), and confirm `FORWARD-TSN` chunk type (`0xC0`) and `Forward-TSN-Supported` parameter (`0xC000`).
