# IETF RFC 8830: WebRTC MediaStream Identification in the Session Description Protocol

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track C (`C799-C801`)
- **Batch**: `21513-b603` (`code-producer-seat`)

## 1. Specification Overview

IETF RFC 8830 (Proposed Standard, January 2021; authored by Harald T. Alvestrand) defines the media-level SDP attribute `a=msid` and the session-level semantic indicator `a=msid-semantic` to bind SDP media descriptions (`m=` lines) to W3C WebRTC `MediaStream` and `MediaStreamTrack` objects. Because RTP `SSRC` and `CNAME` identifiers do not map 1-to-1 to application-layer `MediaStream` groupings, explicit SDP signaling is required.

## 2. Syntax, Semantics & Track Lifecycle

1. **Attribute Syntax**:
   - `msid-value = msid-id [ SP msid-appdata ]`
   - Both `msid-id` (the `MediaStream` identifier) and optional `msid-appdata` (the `MediaStreamTrack` identifier) are `1*64token-char` (RFC 4566 token characters).
   - Example: `a=msid:<stream-id> <track-id>`.
2. **WebRTC MediaStream Semantics (`WMS`)**:
   - `a=msid-semantic:WMS` signals that `a=msid` attributes carry WebRTC MediaStream bindings (registered in the IANA "Semantics for the msid-semantic SDP attribute" registry under Expert Review).
   - When an SDP session lacks `a=msid-semantic:WMS`, incoming unsignaled RTP packets are treated under backward-compatible fallback rules.
3. **Multiple MSIDs & Track Termination**:
   - All `a=msid` lines in a single media section without an `msid-appdata` value are assumed to refer to the same `MediaStreamTrack` belonging to multiple `MediaStream` containers.
   - When a subsequent SDP update removes all `a=msid` attributes from a media description, the receiver signals to the application that the corresponding `MediaStreamTrack` has ended.

## 3. Primary References

- IETF RFC 8830 (RFC Editor): https://www.rfc-editor.org/info/rfc8830/
- IETF MMUSIC MSID Specification (`draft-ietf-mmusic-msid`): https://datatracker.ietf.org/doc/draft-ietf-mmusic-msid/08/
