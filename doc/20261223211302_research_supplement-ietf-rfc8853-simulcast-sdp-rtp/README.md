# IETF RFC 8853: Using Simulcast in Session Description Protocol (SDP) and RTP Sessions

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track C (`C796-C798`)
- **Batch**: `21513-b601` (`code-producer-seat`)

## 1. Specification Overview

IETF RFC 8853 (Proposed Standard, January 2021) defines how to transmit multiple differently encoded versions of the same media source as separate RTP streams (**simulcast**) and how to negotiate simulcast capabilities using the Session Description Protocol (SDP) Offer/Answer model. Multicast and broadcast transport are explicitly out of scope.

## 2. SDP `a=simulcast` Syntax & Offer/Answer Invariants

1. **Media-Level Attribute Only**:
   - Simulcast capability is signaled via `a=simulcast` at the media description level (for example, `a=simulcast:send 1;2,3 recv 4`).
   - Implementations MUST NOT emit `a=simulcast` at the session level and MUST ignore it if received at the session level.
   - Each SDP media description MUST contain at most one `a=simulcast` line.
2. **Directions, Streams & Alternatives**:
   - `send` and `recv` directions specify independent lists of simulcast streams, and each direction MUST NOT appear more than once on the same `a=simulcast` line.
   - Semicolons (`;`) separate distinct simulcast streams, while commas (`,`) list alternative `rid-id` formats for a single stream (an answerer may prune unsupported alternatives, e.g. answering `a=simulcast:send 1;2,3 recv 4` with `a=simulcast:recv 1;2 send 4`).
3. **RID Binding & RTP Correlation**:
   - Every `rid-id` referenced in `a=simulcast` MUST be defined by an `a=rid` line (RFC 8851) with a matching direction; undefined `rid-id` values MUST NOT be accepted as valid simulcast streams.
   - A single `rid-id` MUST NOT occur more than once per `a=simulcast` line.
   - On the wire, simulcast RTP streams are correlated at the RTP layer using the `RtpStreamId` SDES item / header extension (RFC 8852).

## 3. Primary References

- IETF RFC 8853 (RFC Editor): https://www.rfc-editor.org/info/rfc8853/
- IETF MMUSIC Simulcast Specification (draft-ietf-mmusic-sdp-simulcast): https://datatracker.ietf.org/doc/html/draft-ietf-mmusic-sdp-simulcast
