# IETF RFC 8872: Guidelines for Using the Multiplexing Features of RTP to Support Multiple Media Streams

- Story: `developing-today/code#21513` (Track C, cells `C787-C789`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8872, "Guidelines for Using the Multiplexing Features of RTP to Support Multiple Media Streams", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8872`)
- Supporting References: IETF RFC 3550 (RTP), IETF RFC 8843 (SDP BUNDLE), IETF RFC 8860 (Multiple Media Types in a Single RTP Session)

## 1. Architectural Decision: Single RTP Session vs. Multiple RTP Sessions

When a multimedia application sends multiple media streams (e.g., audio + webcam video + screen share + simulcast layers), designers must choose between:

1. **Multiple RTP Sessions (Transport-Level Separation)**: Each media type or stream group uses its own UDP 5-tuple (distinct ports).
2. **Single RTP Session (SSRC Multiplexing / BUNDLE)**: All streams share a single UDP/DTLS/SRTP transport and are distinguished by their 32-bit **SSRC** (Synchronization Source), SDP `a=mid`, and RTP header extensions (`MID`, `RID`).

RFC 8872 provides the canonical engineering trade-off analysis guiding when to multiplex versus separate.

## 2. Trade-Off Matrix

| Dimension                              | Single RTP Session (SSRC Mux / BUNDLE)                                                                  | Multiple RTP Sessions (Separate Ports)                                                       |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| **NAT / Firewall / ICE Overhead**      | Minimal: 1 ICE candidate pair, 1 DTLS handshake, 1 NAT pinhole                                          | High: N candidate pairs, N handshakes, higher setup latency and failure surface              |
| **Congestion Control Coupling**        | Naturally shares one transport path and unified feedback loop (TWCC)                                    | Flows may hit different ECMP paths and require coupled cross-session CC                      |
| **Network QoS / Flow-Based Marking**   | Requires per-packet DSCP marking (subject to reordering risks if DSCP differs on one 5-tuple)           | Easy per-5-tuple QoS (e.g., audio on EF, video on AF41) without intra-flow reordering        |
| **Multicast / Selective Subscription** | All receivers on the session receive all streams (unless filtered by an SFU/mixer)                      | Receivers can join only desired multicast groups (e.g., audio-only without video)            |
| **RTCP Bandwidth & Reporting**         | Shared RTCP reporting group; large participant counts need RTCP reporting-group optimization (RFC 8861) | Independent RTCP intervals per media type (e.g., different clock rates / reporting cadences) |

## 3. Core Guidelines from RFC 8872

1. **Default to Single-Session Multiplexing for Unicast WebRTC / NAT-Traversed Flows**: The reduction in ICE/DTLS latency and NAT state overwhelmingly favors BUNDLE + SSRC multiplexing in point-to-point and SFU topologies.
2. **Never Multiplex by Payload Type Alone**: Payload Type (`PT`) identifies codec format, not stream identity; always demultiplex distinct media sources by SSRC (and `MID`/`RID` header extensions when SSRCs change or collide).
3. **Use Separate Sessions Only When Network-Layer Differentiation Is Required**: Separate transport flows remain justified for IP multicast selective reception, strict hardware/router 5-tuple QoS isolation, or legacy SIP endpoints that lack RFC 8843 BUNDLE support.

## 4. Relevance to `developing-today/code`

For any WebRTC or RTP streaming pipeline in `developing-today/code`, RFC 8872 confirms why BUNDLE single-port SSRC multiplexing (with `MID`/`RID` routing and unified congestion control) is the right default for internet-facing unicast media, while flagging DSCP intra-flow reordering as a trap to avoid on a shared 5-tuple.
