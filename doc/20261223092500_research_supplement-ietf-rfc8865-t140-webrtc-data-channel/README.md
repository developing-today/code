# IETF RFC 8865: T.140 Real-Time Text Conversation over WebRTC Data Channels

- Story: `developing-today/code#21513` (Track B, cells `B781-B783`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 8865, "T.140 Real-Time Text Conversation over WebRTC Data Channels", January 2021 (`https://datatracker.ietf.org/doc/html/rfc8865`)
- Supporting References: ITU-T T.140, IETF RFC 8831 (WebRTC Data Channels), IETF RFC 8864 (SDP Negotiation of Data Channels)

## 1. Scope and Transport Model

RFC 8865 defines how ITU-T T.140 Real-Time Text (RTT) is carried over a WebRTC data channel (`subprotocol = "t140"`). Unlike legacy RTP-based RTT (RFC 4103), which requires forward redundancy (`RED`) over unreliable UDP to mask packet loss, RFC 8865 leverages the **reliable, in-order** mode of the WebRTC SCTP data channel (`ordered = true`, no `maxRetransmits`, no `maxPacketLifeTime`).

Each T.140 data channel message carries one or more T.140-encoded UTF-8 characters (`T140block`) in a WebRTC `string` (UTF-8) payload:

- **No redundant re-encoding**: SCTP provides retransmission and ordering, eliminating RFC 4103 `RED` framing overhead.
- **No BOM**: A UTF-8 Byte Order Mark (`U+FEFF`) SHOULD NOT be sent at the start of a T.140 data channel unless required for interoperability with legacy gateways; receivers MUST ignore a leading `U+FEFF` if received.
- **Keepalive**: No periodic empty T.140 packets are required at the application layer because DTLS/SCTP/ICE heartbeats maintain liveness.

## 2. SDP Negotiation (`a=dcmap:` and `a=dcsa:`)

T.140 data channels can be opened either in-band via DCEP (RFC 8832) or out-of-band via SDP (RFC 8864). For SDP negotiation, the channel is declared inside an `m=application ... UDP/DTLS/SCTP webrtc-datachannel` section:

```sdp
a=dcmap:2 subprotocol="t140";label="rtt"
a=dcsa:2 fmtp:t140 cps=30
a=dcsa:2 hlang-send:en
a=dcsa:2 hlang-recv:en
```

Key attributes defined or profiled by RFC 8865:

| Attribute                                         | Scope      | Semantics                                                                                                                                 |
| ------------------------------------------------- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `subprotocol="t140"`                              | `a=dcmap:` | Identifies the T.140 RTT data channel subprotocol                                                                                         |
| `fmtp:t140 cps=<N>`                               | `a=dcsa:`  | Maximum characters per second the receiver can accept (default unlimited if omitted; gateways often cap at `cps=30` for PSTN/RTP interop) |
| `sendonly` / `recvonly` / `sendrecv` / `inactive` | `a=dcsa:`  | Media directionality for the T.140 channel (default `sendrecv`)                                                                           |
| `hlang-send` / `hlang-recv`                       | `a=dcsa:`  | Human language tags (RFC 8373) for accessibility routing                                                                                  |

## 3. Buffering, Rate Limiting, and Loss Semantics

1. **Transmission Buffering**: Senders SHOULD buffer user keystrokes for a short interval (commonly 300 ms, maximum 500 ms) before emitting a data channel message, balancing interactive feel against SCTP packet rate.
2. **Gateway Rate Control (`cps`)**: When interworking with an RFC 4103 RTP gateway or low-rate TTY bridge, the sender MUST respect the peer's advertised `cps` limit by buffering excess characters and dropping/indicating overflow only if local buffer limits are exceeded.
3. **Loss Indication**: Because SCTP is reliable, normal transport loss does not occur while the association is up. If a gateway translates from an unreliable RTP T.140 stream where loss occurred, or if a channel resets/reopens with missing text, the sender inserts the Unicode Replacement Character (`U+FFFD`) per T.140 conventions to signal lost characters to the reader.

## 4. Relevance to `developing-today/code`

For real-time collaboration or accessibility streaming features over WebRTC data channels, RFC 8865 is a clean reference pattern for layering typed UTF-8 application subprotocols on `a=dcmap:`/`a=dcsa:` with explicit backpressure (`cps`), directionality, and clean separation between transport reliability (SCTP) and application framing.
