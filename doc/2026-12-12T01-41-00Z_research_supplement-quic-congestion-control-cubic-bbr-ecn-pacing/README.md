# Track C Supplement (C49-C51): QUIC Congestion Control, CUBIC, BBR, ECN & Packet Pacing

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, P2P, Sync & Transport) -- `C49`, `C50`, `C51`
- **Created**: 2026-12-12T01:41:00Z

## 1. Scope & Motivation

ID relies on QUIC (via `iroh` / `quinn-proto`) for both low-latency interactive CRDT
updates and bulk content-addressed blob replication. Unlike TCP, QUIC runs congestion
control in userspace with monotonically increasing packet numbers, per-path state,
and Probe Timeout (PTO) recovery (RFC 9002). Understanding how CUBIC, BBR, ECN, and
packet pacing interact is essential for keeping interactive editing responsive while
large blob transfers share the same peer connection.

## 2. QUIC Congestion Controllers in `quinn-proto` (`C49`)

`quinn_proto::congestion` exposes pluggable `Controller` implementations behind a
`ControllerFactory` trait:

| Controller                      | Primary Signal                    | Window Growth Model                                    | Strengths                                                                        | Trade-offs                                                                            |
| ------------------------------- | --------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **NewReno** (RFC 9002 baseline) | Packet loss & ECN-CE              | Additive increase / multiplicative decrease (AIMD)     | Simple, conservative, predictable baseline                                       | Slow recovery on high-BDP (fast, long-distance) links                                 |
| **CUBIC** (RFC 9438)            | Packet loss & ECN-CE              | Cubic function of time since last congestion event     | Widely deployed standard default; scales cleanly on high-BDP WAN links           | Loss-based: fills deep router buffers (bufferbloat) before backing off                |
| **BBR** (`BbrConfig`)           | Delivery rate & min-RTT estimates | Bottleneck bandwidth and round-trip propagation pacing | Avoids standing queues on shallow/bufferbloated links; keeps interactive RTT low | Can be aggressive against loss-based flows if misconfigured; requires accurate pacing |

Primary references:

- RFC 9002 (QUIC Loss Detection and Congestion Control): https://www.rfc-editor.org/info/rfc9002
- RFC 9438 (CUBIC for Fast and Long-Distance Networks): https://www.rfc-editor.org/info/rfc9438/
- RFC 3168 (Explicit Congestion Notification in IP): https://www.rfc-editor.org/info/rfc3168/
- `quinn_proto::congestion` module docs: https://docs.rs/quinn-proto/latest/quinn_proto/congestion/index.html
- `quinn-proto` crate docs: https://docs.rs/quinn-proto

## 3. ECN Validation & Per-Path Congestion State (`C50`)

- **Explicit Congestion Notification (RFC 3168 / RFC 9002 Section 7.1)**: Once a QUIC
  path is validated as ECN-capable, an increase in peer-reported ECN-CE (Congestion
  Experienced) counts triggers the same congestion response as packet loss -- _without_
  dropping packets or incurring retransmission latency.
- **Per-Path Isolation**: Under RFC 9002, congestion state is strictly per network
  path. When an `iroh` peer migrates from a relay path to a direct UDP hole-punched
  path, the transport resets congestion state for the new path rather than carrying
  over stale RTT or cwnd estimates from the relay.
- **ACK-Only Frames**: Pure ACK packets do not count toward `bytes_in_flight` and are
  not congestion-controlled, preventing reverse-path stalls from blocking ACKs.

## 4. Packet Pacing & Stream Prioritization for ID (`C51`)

Bursting an entire congestion window back-to-back into a residential uplink causes
micro-burst queue drops even when average throughput is below link capacity.

1. **Sender-Side Pacing**: Spread outgoing QUIC datagrams evenly across the smoothed
   RTT (RFC 9002 Section 7.7) rather than emitting line-rate bursts on ACK arrival.
2. **Default Controller Guidance**: Keep `quinn-proto`'s CUBIC default for general
   interoperability, and evaluate `BbrConfig` behind a feature/config flag for
   high-jitter wireless or cellular sync scenarios where keeping interactive CRDT
   latency low during bulk blob transfers matters most.
3. **Telemetry**: Surface `quinn_proto::congestion::ControllerMetrics` and `PathStats`
   (smoothed RTT, cwnd, lost packets, ECN counts) into ID diagnostics so transport
   bottlenecks are distinguishable from application-level stalls.
   | Controller | Primary Signal | Window Growth Model | Strengths | Trade-offs |
   | --- | --- | --- | --- | --- |
   | **NewReno** (RFC 9002 baseline) | Packet loss & ECN-CE | Additive increase / multiplicative decrease (AIMD) | Simple, conservative, predictable baseline | Slow recovery on high-BDP (fast, long-distance) links |
   | **CUBIC** (RFC 9438) | Packet loss & ECN-CE | Cubic function of time since last congestion event | Widely deployed standard default; scales cleanly on high-BDP WAN links | Loss-based: fills deep router buffers (bufferbloat) before backing off |
   | **BBR** (`BbrConfig`) | Delivery rate & min-RTT estimates | Bottleneck bandwidth and round-trip propagation pacing | Avoids standing queues on shallow/bufferbloated links; keeps interactive RTT low | Can be aggressive against loss-based flows if misconfigured; requires accurate pacing |
   Experienced) counts triggers the same congestion response as packet loss -- _without_
