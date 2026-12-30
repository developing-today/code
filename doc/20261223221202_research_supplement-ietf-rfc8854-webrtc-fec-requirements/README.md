# IETF RFC 8854: WebRTC Forward Error Correction Requirements

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track B (`B799-B801`)
- **Batch**: `21513-b603` (`code-producer-seat`)

## 1. Specification Overview

IETF RFC 8854 (Proposed Standard, January 2021) specifies the Forward Error Correction (FEC) mechanisms and operational guidance for WebRTC endpoints when proactive packet-loss recovery is required without incurring a retransmission round-trip delay.

## 2. FEC Mechanisms & Trade-Offs

1. **Separate FEC Stream (RFC 5956 / RFC 8627 FlexFEC)**:
   - Transmits repair packets as an independent RTP stream with its own SSRC and payload type multiplexed alongside the primary stream.
   - Can protect multiple primary packets per FEC packet and recover entire RTP packets including full RTP headers, making it suited to video and multi-packet frames despite per-FEC-packet IP/UDP/RTP/FEC header overhead.
2. **Redundant Encoding (RED, RFC 2198)**:
   - Piggybacks redundant copies (or lower-bitrate encodings) of prior audio frames inside the same RTP packet as the primary payload.
   - Shares one set of packet headers (efficient only when primary + redundant payloads fit within a single MTU, so unsuitable for video) and cannot recover parts of the RTP header such as the marker bit, CSRCs, or header extensions.
3. **Codec-Specific In-Band FEC (Opus RFC 6716, AMR RFC 4867)**:
   - Embeds lower-bitrate redundancy directly inside the codec payload with no additional RTP framing (typically ~20-30% overhead for Opus) and is negotiated declaratively via `a=fmtp` (`useinbandfec=1` for Opus).
   - Cannot recover any RTP header fields; for Opus, in-band FEC protects only the immediately preceding frame, limiting recovery across consecutive multi-packet bursts.
4. **FEC vs. Retransmission (NACK + RTX)**:
   - Because FEC adds continuous bitrate overhead on every packet, retransmission is preferred whenever round-trip latency fits within the application's playout budget.

## 3. Primary References

- IETF RFC 8854 (RFC Editor): https://www.rfc-editor.org/info/rfc8854/
- IETF RTCWEB FEC Draft History (`draft-ietf-rtcweb-fec`): https://datatracker.ietf.org/doc/draft-ietf-rtcweb-fec/01/
