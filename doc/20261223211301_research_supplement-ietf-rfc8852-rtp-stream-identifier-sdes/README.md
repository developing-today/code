# IETF RFC 8852: RTP Stream Identifier Source Description (SDES)

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track B (`B796-B798`)
- **Batch**: `21513-b601` (`code-producer-seat`)

## 1. Specification Overview

IETF RFC 8852 (Proposed Standard, January 2021) defines and registers two RTCP Source Description (SDES) items (extending RFC 3550) and their corresponding RTP header extensions (via RFC 7941) so receivers can unambiguously correlate incoming RTP packets with SDP format restrictions and repair streams:

- **`RtpStreamId` (SDES item type `12`, RTP header extension URI `urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id`)**: Uniquely identifies an RTP stream within its scope so receivers can match it to negotiated constraints (such as `a=rid` in RFC 8851).
- **`RepairedRtpStreamId` (SDES item type `13`, RTP header extension URI `urn:ietf:params:rtp-hdrext:sdes:repaired-rtp-stream-id`)**: Appears exclusively on redundancy/repair RTP streams and carries the `RtpStreamId` value of the primary RTP stream being repaired.

## 2. Wire Format, Alphabet & Scoping Invariants

1. **ASCII Alphanumeric Alphabet**: Both `RtpStreamId` and `RepairedRtpStreamId` payloads are ASCII-encoded, are **not** null-terminated, and are restricted strictly to alphanumeric byte values: decimal `48`-`57` (`0`-`9`), `65`-`90` (`A`-`Z`), and `97`-`122` (`a`-`z`).
2. **Startup Responsiveness via RTP Header Extensions**: Carrying SDES items in RTP header extensions (RFC 7941) allows immediate stream correlation at startup or after SSRC/stream changes without waiting for periodic RTCP SDES packets.
3. **Hierarchical Scoping**:
   - Values are scoped by source identifier (`CNAME`) and media session.
   - When media streams are multiplexed under BUNDLE (RFC 8843), `RtpStreamId` and `RepairedRtpStreamId` are further scoped by their associated `MID` value (`urn:ietf:params:rtp-hdrext:sdes:mid`), so the same identifier (e.g., `"1"`) under different `CNAME` or `MID` scopes denotes distinct streams.

## 3. Primary References

- IETF RFC 8852 (RFC Editor): https://www.rfc-editor.org/info/rfc8852/
- IETF Datatracker History for RFC 8852: https://datatracker.ietf.org/doc/rfc8852/history/
- IANA RTP Parameters Registry (RTCP SDES Item Types 12 and 13): https://www.iana.org/assignments/rtp-parameters
