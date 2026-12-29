# Research Supplement: IETF RFC 4588 -- RTP Retransmission Payload Format (`rtx`)

- **Batch / Cells**: `21513-b636` (Track C: `C841-C843`)
- **Primary Source**: J. Rey, D. Leon, A. Miyazaki, V. Varsa, and R. Hakenberg, _RTP Retransmission Payload Format_, IETF RFC 4588 (Proposed Standard, July 2006, DOI `10.17487/RFC4588`) -- https://www.rfc-editor.org/rfc/rfc4588.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Architecture

RFC 4588 specifies an RTP payload format (`rtx`) for selective retransmission of lost RTP packets in real-time multimedia streams, typically triggered by RTP/AVPF Generic NACK feedback (RFC 4585). Separating retransmissions into a dedicated payload format prevents retransmitted packets from corrupting RTCP packet-loss and jitter statistics computed on the original media stream.

## 2. Wire Format and Header Semantics

An `rtx` packet is a standard RTP packet whose payload begins with a 2-byte **Original Sequence Number (OSN)** field immediately followed by the original packet's RTP payload (and optional original padding):

- **RTP Header**:
  - `Sequence Number`: Monotonically increasing sequence number of the _retransmission_ stream (independent of the original stream).
  - `Timestamp`: Set to the RTP timestamp of the original packet being retransmitted.
  - `Payload Type`: Negotiated dynamic payload type bound to `audio/rtx`, `video/rtx`, `text/rtx`, or `application/rtx`.
  - `SSRC`: Distinct SSRC for the retransmission stream (in SSRC-multiplexing mode) or matching/associated SSRC in a separate RTP session (in session-multiplexing mode).
- **Retransmission Payload**:
  - Bytes `0..1`: `OSN` (16-bit unsigned integer, network byte order) carrying the original RTP packet's sequence number.
  - Bytes `2..N`: Exact original RTP payload bytes.

## 3. Stream-Association Modes

RFC 4588 defines two multiplexing models to associate a retransmission stream with its original media stream:

1. **Session-Multiplexing Mode**:
   - Original and retransmission streams travel in separate RTP sessions (distinct transport addresses/ports).
   - Streams are correlated via matching RTCP SDES `CNAME` (and SDP grouping such as `a=group:FID` from RFC 5888/3388).
   - Suitable for multicast or differentiated QoS transport paths.
2. **SSRC-Multiplexing Mode**:
   - Original and retransmission streams share the same RTP session (same transport address/port) using distinct SSRCs.
   - Commonly paired with SDP `a=ssrc-group:FID <orig-ssrc> <rtx-ssrc>` (RFC 5576) in WebRTC and unicast conferencing.

## 4. SDP Signaling Parameters (`a=fmtp`)

Each `rtx` payload type carries format parameters in `a=fmtp:<pt>`:

- **`apt` (Associated Payload Type, REQUIRED)**: Integer payload type of the original media stream that this `rtx` payload type protects (e.g., `a=fmtp:97 apt=96`).
- **`rtx-time` (OPTIONAL)**: Maximum duration, in milliseconds, that the sender retains packets in its retransmission buffer after initial transmission (e.g., `rtx-time=3000`). Receivers use this bound to avoid sending futile NACKs for packets older than the sender's retention window.

## 5. Implementation Checklist

- **Sender ring buffer**: Retain sent original RTP payloads indexed by `(SSRC, seq)` up to `rtx-time`; drop NACK requests outside the buffer window.
- **MTU accounting**: Account for the extra 2-byte `OSN` header (plus any RTP header extensions) so retransmitted packets do not exceed path MTU.
- **Receiver reconstruction**: Strip the 2-byte `OSN`, restore the original `Payload Type` from `apt` and the original `SSRC` from the FID association, and inject the recovered packet into the jitter buffer without altering raw transport loss counters.
