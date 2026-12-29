# Research Supplement: QUIC Unreliable Datagram Extension (`RFC 9221`)

- **Batch**: `21513-b102` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B133`-`B135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the transport-layer QUIC unreliable datagram extension from [RFC 9221: An Unreliable Datagram Extension to QUIC](https://www.rfc-editor.org/info/rfc9221/) (March 2022), which underlies HTTP Datagrams (RFC 9297) and real-time media/telemetry over QUIC.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Transport Parameter & Frame Wire Assignments

RFC 9221 registers two permanent IANA QUIC assignments:

- **Transport Parameter `max_datagram_frame_size` (`0x20`)**: Advertises support for receiving unreliable `DATAGRAM` frames up to and including the indicated byte length. Sending a `DATAGRAM` frame without the peer advertising this parameter (or exceeding its advertised size) is a connection error.
- **Frame Types `0x30` and `0x31` (`DATAGRAM`)**: Carry unreliable application data without stream framing or ordering guarantees. (`0x31` carries an explicit Length field; `0x30` extends to the end of the QUIC packet.)

### 2.2 Congestion Control, Zero Retransmission & Security

- **No Transport Retransmission**: Lost `DATAGRAM` frames are **never retransmitted** by QUIC, eliminating head-of-line blocking for real-time audio/video, game state, or tunneled UDP packets.
- **Still Congestion-Controlled**: `DATAGRAM` frames remain subject to QUIC's congestion controller (RFC 9002). When the congestion window blocks transmission, the sender **must** either delay sending until the controller permits it or **drop the frame without sending** (optionally notifying the application or applying an application-specified send expiration time).
- **Cryptographic Protection**: Like `STREAM` frames, `DATAGRAM` frames **must** be protected by either **0-RTT** or **1-RTT** keys. Application protocols permitting 0-RTT `DATAGRAM` frames must define an explicit 0-RTT profile (per RFC 9001 Section 5.6) to bound replay risk.
- **Traffic-Analysis Caveat**: An on-path adversary that selectively drops packets can distinguish `DATAGRAM`-bearing connections from stream-only connections by observing the absence of transport-level retransmissions.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                                | Guardrail                                                                                                                 |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Stale real-time frames queued during congestion | Buffering `DATAGRAM` frames indefinitely when the congestion window is full               | Configure per-frame send expiration deadlines so stale datagrams are dropped locally instead of delayed                   |
| Connection termination on oversized datagram    | Application payload exceeds peer's `max_datagram_frame_size` (`0x20`) or current path MTU | Query the effective maximum datagram size dynamically (bounded by both `max_datagram_frame_size` and PMTU) before framing |
| Replay exposure in 0-RTT datagrams              | Enabling 0-RTT `DATAGRAM` transmission without idempotency / replay bounds                | Restrict 0-RTT datagrams to explicitly profiled idempotent payloads, or defer to 1-RTT keys                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9221: An Unreliable Datagram Extension to QUIC -- RFC Editor](https://www.rfc-editor.org/info/rfc9221/)
